//! The server's plugin API, the same in both runtimes: what each call
//! sends and how its answer reads. A runtime's [`Host`] only carries a call
//! (`send`) and says who it's for ([`caller`]) and what's already answering
//! further up (`chain`).

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    BrokerRequest, BrokerResponse, CalendarQuery, DocPage, DocQuery, EmitEvent, ErrorBody, Failure, FromPlugin,
    ImageSize, Item, ItemRef, ItemStatus, LibraryPage, LibrarySummary, Manifest, MediaTypeView, MergedCalendar,
    MergedSearch, PluginEvent, QueryPage, RequestOutcome, StoreConflict, StoredDoc, Written,
    http::{Method, Response},
    plugin::{ImageResponse, PluginError},
    runtime::{Host, caller},
};

/// What a call carries to the server.
#[derive(Clone, Copy)]
pub(crate) enum Body<'a> {
    Json(&'a Value),
    Bytes(&'a [u8]),
}

/// Why asking the server failed.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    /// Called outside an answer to the server for a user: there's no one to
    /// act for.
    #[error("no user to act for: only while answering a call the server made for one")]
    NoCaller,
    /// The server refused or failed.
    #[error("server: {0}")]
    Server(String),
    /// The plugin isn't approved for `permission`: see
    /// [`PluginError::PermissionDenied`].
    #[error("{message}")]
    PermissionDenied { permission: String, message: String },
}

impl From<HostError> for PluginError {
    fn from(e: HostError) -> Self {
        match e {
            HostError::PermissionDenied { permission, message } => {
                PluginError::PermissionDenied { permission, message }
            }
            e => PluginError::Upstream(e.to_string()),
        }
    }
}

/// An image another plugin serves, as [`Host::plugin_image`] reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginImage {
    /// Its type, as served (`image/jpeg`).
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// A part of an item's file ([`Host::item_file`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilePart {
    pub bytes: Vec<u8>,
    /// How long the whole file is.
    pub size: u64,
}

/// What a write requires of the document already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// Write whatever is there.
    Any,
    /// Only if there's no such document yet.
    Absent,
    /// Only if it's at this version (as read).
    Version(i64),
}

impl Expect {
    fn header(self) -> Option<(&'static str, String)> {
        match self {
            Expect::Any => None,
            Expect::Absent => Some(("if-none-match", "*".into())),
            Expect::Version(v) => Some(("if-match", format!("\"{v}\""))),
        }
    }
}

/// Documents a plugin keeps whole in one collection of its store, each under
/// its own key: a source's saved titles. Without a server there are none,
/// and keeping one does nothing.
pub struct Kept<T> {
    collection: &'static str,
    of: std::marker::PhantomData<fn() -> T>,
}

impl<T: Serialize + DeserializeOwned> Kept<T> {
    pub const fn new(collection: &'static str) -> Self {
        Kept { collection, of: std::marker::PhantomData }
    }

    async fn stored(&self) -> Result<Vec<StoredDoc<T>>, PluginError> {
        let Some(h) = crate::runtime::host() else {
            return Ok(vec![]);
        };
        h.store().list_all(self.collection, "", None).await.map_err(PluginError::upstream)
    }

    /// Every one, in key order.
    pub async fn all(&self) -> Result<Vec<T>, PluginError> {
        Ok(self.stored().await?.into_iter().map(|d| d.value).collect())
    }

    /// Their keys.
    pub async fn keys(&self) -> Result<std::collections::HashSet<String>, PluginError> {
        Ok(self.stored().await?.into_iter().map(|d| d.key).collect())
    }

    /// `found`, each with whether it's kept (by the key `key` gives it):
    /// which results are saved. A store that fails is the answer's error,
    /// never "none saved".
    pub async fn marked<F>(
        &self,
        found: impl IntoIterator<Item = F>,
        key: impl Fn(&F) -> &str,
    ) -> Result<Vec<(F, bool)>, PluginError> {
        let kept = self.keys().await?;
        Ok(found
            .into_iter()
            .map(|f| {
                let saved = kept.contains(key(&f));
                (f, saved)
            })
            .collect())
    }

    /// Those of `items` kept (by their ids), as in the library.
    pub async fn available(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let kept = self.keys().await?;
        Ok(items
            .into_iter()
            .filter(|i| kept.contains(&i.item_id))
            .map(|item| ItemStatus { item, status: crate::RequestStatus::Available, ..Default::default() })
            .collect())
    }

    /// A request for `item` from the source `offers` describes (its
    /// manifest): what `find` fetches for it, under its key, kept; declined
    /// when it's a type the manifest doesn't offer or `find` finds nothing.
    pub async fn request(
        &self,
        offers: &Manifest,
        item: &ItemRef,
        find: impl Future<Output = Result<Option<(String, T)>, PluginError>>,
    ) -> Result<Result<T, RequestOutcome>, PluginError> {
        let declined =
            |why: String| Ok(Err(RequestOutcome { status: crate::RequestStatus::Declined, message: Some(why) }));
        let source = &offers.name;
        if !offers.media_types.iter().any(|t| t.id == item.media_type) {
            let names: Vec<String> = offers.media_types.iter().map(|t| t.name.to_lowercase()).collect();
            return declined(format!("{source} only offers {}", spoken(&names)));
        }
        let Some((key, doc)) = find.await? else {
            return declined(format!("Not found in {source}'s catalogue"));
        };
        self.keep(&key, &doc).await?;
        Ok(Ok(doc))
    }

    /// Keeps `doc` under `key`, over whatever was there.
    pub async fn keep(&self, key: &str, doc: &T) -> Result<(), PluginError> {
        if let Some(h) = crate::runtime::host() {
            let _ = h.store().put(self.collection, key, doc, Expect::Any).await.map_err(PluginError::upstream)?;
        }
        Ok(())
    }

    /// Forgets the one under `key`, if there is one.
    pub async fn forget(&self, key: &str) -> Result<(), PluginError> {
        if let Some(h) = crate::runtime::host() {
            let _ = h.store().delete(self.collection, key, Expect::Any).await.map_err(PluginError::upstream)?;
        }
        Ok(())
    }
}

/// `names` as said: `a`, `a and b`, `a, b and c`.
fn spoken(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Whether a request may be made, as `requests/allowed` answers.
#[derive(serde::Deserialize)]
struct Allowed {
    allowed: bool,
}

/// A query string's pairs.
type Query = Vec<(String, String)>;

fn pairs<const N: usize>(given: [(&str, Option<String>); N]) -> Query {
    given.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?))).collect()
}

/// A merged view's `media_types` (comma-separated): none, every type.
fn of_types(media_types: &[&str]) -> (&'static str, Option<String>) {
    ("media_types", (!media_types.is_empty()).then(|| media_types.join(",")))
}

fn json(value: &impl Serialize) -> Result<Value, HostError> {
    serde_json::to_value(value).map_err(|e| HostError::Server(e.to_string()))
}

impl Host {
    /// Every calendar-capable plugin's entries in the range, of
    /// `media_types` (none: all).
    pub async fn calendar(&self, q: CalendarQuery, media_types: &[&str]) -> Result<MergedCalendar, HostError> {
        let day = |d: chrono::NaiveDate| Some(d.format("%Y-%m-%d").to_string());
        self.get("calendar", pairs([("start", day(q.start)), ("end", day(q.end)), of_types(media_types)])).await
    }

    /// A page of the merged library of `media_types` (none: all), by
    /// title: `limit` rows from `offset`, of those `q` finds (ignoring case:
    /// in the title, subtitle, an alias, the overview or a declared text or
    /// tags field) if given, with how many there are in all.
    pub async fn library_page(
        &self,
        media_types: &[&str],
        q: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<LibraryPage, HostError> {
        let given = [
            of_types(media_types),
            ("q", q.map(str::to_owned)),
            ("offset", Some(offset.to_string())),
            ("limit", Some(limit.to_string())),
        ];
        self.get("library/page", pairs(given)).await
    }

    /// Every item of the merged library of `media_types` (none: all), by
    /// title, read a page at a time (for what counts them all), and the
    /// sources that didn't answer.
    pub async fn whole_library(
        &self,
        media_types: &[&str],
    ) -> Result<(Vec<FromPlugin<Item>>, Vec<Failure>), HostError> {
        /// The largest page the server cuts.
        const PAGE: usize = 500;
        let (mut items, mut failures) = (vec![], vec![]);
        loop {
            let page = self.library_page(media_types, None, items.len(), PAGE).await?;
            if items.is_empty() {
                failures = page.failures;
            }
            let got = page.rows.len();
            items.extend(page.rows.into_iter().map(|r| r.item));
            if got == 0 || items.len() >= page.total {
                return Ok((items, failures));
            }
        }
    }

    /// Every search-capable plugin's results for `q`, of `media_types`
    /// (none: all).
    pub async fn search(&self, q: &str, media_types: &[&str]) -> Result<MergedSearch, HostError> {
        self.get("search", pairs([("q", Some(q.to_owned())), of_types(media_types)])).await
    }

    /// The media types the live plugins offer, merged.
    pub async fn media_types(&self) -> Result<Vec<MediaTypeView>, HostError> {
        self.get("media-types", vec![]).await
    }

    /// How big each media type's library is.
    pub async fn library_summary(&self) -> Result<LibrarySummary, HostError> {
        self.get("library/summary", vec![]).await
    }

    /// The live plugins' manifests.
    pub async fn plugins(&self) -> Result<Vec<Manifest>, HostError> {
        self.get("plugins", vec![]).await
    }

    /// The Doctor's report: every check, the server's and the plugins'.
    pub async fn doctor(&self) -> Result<crate::DoctorReport, HostError> {
        Ok(self.get::<Vec<crate::DoctorLine>>("doctor", vec![]).await?.into_iter().collect())
    }

    /// The user this call is for: their id, name, group and permissions.
    pub async fn me(&self) -> Result<crate::Me, HostError> {
        self.get("me", vec![]).await
    }

    /// `user` (their id) as the server has them now, asked on this plugin's
    /// own account: from a job, for a user it keeps something for. Whatever
    /// goes by who they are or their group asks this when it acts; a
    /// document kept for them is one they may have written.
    pub async fn me_of(&self, user: &str) -> Result<crate::Me, HostError> {
        let query = pairs([("for_user", Some(user.to_owned()))]);
        answer(&self.send(Method::Get, &["me"], &query, None, &[], false).await?)
    }

    /// Every live plugin's declared datasets that the caller may see.
    pub async fn datasets(&self) -> Result<Vec<crate::FromPlugin<crate::Dataset>>, HostError> {
        self.get("datasets", vec![]).await
    }

    /// Queries one plugin's dataset rows, acting for the caller.
    pub async fn dataset(&self, plugin: &str, id: &str) -> Result<crate::DatasetRows, HostError> {
        self.as_user(Method::Get, &["datasets", plugin, id], vec![], None).await
    }

    /// Every live plugin's declared canned report templates that the caller may see.
    pub async fn plugin_reports(&self) -> Result<Vec<crate::FromPlugin<crate::PluginReport>>, HostError> {
        self.get("reports/templates", vec![]).await
    }

    /// Asks `plugin` (one with the `request` capability) for an item, as
    /// the user.
    pub async fn request(&self, plugin: &str, item: &ItemRef) -> Result<RequestOutcome, HostError> {
        self.post(&["plugins", plugin, "requests"], item).await
    }

    /// Where `plugin` says these items stand: as the user when answering
    /// one, else as the plugin (a scheduled job).
    pub async fn request_status(&self, plugin: &str, items: &[ItemRef]) -> Result<Vec<ItemStatus>, HostError> {
        let body = json(&items)?;
        let segments = ["plugins", plugin, "requests", "status"];
        answer(&self.send(Method::Post, &segments, &[], Some(&body), &[], caller().is_some()).await?)
    }

    /// Whether the user may request `item` from `plugin`, by the policies:
    /// for a plugin that keeps requests before sending them on.
    pub async fn request_allowed(&self, plugin: &str, item: &ItemRef) -> Result<bool, HostError> {
        let a: Allowed = self.post(&["plugins", plugin, "requests", "allowed"], item).await?;
        Ok(a.allowed)
    }

    /// Asks `plugin` for an item for `user` (their id), on this plugin's
    /// own account: from a job, for a user it keeps something for. The
    /// server holds it to the user's permissions and policies, and asks
    /// `plugin` itself, with no one's grant. Needs `request` approved for
    /// the item's media type.
    pub async fn request_for(&self, user: &str, plugin: &str, item: &ItemRef) -> Result<RequestOutcome, HostError> {
        self.for_user(user, &["plugins", plugin, "requests"], item).await
    }

    /// Whether `user` (their id) may request `item` from `plugin`, by their
    /// policies, asked on this plugin's own account, as
    /// [`Self::request_for`] is.
    pub async fn request_allowed_for(&self, user: &str, plugin: &str, item: &ItemRef) -> Result<bool, HostError> {
        let a: Allowed = self.for_user(user, &["plugins", plugin, "requests", "allowed"], item).await?;
        Ok(a.allowed)
    }

    /// Which of these items the user may see, by every policy: for a
    /// plugin's own screens that show items it didn't get through the
    /// merged views. One verdict each, in order.
    pub async fn policy_check(&self, items: &[crate::PolicyItem]) -> Result<Vec<bool>, HostError> {
        self.post(&["policy", "check"], &items).await
    }

    /// The live plugins, with when each was last heard from.
    pub async fn live_plugins(&self) -> Result<Vec<crate::LivePlugin>, HostError> {
        self.get("plugins", vec![]).await
    }

    /// Forgets a stopped plugin from the server and Doctor: for a user who may
    /// manage plugins. Fails if the plugin is still running.
    pub async fn forget_plugin(&self, id: &str) -> Result<bool, HostError> {
        #[derive(serde::Deserialize)]
        struct Forgotten {
            forgotten: bool,
        }
        let f: Forgotten = self.as_user(Method::Delete, &["plugins", id], vec![], None).await?;
        Ok(f.forgotten)
    }

    /// Everyone palantarr has seen, and the groups: for a user who may
    /// manage users.
    pub async fn users(&self) -> Result<crate::UserList, HostError> {
        self.get("users", vec![]).await
    }

    /// The server's plugin installer: in-process WebAssembly, Kubernetes, or
    /// none, and what it's running.
    pub async fn host_status(&self) -> Result<crate::HostStatus, HostError> {
        self.get("host", vec![]).await
    }

    /// The registry index the server's build carries
    /// (`GET /api/v1/host/index`); none, where it carries none or is too old
    /// to say.
    pub async fn carried_index(&self) -> Result<Option<crate::CarriedIndex>, HostError> {
        let r = self.send(Method::Get, &["host", "index"], &[], None, &[], false).await?;
        if r.status() == 404 { Ok(None) } else { answer(&r).map(Some) }
    }

    /// Installs or updates a plugin (for a user who may manage plugins).
    pub async fn host_install(&self, req: &crate::HostInstallRequest) -> Result<crate::HostedPlugin, HostError> {
        self.post(&["host", "install"], req).await
    }

    /// Uninstalls a plugin the installer manages (for a user who may manage
    /// plugins).
    pub async fn host_uninstall(&self, id: &str) -> Result<(), HostError> {
        let _: Value = self.as_user(Method::Delete, &["host", "plugins", id], vec![], None).await?;
        Ok(())
    }

    /// Calls a generic inter-plugin capability declared in this plugin's
    /// [`Manifest::needs`] through the core broker (`POST /api/v1/broker/call`),
    /// while answering a user (forwarding their grant) or not (a scheduled
    /// job or event handler).
    pub async fn call_capability(&self, req: &BrokerRequest) -> Result<BrokerResponse, HostError> {
        let body = json(req)?;
        answer(&self.send(Method::Post, &["broker", "call"], &[], Some(&body), &self.chain(), true).await?)
    }

    /// The plugins a call of `capability` (for `media_type`) would go to,
    /// in the order they'd be asked, none of them called
    /// (`GET /api/v1/broker/providers`): refused as the call would be.
    pub async fn providers(&self, capability: &str, media_type: Option<&str>) -> Result<Vec<String>, HostError> {
        let query =
            pairs([("capability", Some(capability.to_owned())), ("media_types", media_type.map(str::to_owned))]);
        answer(&self.send(Method::Get, &["broker", "providers"], &query, None, &[], false).await?)
    }

    /// An image an artwork source serves (its `GET /v1/images/{reference}`,
    /// at full size), read through the server: [`Host::relayed_image`],
    /// the image of a plugin serving [`service::ARTWORK`](crate::service::ARTWORK)
    /// for `media_type` (any, for none), as this plugin's approved need of
    /// it allows.
    pub async fn plugin_image(
        &self,
        plugin: &str,
        reference: &str,
        media_type: Option<&str>,
    ) -> Result<PluginImage, HostError> {
        let image = crate::relay::Relayed::new(crate::service::ARTWORK, media_type, plugin, reference);
        match self.relayed_image(&image, ImageSize::Full).await? {
            Some(image) => Ok(PluginImage { content_type: image.content_type, bytes: image.body }),
            None => Err(HostError::Server(format!("{plugin} has no image {reference:?}"))),
        }
    }

    /// An image another plugin gave in its answer to a capability, at
    /// `size` (its `GET /v1/images/{reference}`), read through the server
    /// (`GET /api/v1/plugin-images/{plugin}/{reference}`): only of a plugin
    /// serving that capability for its media type (any, for none), as this
    /// plugin's approved need of it allows. A raster image, at most
    /// [`IMAGE_MAX_BYTES`](crate::IMAGE_MAX_BYTES), its `Cache-Control` and
    /// `ETag` as the plugin gave them; none when it has no such image.
    pub async fn relayed_image(
        &self,
        image: &crate::relay::Relayed,
        size: ImageSize,
    ) -> Result<Option<ImageResponse>, HostError> {
        let (plugin, reference) = (image.plugin.as_str(), image.reference.as_str());
        if reference.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
            return Err(HostError::Server(format!("image {reference:?}: no empty, . or .. segments")));
        }
        let segments: Vec<&str> = ["plugin-images", plugin].into_iter().chain(reference.split('/')).collect();
        let query = pairs([
            ("capability", Some(image.capability.clone())),
            ("media_type", image.media_type.clone()),
            ("size", Some(size.as_str().to_owned())),
        ]);
        let r = self.send(Method::Get, &segments, &query, None, &[], false).await?;
        if r.status() == 404 {
            return Ok(None);
        }
        if !r.is_success() {
            return Err(refusal(r.status(), &r.text()));
        }
        if r.bytes().len() > crate::IMAGE_MAX_BYTES {
            return Err(HostError::Server(format!("{plugin}: image over {} bytes", crate::IMAGE_MAX_BYTES)));
        }
        let header = |name: &str| r.header(name).filter(|v| !v.is_empty()).map(str::to_owned);
        let (content_type, cache_control, etag) = (header("content-type"), header("cache-control"), header("etag"));
        Ok(Some(ImageResponse {
            content_type: content_type.unwrap_or_default(),
            body: r.into_bytes(),
            cache_control,
            etag,
        }))
    }

    /// Emits a change event onto the server's event stream (`POST /api/v1/events`),
    /// delivered to subscribed plugins and connected browsers over SSE.
    pub async fn emit_event(&self, event: &EmitEvent) -> Result<PluginEvent, HostError> {
        let body = json(event)?;
        answer(&self.send(Method::Post, &["events"], &[], Some(&body), &[], false).await?)
    }

    /// Which of `users` (ids) would hear the event `event_id` live, as the
    /// server decides it for each one's stream: it's for them, from a plugin
    /// they may see, about nothing their policies hide
    /// (`POST /api/v1/events/{id}/hearers`). Asked by a plugin that hears
    /// the event, of an event the server still holds, about at most
    /// [`crate::events::HEARERS_MAX`] users, each one it keeps something
    /// for (any, acting with `manage_users`).
    pub async fn hearers(&self, event_id: &str, users: &[String]) -> Result<Vec<String>, HostError> {
        let body = json(&users)?;
        answer(&self.send(Method::Post, &["events", event_id, "hearers"], &[], Some(&body), &[], false).await?)
    }

    /// Runs one of the plugin's approved programs as one of its templates
    /// (`POST /api/v1/launches`), where the server offers a launcher: see
    /// [`crate::programs`]. Refused, saying why, where it offers none or the
    /// program isn't approved.
    pub async fn launch(&self, req: &crate::LaunchRequest) -> Result<crate::Launch, HostError> {
        let body = json(req)?;
        answer(&self.send(Method::Post, &["launches"], &[], Some(&body), &[], false).await?)
    }

    /// How launch `id` is going, with the lines it wrote after line `after`
    /// (`GET /api/v1/launches/{id}`).
    pub async fn launch_status(&self, id: &str, after: u64) -> Result<crate::Launch, HostError> {
        let query = pairs([("after", Some(after.to_string()))]);
        answer(&self.send(Method::Get, &["launches", id], &query, None, &[], false).await?)
    }

    /// Stops launch `id` (`POST /api/v1/launches/{id}/stop`).
    pub async fn stop_launch(&self, id: &str) -> Result<crate::Launch, HostError> {
        answer(&self.send(Method::Post, &["launches", id, "stop"], &[], None, &[], false).await?)
    }

    /// What this device's server keeps offline (`GET /api/v1/kept`), of
    /// one media type or all: for `user` (their id), whom the plugin keeps
    /// something for, or for none given the user the current call is for.
    /// As its approved need of
    /// [`service::KEPT_FILES`](crate::service::KEPT_FILES) allows, and
    /// refused for one who may not download media.
    pub async fn kept_offline(
        &self,
        user: Option<&str>,
        media_type: Option<&str>,
    ) -> Result<crate::KeptOffline, HostError> {
        let query = pairs([("for_user", user.map(str::to_owned)), ("media_type", media_type.map(str::to_owned))]);
        answer(&self.send(Method::Get, &["kept"], &query, None, &[], user.is_none()).await?)
    }

    /// Up to `len` bytes of a kept item's file from `from` on, for whom as
    /// [`Host::kept_offline`]: fewer at its end, never more. An empty range
    /// isn't asked for.
    pub async fn kept_file(
        &self,
        user: Option<&str>,
        item: &crate::OfflineItem,
        asset_id: &str,
        from: u64,
        len: u64,
    ) -> Result<Vec<u8>, HostError> {
        if len == 0 {
            return Ok(vec![]);
        }
        let segments = ["kept", &item.plugin, &item.media_type, &item.item_id, "file", asset_id];
        Ok(self.file_part(user, &segments, from, len).await?.bytes)
    }

    /// `item`'s files, for `user` (their id), whom the plugin keeps something
    /// for, or for none given the user the current call is for: what its
    /// plugin serves, or what's kept of it on this device. As its approved
    /// need of [`service::ASSETS`](crate::service::ASSETS) allows, for one
    /// who may play it and whom the item's policies let.
    pub async fn item_files(
        &self,
        user: Option<&str>,
        item: &crate::FromPlugin<ItemRef>,
    ) -> Result<Vec<crate::MediaAsset>, HostError> {
        self.someone(user)?;
        let query = pairs([("for_user", user.map(str::to_owned))]);
        let segments = ["downloads", &item.plugin, &item.item.media_type, &item.item.item_id, "assets"];
        let r = self.send(Method::Get, &segments, &query, None, &[], user.is_none()).await?;
        Ok(answer::<crate::AssetsResponse>(&r)?.assets)
    }

    /// Up to `len` bytes of `item`'s file `asset_id` from `from` on, for
    /// whom as [`Host::item_files`]: fewer only at the file's end. It's held
    /// in memory, and has 30 seconds to come: ask for a few MiB at most. A
    /// source that stops is an error, never fewer bytes; asking again is
    /// safe.
    pub async fn item_file(
        &self,
        user: Option<&str>,
        item: &crate::FromPlugin<ItemRef>,
        asset_id: &str,
        from: u64,
        len: u64,
    ) -> Result<FilePart, HostError> {
        self.someone(user)?;
        let segments = ["downloads", &item.plugin, &item.item.media_type, &item.item.item_id, "file", asset_id];
        let mut part = self.file_part(user, &segments, from, len.max(1)).await?;
        // A source may give less at once than it's asked for.
        while (part.bytes.len() as u64) < len && from + (part.bytes.len() as u64) < part.size {
            let had = part.bytes.len() as u64;
            let more = self.file_part(user, &segments, from + had, len - had).await?;
            if more.size != part.size || more.bytes.is_empty() {
                return Err(HostError::Server("the file changed while it was read".into()));
            }
            part.bytes.extend(more.bytes);
        }
        part.bytes.truncate(usize::try_from(len).unwrap_or(usize::MAX));
        Ok(part)
    }

    /// An error with no `user` named and none the current call is for.
    fn someone(&self, user: Option<&str>) -> Result<(), HostError> {
        if user.is_none() && caller().is_none() { Err(HostError::NoCaller) } else { Ok(()) }
    }

    /// The part of a file at `segments` from `from` on, `len` bytes of it
    /// at most, for `user` or whom the current call is for.
    async fn file_part(
        &self,
        user: Option<&str>,
        segments: &[&str],
        from: u64,
        len: u64,
    ) -> Result<FilePart, HostError> {
        let query = pairs([("for_user", user.map(str::to_owned))]);
        let range = [("range", format!("bytes={from}-{}", from.saturating_add(len - 1)))];
        let r = self.send(Method::Get, segments, &query, None, &range, user.is_none()).await?;
        match r.status() {
            206 if r.bytes().len() as u64 <= len => {
                let size = r.header("content-range").and_then(|v| v.rsplit_once('/')?.1.parse().ok());
                let size = size.unwrap_or(from + r.bytes().len() as u64);
                Ok(FilePart { size, bytes: r.into_bytes() })
            }
            206 | 200 => Err(HostError::Server(format!("asked for {len} bytes, given {}", r.bytes().len()))),
            status => Err(refusal(status, &r.text())),
        }
    }

    /// The plugin's own storage on the server.
    pub fn store(&self) -> PluginStore {
        PluginStore { host: self.clone(), whose: Whose::Plugin }
    }

    /// What the plugin keeps for the user the current call is for. Only
    /// while answering a call the server made for a user.
    pub fn user_store(&self) -> PluginStore {
        PluginStore { host: self.clone(), whose: Whose::Caller }
    }

    /// What the plugin keeps for `user` (their id), from anywhere: a job, an
    /// event, a call for someone else. The same documents as
    /// [`Self::user_store`] in a call for them. It writes here only for a
    /// user it already keeps something for: the first is kept in a call for
    /// them, with [`Self::user_store`].
    pub fn store_of(&self, user: &str) -> PluginStore {
        PluginStore { host: self.clone(), whose: Whose::User(user.to_owned()) }
    }

    /// The users the plugin keeps something for in `collection`, by id.
    pub async fn store_users(&self, collection: &str) -> Result<Vec<String>, HostError> {
        let query = pairs([("collection", Some(collection.to_owned()))]);
        let r: crate::StoreUsers =
            answer(&self.send(Method::Get, &["store", "users"], &query, None, &[], false).await?)?;
        Ok(r.users)
    }

    pub(crate) async fn send(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(String, String)],
        body: Option<&Value>,
        headers: &[(&str, String)],
        as_user: bool,
    ) -> Result<Response, HostError> {
        self.send_body(method, segments, query, body.map(Body::Json), headers, as_user).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: Query) -> Result<T, HostError> {
        let segments: Vec<&str> = path.split('/').collect();
        self.as_user(Method::Get, &segments, query, None).await
    }

    async fn post<T: DeserializeOwned>(&self, segments: &[&str], body: &impl Serialize) -> Result<T, HostError> {
        let body = json(body)?;
        self.as_user(Method::Post, segments, vec![], Some(&body)).await
    }

    /// `POST`s `item` for `user` on the plugin's own account (no grant).
    async fn for_user<T: DeserializeOwned>(
        &self,
        user: &str,
        segments: &[&str],
        item: &ItemRef,
    ) -> Result<T, HostError> {
        let body = json(&crate::RequestFor { item: item.clone(), for_user: Some(user.to_owned()) })?;
        answer(&self.send(Method::Post, segments, &[], Some(&body), &[], false).await?)
    }

    /// A call for the user the current one is for: none, and it isn't made.
    async fn as_user<T: DeserializeOwned>(
        &self,
        method: Method,
        segments: &[&str],
        query: Query,
        body: Option<&Value>,
    ) -> Result<T, HostError> {
        if caller().is_none() {
            return Err(HostError::NoCaller);
        }
        answer(&self.send(method, segments, &query, body, &[], true).await?)
    }
}

/// A plugin's storage on the server: JSON documents in collections. See
/// [`Host::store`], [`Host::user_store`] and [`Host::store_of`].
#[derive(Clone)]
pub struct PluginStore {
    host: Host,
    whose: Whose,
}

/// Whose documents a [`PluginStore`] reaches.
#[derive(Clone)]
enum Whose {
    /// The plugin's own.
    Plugin,
    /// The user the current call is for.
    Caller,
    /// A named user's, by id.
    User(String),
}

impl PluginStore {
    /// Whose it is, as a call's path says it, and whether that's the
    /// current call's user: with none, there's no one to call for.
    fn scope(&self) -> Result<(Vec<&str>, bool), HostError> {
        match &self.whose {
            Whose::Plugin => Ok((vec!["plugin"], false)),
            Whose::Caller if caller().is_none() => Err(HostError::NoCaller),
            Whose::Caller => Ok((vec!["user"], true)),
            Whose::User(user) => Ok((vec!["users", user], false)),
        }
    }

    async fn send(
        &self,
        method: Method,
        collection: &str,
        key: Option<&str>,
        query: &[(String, String)],
        body: Option<&Value>,
        expect: Expect,
    ) -> Result<Response, HostError> {
        let (scope, for_caller) = self.scope()?;
        let segments: Vec<&str> = ["store"].into_iter().chain(scope).chain([collection]).chain(key).collect();
        let headers: Vec<_> = expect.header().into_iter().collect();
        self.host.send(method, &segments, query, body, &headers, for_caller).await
    }

    /// A call on the file `sha256` of the user's: its bytes, or its `state`.
    pub(crate) async fn send_file(
        &self,
        method: Method,
        sha256: &str,
        state: bool,
        query: &[(&str, u64)],
        part: Option<&[u8]>,
    ) -> Result<Response, HostError> {
        if matches!(self.whose, Whose::Plugin) {
            return Err(HostError::Server("files are kept for a user, not for the plugin".into()));
        }
        let (scope, for_caller) = self.scope()?;
        let segments: Vec<&str> =
            ["files"].into_iter().chain(scope).chain([sha256]).chain(state.then_some("state")).collect();
        let query: Vec<_> = query.iter().map(|(k, v)| ((*k).to_owned(), v.to_string())).collect();
        self.host.send_body(method, &segments, &query, part.map(Body::Bytes), &[], for_caller).await
    }

    /// A document, if there is one.
    pub async fn get<T: DeserializeOwned>(
        &self,
        collection: &str,
        key: &str,
    ) -> Result<Option<StoredDoc<T>>, HostError> {
        let r = self.send(Method::Get, collection, Some(key), &[], None, Expect::Any).await?;
        if r.status() == 404 {
            return Ok(None);
        }
        answer(&r).map(Some)
    }

    /// Writes a document: `Ok(version)`, or `Err` with what's there if
    /// `expect` didn't hold. A write that fails is logged (its collection
    /// and key, never its value), whatever the caller does with it.
    pub async fn put<T: Serialize>(
        &self,
        collection: &str,
        key: &str,
        value: &T,
        expect: Expect,
    ) -> Result<Result<i64, StoreConflict>, HostError> {
        let out = async {
            let body = json(value)?;
            let r = self.send(Method::Put, collection, Some(key), &[], Some(&body), expect).await?;
            if r.status() == 409 {
                return Ok(Err(read(&r)?));
            }
            answer::<Written>(&r).map(|w| Ok(w.version))
        }
        .await;
        logged(collection, key, out)
    }

    /// Deletes a document: `Ok(true)`, `Ok(false)` if there was none, or
    /// `Err` with what's there if `expect` didn't hold.
    pub async fn delete(
        &self,
        collection: &str,
        key: &str,
        expect: Expect,
    ) -> Result<Result<bool, StoreConflict>, HostError> {
        let out = async {
            let r = self.send(Method::Delete, collection, Some(key), &[], None, expect).await?;
            match r.status() {
                204 => Ok(Ok(true)),
                404 => Ok(Ok(false)),
                409 => Ok(Err(read(&r)?)),
                _ => answer::<Value>(&r).map(|_| Ok(true)),
            }
        }
        .await;
        logged(collection, key, out)
    }

    /// A page of a collection, in key order, after `after`.
    pub async fn list<T: DeserializeOwned>(
        &self,
        collection: &str,
        after: Option<&str>,
        limit: Option<u32>,
    ) -> Result<DocPage<T>, HostError> {
        self.list_prefixed(collection, "", after, limit).await
    }

    /// Every document whose key starts with `prefix` (`""` for all), in key
    /// order, read `limit` at a time. Any page failing fails the read.
    pub async fn list_all<T: DeserializeOwned>(
        &self,
        collection: &str,
        prefix: &str,
        limit: Option<u32>,
    ) -> Result<Vec<StoredDoc<T>>, HostError> {
        crate::read_all(
            |after| async move { self.list_prefixed::<T>(collection, prefix, after.as_deref(), limit).await },
        )
        .await
    }

    /// A page of the documents whose keys start with `prefix`, in key
    /// order, after `after`.
    pub async fn list_prefixed<T: DeserializeOwned>(
        &self,
        collection: &str,
        prefix: &str,
        after: Option<&str>,
        limit: Option<u32>,
    ) -> Result<DocPage<T>, HostError> {
        let query = pairs([
            ("prefix", Some(prefix.to_owned()).filter(|p| !p.is_empty())),
            ("after", after.map(str::to_owned)),
            ("limit", limit.map(|l| l.to_string())),
        ]);
        answer(&self.send(Method::Get, collection, None, &query, None, Expect::Any).await?)
    }

    /// The documents `q` asks for, as many as it reads, and how many match.
    pub async fn query<T: DeserializeOwned>(&self, collection: &str, q: &DocQuery) -> Result<QueryPage<T>, HostError> {
        let body = json(q)?;
        answer(&self.send(Method::Post, collection, None, &[], Some(&body), Expect::Any).await?)
    }

    /// Every document `q` asks for, from its offset on (its limit is how
    /// many are read at a time). Any read failing fails it.
    pub async fn query_all<T: DeserializeOwned>(
        &self,
        collection: &str,
        q: &DocQuery,
    ) -> Result<Vec<StoredDoc<T>>, HostError> {
        let mut q = q.clone();
        let mut out = vec![];
        loop {
            let page = self.query::<T>(collection, &q).await?;
            let read = page.items.len();
            out.extend(page.items);
            q.offset += u32::try_from(read).unwrap_or(u32::MAX);
            if read == 0 || u64::from(q.offset) >= page.total {
                return Ok(out);
            }
        }
    }

    /// How many documents `q` asks for.
    pub async fn count(&self, collection: &str, q: &DocQuery) -> Result<u64, HostError> {
        let q = DocQuery { limit: Some(0), offset: 0, ..q.clone() };
        Ok(self.query::<Value>(collection, &q).await?.total)
    }
}

/// A store write's outcome, a failure logged (its collection and key, never
/// its value).
fn logged<T>(collection: &str, key: &str, out: Result<T, HostError>) -> Result<T, HostError> {
    if let Err(e) = &out {
        crate::log::warn!(collection = collection, key = key, error = e; "store write failed");
    }
    out
}

/// An answer's body: NDJSON (`application/x-ndjson`) read as a list of its lines.
fn read<T: DeserializeOwned>(r: &Response) -> Result<T, HostError> {
    let unexpected = |e: &dyn std::fmt::Display| HostError::Server(format!("unexpected answer: {e}"));
    if !r.header("content-type").is_some_and(|t| t.contains("ndjson")) {
        return r.json().map_err(|e| unexpected(&e));
    }
    let lines: Result<Vec<Value>, _> =
        r.text().lines().filter(|l| !l.trim().is_empty()).map(serde_json::from_str).collect();
    lines.and_then(|l| serde_json::from_value(Value::Array(l))).map_err(|e| unexpected(&e))
}

/// What the server answered: its body, or why it refused.
pub(crate) fn answer<T: DeserializeOwned>(r: &Response) -> Result<T, HostError> {
    if !r.is_success() {
        return Err(refusal(r.status(), &r.text()));
    }
    read(r)
}

/// What a failed answer says: a permission refused, or why it failed.
pub(crate) fn refusal(status: u16, body: &str) -> HostError {
    match serde_json::from_str::<ErrorBody>(body) {
        Ok(ErrorBody { error, permission: Some(permission), .. }) if status == 403 => {
            HostError::PermissionDenied { permission, message: error }
        }
        Ok(b) => HostError::Server(format!("HTTP {status}: {}", b.error)),
        Err(_) => HostError::Server(format!("HTTP {status}: {body}")),
    }
}
