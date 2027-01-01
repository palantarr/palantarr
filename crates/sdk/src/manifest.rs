//! What a plugin is and offers: its [`Manifest`], read at `GET /v1/manifest`,
//! and the names it may use.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    API_VERSION, ArtworkRole, Dataset, Doc, Fill, MediaType, NeededCapability, OfferedCapability, PluginCheck,
    PluginReport, PremadeFrontend, ScheduledJob, Setting, SidebarGroup, Slot, StoreBound, StoreIndex, View, Viewer,
    uses,
};
#[cfg(doc)]
use crate::{SHELL_SLOTS, service, settings};

/// What a plugin is and what it can do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Manifest {
    /// Unique among the plugins on one server, e.g. `demo-books`.
    pub id: String,
    /// Shown in the UI, e.g. `Demo books`.
    pub name: String,
    /// The plugin's own version.
    pub version: String,
    /// The contract version it speaks: [`API_VERSION`].
    pub api_version: String,
    /// What of the contract it can't do without, by name
    /// ([`crate::features`]): a server that lacks one refuses it, rather
    /// than drop what it doesn't know. The SDK names what's declared here
    /// that has a name; a plugin adds what only its code relies on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// The kinds of media it handles.
    pub media_types: Vec<MediaType>,
    /// Places it adds to the app: a sidebar entry each, and the UI behind it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<View>,
    /// Slots it offers in its own screens, for other plugins to fill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    /// What it puts in slots: the shell's ([`SHELL_SLOTS`]) or other
    /// plugins'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<Fill>,
    /// Media viewers contributed by this plugin, matched against item asset content types.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewers: Vec<Viewer>,
    /// What it needs set to work: see [`settings`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
    /// Checks of its own for the Doctor, answered at `GET /v1/checks/{id}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<PluginCheck>,
    /// Documentation pages, served under `GET /v1/docs/{path}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub docs: Vec<Doc>,
    /// Structured tabular datasets (metrics, inventory, status rows) exposed
    /// at `GET /v1/datasets/{id}` for Reports and self-service queries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub datasets: Vec<Dataset>,
    /// Canned report templates contributed by this plugin, shown in Reports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<PluginReport>,
    /// Extra outbound hostnames (e.g. `api.example.com`) an in-process `.wasm`
    /// plugin may contact beyond its configured URL settings and the server.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_hosts: Vec<String>,
    /// Artwork roles this plugin can resolve via [`service::ARTWORK`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork_roles: Vec<ArtworkRole>,
    /// External-id schemes this plugin resolves artwork for (e.g. `filmref`, `showref`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork_schemes: Vec<String>,
    /// It takes art from a title's own files, for a lookup naming its
    /// `item`. Pages ask by `external_ids` alone, so with this and no
    /// `artwork_schemes` they never ask it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub artwork_from_files: bool,
    /// The services it offers: the core's ([`service`]) and other plugins'
    /// (`POST /v1/capabilities/{capability}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<OfferedCapability>,
    /// Generic inter-plugin capabilities this plugin asks the broker to call (`POST /api/v1/broker/call`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<NeededCapability>,
    /// Permissions beyond a user's everyday ones (browsing, requests, their
    /// own settings, downloads, keeping offline) this plugin uses on the
    /// plugin API when it acts for a user who has them, by name (`manage_plugins`,
    /// `manage_users`, `approve_requests`, `run_fixes`). Each needs an
    /// admin's approval; without it the plugin acts with the everyday ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts_with: Vec<String>,
    /// Event kinds this plugin subscribes to (`POST /v1/events`), supporting exact names,
    /// prefix wildcards (`media.*`), or `*`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subscriptions: Vec<String>,
    /// Scheduled background jobs the core runs once across the cluster (`POST /v1/jobs/{id}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<ScheduledJob>,
    /// Premade custom frontend (portal) templates this plugin supplies for one-click admin setup.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frontends: Vec<PremadeFrontend>,
    /// Named sidebar groups this plugin declares for organizing views.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidebar_groups: Vec<SidebarGroup>,
    /// Optional mapping from this plugin's `view.id` to a sidebar group id
    /// (unqualified `"<group_id>"` for a group declared by this plugin, or
    /// `"<plugin>:<group_id>"` for a `shareable` group declared by another plugin).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub view_groups: BTreeMap<String, String>,
    /// Starter prompts for an assistant plugin (one offering `llm`) to
    /// suggest, e.g. a book plugin's "Suggest me a novel like …". Unused when
    /// no such plugin is installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<SuggestedPrompt>,
    /// The origins its screens reach from the browser (`https://host[:port]`,
    /// e.g. where a model's weights are). A framed screen gets no network but
    /// these, and only when the plugin is signed; an in-app screen is the
    /// app's own and isn't held to them. Shown to admins on the plugins page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connect: Vec<String>,
    /// What it's for, as the Plugins page says it and filters by; what it
    /// offers implies more (see `Manifest::uses`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<uses::Use>,
    /// Indexes on its storage, for the fields its queries filter on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub store_indexes: Vec<StoreIndex>,
    /// The collections of its storage it can fill again, and how much each
    /// may take: past it, what was used longest ago is let go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub store_bounds: Vec<StoreBound>,
    /// It works on files on the shared media volume (`/media`), read and
    /// written: deployments mount it there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub media_volume: bool,
    /// Where the outside tool it talks to usually runs, when that isn't the
    /// public internet: a deployment that limits its way out (the chart's
    /// network policies) has to be given that address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<Upstream>,
    /// Programs outside palantarr it runs, once an admin approves each,
    /// through the launcher of a server on the user's own machine
    /// (`POST /api/v1/launches`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<crate::programs::Program>,
    /// Files it needs and doesn't ship, which any server fetches, checks
    /// and keeps for it, once an admin approves each set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_sets: Vec<crate::FileSet>,
    /// How its per-user collections travel between a device's server and
    /// the server it follows: each follows the user, keeping both copies on
    /// a conflict, unless declared here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_collections: Vec<crate::UserCollection>,
    /// It adds to what a user takes away with them, and takes it back
    /// (`POST /v1/user-data/take`, `/bring-doc` and `/bring`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_data: bool,
    /// The collections of its own that name users: each given to them by
    /// `take`, or why it isn't theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names_users: Vec<crate::NamesUsers>,
    /// Whether a device keeping a copy of its server runs this plugin
    /// itself, and who puts it there. The server hands it the plugin's
    /// WebAssembly module (`GET /v1/module`; one it hosts, the module it
    /// runs). For one that needs no more than the plugin API: on a device
    /// nothing else is approved, and the hosts it names stay shut.
    #[serde(default, skip_serializing_if = "OnDevices::is_no")]
    pub on_devices: OnDevices,
    /// The version of what it keeps in the server's store: raised when a
    /// version of the plugin before this one couldn't read it. The server
    /// refuses an older version of the plugin once this one has written, and
    /// asks this one to bring what's there forward
    /// (`POST /v1/data/bring-forward`).
    #[serde(default, skip_serializing_if = "unnumbered")]
    pub data_version: u32,
    /// The plugins, by id, whose stored data it can take over: it reads
    /// their collections as its own, its `data_version` goes on from
    /// theirs, and it answers `POST /v1/data/bring-forward`. An admin says
    /// when, with the other stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<String>,
}

fn unnumbered(version: &u32) -> bool {
    *version == 0
}

/// What the server asks a plugin whose store holds data of an earlier
/// [`Manifest::data_version`] (`POST /v1/data/bring-forward`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BringForward {
    /// The oldest version some of it may be of: 0, from before it was
    /// numbered.
    pub from: u32,
}

/// How a plugin is used on a device that keeps a copy of its server
/// ([`Manifest::on_devices`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum OnDevices {
    /// Only on the server.
    #[default]
    No,
    /// Each device takes it by itself, and each later version, so its
    /// screens work with the server out of reach.
    Always,
    /// Offered: the device's user installs it, and each later version. For
    /// one that's given something of the device's, its folders say.
    OnRequest,
    /// The same, for files other programs keep on the device: one whose
    /// system hides those from the app isn't offered it.
    OnRequestForSharedFolders,
    /// One a newer SDK names: no device takes it.
    #[serde(other)]
    Unknown,
}

impl OnDevices {
    fn is_no(&self) -> bool {
        *self == OnDevices::No
    }

    /// Whether a device may take the plugin's module, by itself or when its
    /// user asks.
    pub fn takes_it(self) -> bool {
        !matches!(self, OnDevices::No | OnDevices::Unknown)
    }

    /// Whether the device's user installs it, not the device by itself.
    pub fn on_request(self) -> bool {
        matches!(self, OnDevices::OnRequest | OnDevices::OnRequestForSharedFolders)
    }

    /// Whether it's for files other programs keep on the device.
    pub fn needs_shared_folders(self) -> bool {
        self == OnDevices::OnRequestForSharedFolders
    }
}

impl Manifest {}

/// An empty manifest in this contract version: start from it with
/// `Manifest { id, name, .., ..Default::default() }`, so a field added to the
/// contract later doesn't break the plugin.
impl Default for Manifest {
    fn default() -> Self {
        Manifest {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            api_version: API_VERSION.into(),
            requires: vec![],
            media_types: vec![],
            views: vec![],
            slots: vec![],
            fills: vec![],
            viewers: vec![],
            settings: vec![],
            checks: vec![],
            docs: vec![],
            datasets: vec![],
            reports: vec![],
            allowed_hosts: vec![],
            artwork_roles: vec![],
            artwork_schemes: vec![],
            artwork_from_files: false,
            offers: vec![],
            needs: vec![],
            acts_with: vec![],
            subscriptions: vec![],
            jobs: vec![],
            frontends: vec![],
            sidebar_groups: vec![],
            view_groups: BTreeMap::new(),
            prompts: vec![],
            connect: vec![],
            uses: vec![],
            store_indexes: vec![],
            store_bounds: vec![],
            media_volume: false,
            upstream: None,
            programs: vec![],
            file_sets: vec![],
            user_collections: vec![],
            user_data: false,
            names_users: vec![],
            on_devices: OnDevices::No,
            data_version: 0,
            replaces: vec![],
        }
    }
}

impl Manifest {
    /// The plugin `id`, shown as `name`, at its `version`.
    pub fn new(id: impl Into<String>, name: impl Into<String>, version: impl Into<String>) -> Self {
        Manifest { id: id.into(), name: name.into(), version: version.into(), ..Default::default() }
    }

    /// A manager of `media_type`'s titles, answering for them
    /// ([`service::TITLES`]).
    pub fn manager(
        id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        media_type: MediaType,
    ) -> Self {
        Manifest {
            media_types: vec![media_type],
            offers: OfferedCapability::each(&crate::service::TITLES),
            uses: vec![uses::Use::Manager],
            ..Self::new(id, name, version)
        }
    }

    /// Offering `offers` too.
    pub fn offering(mut self, offers: impl IntoIterator<Item = OfferedCapability>) -> Self {
        self.offers.extend(offers);
        self
    }

    /// The priority it offers `service` at, for `media_type` and `tag` when
    /// given (its best, of several offers); none if it doesn't. An offer of
    /// no media types is for the plugin's own.
    pub fn offer(&self, service: &str, media_type: Option<&str>, tag: Option<&str>) -> Option<i32> {
        self.offers
            .iter()
            .filter(|o| o.capability == service)
            .filter(|o| {
                media_type.is_none_or(|mt| match o.media_types.is_empty() {
                    true => self.media_types.is_empty() || self.media_types.iter().any(|m| m.id == mt),
                    false => o.media_types.iter().any(|m| m == mt),
                })
            })
            .filter(|o| tag.is_none_or(|t| o.tags.iter().any(|ot| ot == t)))
            .map(|o| o.priority)
            .min()
    }

    /// Whether it offers `service` at all.
    pub fn offers(&self, service: &str) -> bool {
        self.offer(service, None, None).is_some()
    }
}

/// Where a plugin's outside tool usually runs ([`Manifest::upstream`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Upstream {
    /// On the local network or in the cluster: self-hosted.
    Local,
    /// One a newer SDK names.
    #[serde(other)]
    Unknown,
}

/// A starter prompt a plugin suggests to an assistant (see
/// [`Manifest::prompts`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SuggestedPrompt {
    /// Unique within the plugin.
    pub id: String,
    /// The short text shown, e.g. "A novel like …".
    pub label: String,
    /// The text put in the prompt box, for the user to finish.
    pub prompt: String,
    /// The media type it's about, if one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// A permission the user must have to be offered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

/// Lower-case letters, digits, `.`, `-`, and `_`, starting with a letter.
pub fn is_capability_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
}

/// A valid event subscription pattern: `*`, `<prefix>.*`, or an exact event kind.
pub fn is_event_pattern(s: &str) -> bool {
    if s == "*" {
        return true;
    }
    if let Some(prefix) = s.strip_suffix(".*") {
        return is_capability_name(prefix);
    }
    is_capability_name(s)
}

/// Returns true if an event kind matches a declared subscription pattern.
pub fn event_matches(pattern: &str, kind: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        return kind.starts_with(prefix) && kind.as_bytes().get(prefix.len()) == Some(&b'.');
    }
    pattern == kind
}

/// Lower-case letters, digits and hyphens, starting with a letter: a
/// plugin's id, and the other ids a manifest declares.
pub fn is_id(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `https://host` or `https://host:port`: no path, query, user or fragment.
pub fn is_https_origin(o: &str) -> bool {
    let Some(rest) = o.strip_prefix("https://") else { return false };
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::service;

    use super::*;

    #[test]
    fn a_screens_origins_are_https_origins_and_nothing_more() {
        for ok in ["https://models.example", "https://cdn.example.org:8443", "https://a-b.example"] {
            assert!(is_https_origin(ok), "{ok}");
        }
        for bad in [
            "http://models.example",
            "https://models.example/",
            "https://models.example/weights",
            "https://user@models.example",
            "https://models.example?x",
            "https://",
            "https://.example",
            "https://models.example:",
            "https://models.example:99999x",
            "*",
        ] {
            assert!(!is_https_origin(bad), "{bad}");
        }
        let m = Manifest { id: "p".into(), connect: vec!["http://x.example".into()], ..Default::default() };
        assert!(m.problems().iter().any(|p| p.starts_with("connect")), "{:?}", m.problems());
        // Absent, it's not written, and an old manifest reads without it.
        let v = serde_json::to_value(Manifest { id: "p".into(), ..Default::default() }).unwrap();
        assert!(v.get("connect").is_none());
        let back: Manifest = serde_json::from_value(v).unwrap();
        assert!(back.connect.is_empty());
    }

    #[test]
    fn an_offer_covers_the_plugins_media_types_unless_it_names_its_own() {
        let m = Manifest {
            media_types: vec![MediaType::new("book", "Books")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new("thing.lookup").media_type("comic").priority(3),
                OfferedCapability::new("thing.fetch").tag("http"),
            ],
            ..Default::default()
        };
        assert_eq!(m.offer(service::LIBRARY, Some("book"), None), Some(0));
        assert_eq!(m.offer(service::LIBRARY, Some("movie"), None), None);
        assert_eq!(m.offer(service::LIBRARY, None, None), Some(0));
        assert_eq!(m.offer("thing.lookup", Some("comic"), None), Some(3));
        assert_eq!(m.offer("thing.lookup", Some("book"), None), None);
        assert_eq!(m.offer("thing.fetch", Some("book"), Some("http")), Some(0));
        assert_eq!(m.offer("thing.fetch", None, Some("nzb")), None);
        assert_eq!(m.offer(service::CALENDAR, None, None), None);
        // A plugin of no media type offers for any.
        let any = Manifest { offers: vec![OfferedCapability::new("thing.fetch")], ..Default::default() };
        assert_eq!(any.offer("thing.fetch", Some("movie"), None), Some(0));
    }

    #[test]
    fn a_manager_answers_for_its_media_types_titles_and_offers_more_as_asked() {
        let m = Manifest::manager("zines-a", "Zines A", "1", MediaType::new("zine", "Zines"))
            .offering(OfferedCapability::each_for(&["queue", "history"], &["zine", "map"]));
        assert_eq!((m.id.as_str(), m.name.as_str(), m.version.as_str()), ("zines-a", "Zines A", "1"));
        assert_eq!((m.api_version.as_str(), m.uses.as_slice()), (API_VERSION, [uses::Use::Manager].as_slice()));
        for s in service::TITLES {
            assert_eq!(m.offer(s, Some("zine"), None), Some(0), "{s}");
        }
        assert_eq!(m.offer("history", Some("map"), None), Some(0));
        assert_eq!(m.offers.len(), 7);
        assert!(m.problems().is_empty(), "{:?}", m.problems());
    }

    #[test]
    fn a_manifest_from_before_contributions_still_reads_and_writes_the_same() {
        let old = json!({"id": "x", "name": "X", "version": "1", "api_version": "v1",
                         "media_types": [], "offers": [{"capability": "calendar"}]});
        let m: Manifest = serde_json::from_value(old.clone()).unwrap();
        assert!(m.views.is_empty() && m.slots.is_empty() && m.fills.is_empty());
        assert_eq!(serde_json::to_value(&m).unwrap(), old);
        assert!(m.problems().is_empty());
    }
}
