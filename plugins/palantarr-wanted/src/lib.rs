//! palantarr-plugin-palantarr-wanted: what's wanted, for any media type. A wish is
//! grabbed once; a subscription (a match rule that stays open) takes every
//! new release it matches. Both are matched against the indexers' feed and
//! handed to the download client for each release's protocol, and what
//! finishes to whatever imports its media type. Where a catalogue offers
//! the media type, its titles can be wished for too.

use std::{collections::BTreeMap, sync::Arc};

use async_trait::async_trait;
use chrono::Utc;
use palantarr_manager::{Collection, Keyed, RssSyncSummary};
use palantarr_sdk::{
    AboutTitle, BrokerRequest, CalendarEntry, CalendarQuery, CheckOutcome, DispatchMode, Doc, Download,
    DownloadImported, Field, ImageSize, IndexerSearchRequest, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery,
    Manifest, MediaRemoveRequest, MediaType, NeededCapability, OfferedCapability, PluginCheck, PluginEvent, Release,
    RequestOutcome, RequestStatus, ScheduledJob, SearchQuery, SearchResult, Setting, SettingKind, TitleRemoved,
    runtime::{self, Host, ImageResponse, Plugin, PluginError},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const ID: &str = "palantarr-wanted";
const DEFAULT_MEDIA_TYPE: &str = "file";

/// Something wanted: a wish (grabbed once) or a subscription (`follow`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WantedEntry {
    pub id: String,
    pub media_type: String,
    pub title: String,
    /// The words a release's name must hold; the title's when empty.
    #[serde(default)]
    pub terms: String,
    #[serde(default)]
    pub follow: bool,
    /// The catalogue's id for it, when it's a catalogue's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalogue_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// `wanted`, `downloading` or `done`.
    pub status: String,
    #[serde(default)]
    pub grabs: Vec<Grab>,
}

/// A release handed to a download client, and when (RFC 3339).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Grab {
    pub release: String,
    pub at: String,
    /// What came of its download once finished, in words: imported, or
    /// why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import: Option<String>,
    /// Its download failed because its source was away: it may be taken
    /// again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_away: bool,
}

impl Keyed for WantedEntry {
    const COLLECTION: &'static str = "wanted";
    fn key(&self) -> &str {
        &self.id
    }
}

/// The words of `text`, lowercased: what names are matched by.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

impl WantedEntry {
    fn new(media_type: &str, title: &str, follow: bool) -> Self {
        let kind = if follow { "follow" } else { "wish" };
        WantedEntry {
            id: format!("{kind}-{media_type}-{}", palantarr_manager::slug(title, 80, "entry")),
            media_type: media_type.into(),
            title: title.trim().into(),
            follow,
            status: "wanted".into(),
            ..Default::default()
        }
    }

    /// Whether it wants `id` (a catalogue's id, else a title) as `media_type`.
    fn wants(&self, media_type: &str, id: &str) -> bool {
        let id = id.trim();
        self.media_type == media_type
            && match &self.catalogue_id {
                Some(c) => c == id,
                None => self.title.eq_ignore_ascii_case(id),
            }
    }

    /// Whether it takes `release`: still wanted, not grabbed already (but
    /// for one whose source was away), and its name holds every term.
    pub fn takes(&self, release: &Release) -> bool {
        let grabbed = self.grabs.iter().any(|g| g.release == release.title && !g.source_away);
        if (!self.follow && self.status != "wanted") || grabbed {
            return false;
        }
        let terms = words(if self.terms.trim().is_empty() { &self.title } else { &self.terms });
        let name = words(&release.title);
        !terms.is_empty() && terms.iter().all(|t| name.contains(t))
    }

    /// Whether it's searched for: a wish wanted again (grabbed before, its
    /// download failed), or a subscription with a release whose source was
    /// away. The feed gives neither again.
    fn searched_again(&self) -> bool {
        match self.follow {
            true => self.grabs.iter().any(|g| g.source_away),
            false => self.status == "wanted" && !self.grabs.is_empty(),
        }
    }

    /// Its grab whose download is `release` (else its last one still
    /// downloading), if that one hasn't finished before.
    fn unfinished(&self, release: &str) -> Option<usize> {
        let i = self.grabs.iter().position(|g| g.release == release);
        let i = i.or_else(|| self.grabs.iter().rposition(|g| g.import.is_none()))?;
        self.grabs[i].import.is_none().then_some(i)
    }

    fn to_item(&self) -> Item {
        let status =
            if self.follow { format!("Following · {} grabbed", self.grabs.len()) } else { self.status.clone() };
        let subtitle = match self.grabs.last().and_then(|g| g.import.as_deref()) {
            Some(import) => format!("{status} · {import}"),
            None => status,
        };
        Item {
            id: self.catalogue_id.clone().unwrap_or_else(|| self.title.clone()),
            media_type: self.media_type.clone(),
            title: self.title.clone(),
            subtitle: Some(subtitle),
            image: self.image.clone(),
            available: self.status == "done",
            fields: BTreeMap::from([(
                Field::status().id,
                if self.follow { "following" } else { self.status.as_str() }.into(),
            )]),
            ..Default::default()
        }
    }
}

/// A subscription as an admin sets it: a title and, optionally, the words
/// a release must hold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub media_type: String,
    pub title: String,
    #[serde(default)]
    pub terms: String,
}

/// The media types kept, by id and label, the subscriptions, and what a
/// torrent grabbed is seeded to when its indexer doesn't say.
#[derive(Clone, Debug)]
pub struct Config {
    pub media_types: Vec<(String, String)>,
    pub subscriptions: Vec<Subscription>,
    pub seed_goal: Option<palantarr_sdk::SeedGoal>,
}

impl Default for Config {
    fn default() -> Self {
        Self { media_types: vec![(DEFAULT_MEDIA_TYPE.into(), "Files".into())], subscriptions: vec![], seed_goal: None }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_owned();
        let media_types: Vec<(String, String)> = s
            .list("mediaTypes")
            .unwrap_or_default()
            .iter()
            .map(|v| (text(v, "id"), text(v, "label")))
            .filter(|(id, _)| !id.is_empty())
            .map(|(id, label)| (id.to_lowercase(), if label.is_empty() { id } else { label }))
            .collect();
        let subscriptions = s
            .list("subscriptions")
            .unwrap_or_default()
            .iter()
            .map(|v| Subscription {
                media_type: text(v, "media_type"),
                title: text(v, "title"),
                terms: text(v, "terms"),
            })
            .filter(|sub| !sub.title.is_empty())
            .collect();
        let defaults = Config::default();
        Config {
            media_types: if media_types.is_empty() { defaults.media_types } else { media_types },
            subscriptions,
            seed_goal: palantarr_manager::seed::read(&s),
        }
    }

    fn keeps(&self, media_type: &str) -> bool {
        self.media_types.iter().any(|(id, _)| id == media_type)
    }
}

#[derive(Clone, Default)]
pub struct Wanted {
    entries: Collection<WantedEntry>,
}

impl Wanted {
    /// The entry wanting `id` (a catalogue's id, else a title) as
    /// `media_type`, if any.
    async fn find(&self, media_type: &str, id: &str) -> Result<Option<WantedEntry>, PluginError> {
        Ok(self.entries.list().await?.into_iter().find(|e| e.wants(media_type, id)))
    }

    pub async fn request_with(&self, cfg: &Config, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let said = |status, why: &str| Ok(RequestOutcome { status, message: Some(why.into()) });
        if !cfg.keeps(&item.media_type) || item.item_id.trim().is_empty() {
            return said(RequestStatus::Declined, "Not a media type kept here");
        }
        if self.find(&item.media_type, &item.item_id).await?.is_some() {
            return said(RequestStatus::Approved, "Already wanted");
        }
        let entry = match palantarr_manager::catalogue_lookup(&item.media_type, &item.item_id)
            .await
            .inspect_err(|e| palantarr_sdk::log::warn!(item = item.item_id, error = e; "its title can't be looked up: wanted by its id"))
            .ok()
            .flatten()
            .and_then(|t| palantarr_manager::catalogue_item(t, &item.media_type))
        {
            Some(t) => WantedEntry {
                catalogue_id: Some(t.id),
                image: t.image,
                ..WantedEntry::new(&item.media_type, &t.title, false)
            },
            None => WantedEntry::new(&item.media_type, &item.item_id, false),
        };
        self.entries.put(&entry).await?;
        said(RequestStatus::Requested, "Wanted: grabbed when an indexer has it")
    }

    /// The configured subscriptions as entries, kept beside the wishes; one
    /// no longer configured is forgotten.
    async fn subscribed(&self, cfg: &Config) -> Result<(), PluginError> {
        let configured = |e: &WantedEntry| {
            cfg.subscriptions.iter().any(|s| s.media_type == e.media_type && s.title.eq_ignore_ascii_case(&e.title))
        };
        for gone in self.entries.list().await?.into_iter().filter(|e| e.follow && !configured(e)) {
            self.entries.delete(&gone.id).await?;
        }
        for sub in cfg.subscriptions.iter().filter(|s| cfg.keeps(&s.media_type)) {
            let followed = WantedEntry::new(&sub.media_type, &sub.title, true);
            let mut entry = self.entries.get(&followed.id).await?.unwrap_or(followed);
            if entry.terms != sub.terms || entry.grabs.is_empty() {
                entry.terms = sub.terms.clone();
                self.entries.put(&entry).await?;
            }
        }
        Ok(())
    }

    /// Takes each media type's feed and grabs what its wishes and
    /// subscriptions take; then searches for each wish wanted again (its
    /// download failed), as the feed won't give again what it gave before.
    pub async fn sync_with(&self, cfg: &Config) -> Result<RssSyncSummary, PluginError> {
        match runtime::host() {
            Some(host) => self.sync_on(&host, cfg).await,
            None => Ok(RssSyncSummary::default()),
        }
    }

    /// [`Self::sync_with`], asking `host`.
    pub async fn sync_on(&self, host: &Host, cfg: &Config) -> Result<RssSyncSummary, PluginError> {
        self.subscribed(cfg).await?;
        let all = self.entries.list().await?;
        let mut summary = RssSyncSummary::default();
        for (media_type, _) in &cfg.media_types {
            let wanted: Vec<WantedEntry> = all
                .iter()
                .filter(|e| &e.media_type == media_type && (e.follow || e.status == "wanted"))
                .cloned()
                .collect();
            let one =
                palantarr_manager::rss_sync(host, media_type, wanted, |entry, feed| self.grab(host, cfg, entry, feed))
                    .await?;
            summary = summary.and(one).and(self.search_again(host, cfg, media_type).await?);
        }
        Ok(summary)
    }

    /// Searches the indexers for each entry of `media_type` to search for
    /// again ([`WantedEntry::searched_again`]), by its terms, and grabs what
    /// it takes (a subscription, only what it had grabbed): how many, and
    /// the indexers that failed.
    async fn search_again(&self, host: &Host, cfg: &Config, media_type: &str) -> Result<RssSyncSummary, PluginError> {
        let again: Vec<WantedEntry> = self
            .entries
            .list()
            .await?
            .into_iter()
            .filter(|e| e.media_type == media_type && e.searched_again())
            .collect();
        let mut summary = RssSyncSummary::default();
        for entry in again {
            let query = if entry.terms.trim().is_empty() { entry.title.clone() } else { entry.terms.clone() };
            let asked = IndexerSearchRequest { query, ..Default::default() };
            let (mut found, failures) =
                palantarr_manager::indexer_search(host, media_type, asked).await.map_err(PluginError::upstream)?;
            if entry.follow {
                found.retain(|r| entry.grabs.iter().any(|g| g.release == r.title));
            }
            summary.grabbed += self.grab(host, cfg, entry, found.into()).await?;
            summary.failures.extend(failures);
        }
        Ok(summary)
    }

    /// Hands each release in `feed` that `entry` takes to a download
    /// client; a wish takes only the first. How many were taken.
    async fn grab(
        &self,
        host: &Host,
        cfg: &Config,
        mut entry: WantedEntry,
        feed: Arc<[Release]>,
    ) -> Result<usize, PluginError> {
        let mut grabbed = 0;
        for release in feed.iter() {
            if !entry.takes(release) {
                continue;
            }
            let (media_type, seed_goal) = (&entry.media_type, cfg.seed_goal.as_ref());
            let handed = palantarr_manager::hand_off(host, media_type, release, &entry.id, media_type, None, seed_goal);
            if handed.await.is_err() {
                continue;
            }
            entry.grabs.retain(|g| g.release != release.title);
            entry.grabs.push(Grab {
                release: release.title.clone(),
                at: Utc::now().to_rfc3339(),
                ..Default::default()
            });
            if !entry.follow {
                entry.status = "downloading".into();
            }
            grabbed += 1;
        }
        if grabbed > 0 {
            self.entries.put(&entry).await?;
        }
        Ok(grabbed)
    }

    /// A download it started (one naming an entry) that finished is handed
    /// to whatever imports its media type, once, and a wish is done; one
    /// that failed or stalled makes a wish wanted again, that release not
    /// taken again unless its source was away. Another's download isn't its
    /// to hand over.
    pub async fn on_event_with(&self, event: &PluginEvent) -> Result<(), PluginError> {
        let Some(id) = event.payload_as::<Download>().and_then(|d| d.item_id) else { return Ok(()) };
        let Some(mut entry) = self.entries.get(&id).await? else { return Ok(()) };
        // It hands its releases off filed under their media type.
        let (media_type, category) = (entry.media_type.as_str(), entry.media_type.as_str());
        if let Some(d) = palantarr_manager::finished(event, media_type, category) {
            let Some(i) = entry.unfinished(&d.title) else { return Ok(()) };
            let import = hand_over(&palantarr_manager::served()?, &entry.media_type, d).await;
            entry.grabs[i].import = Some(import);
            if !entry.follow {
                entry.status = "done".into();
            }
        } else if let Some(d) = palantarr_manager::gone_wrong(event, media_type, category) {
            if let Some(i) = entry.unfinished(&d.title) {
                entry.grabs[i].source_away = d.source_away;
            }
            if !entry.follow {
                entry.status = "wanted".into();
            }
        } else {
            return Ok(());
        }
        self.entries.put(&entry).await
    }

    /// Forgets the wish for `id` (a catalogue's id, else its title) as
    /// `media_type`; a subscription goes when its setting does.
    pub async fn remove(&self, media_type: &str, id: &str) -> Result<TitleRemoved, PluginError> {
        let wish = self.entries.list().await?.into_iter().find(|e| !e.follow && e.wants(media_type, id));
        let Some(entry) = wish else {
            return Err(PluginError::BadRequest(format!("no wish for {id:?}")));
        };
        self.entries.delete(&entry.id).await?;
        Ok(TitleRemoved { item_id: id.into(), title: entry.title, ..Default::default() })
    }
}

/// Hands finished download `d` to whatever imports `media_type`
/// (`download.import`, without Wanted's id for it): what came of it, in words.
async fn hand_over(host: &Host, media_type: &str, d: Download) -> String {
    let asked = BrokerRequest::new(service::DOWNLOAD_IMPORT)
        .media_type(media_type)
        .payload(serde_json::json!(Download { item_id: None, ..d }));
    match host.call_capability(&asked).await {
        Ok(r) => match (r.answers.first(), r.failures.first()) {
            (Some(a), _) => match serde_json::from_value::<DownloadImported>(a.payload.clone()) {
                Ok(filed) => format!("imported by {} as {}", a.plugin, filed.title),
                Err(_) => format!("imported by {}", a.plugin),
            },
            (None, Some(failed)) => format!("not imported: {failed}"),
            (None, None) => nothing_imports(media_type),
        },
        Err(e) => format!("not imported: {e}"),
    }
}

fn nothing_imports(media_type: &str) -> String {
    format!("nothing imports {media_type}: the file stays in the download folder")
}

/// The Doctor's `imports` check: whether, for each media type kept here,
/// a live plugin would take a finished download.
pub async fn imports_on(host: &Host, cfg: &Config) -> CheckOutcome {
    let mut unimported = Vec::new();
    for (media_type, _) in &cfg.media_types {
        match host.providers(service::DOWNLOAD_IMPORT, Some(media_type)).await {
            Ok(importers) if importers.is_empty() => unimported.push(format!(
                "Wanted grabs {media_type} but nothing imports it: the files stay in the download folder"
            )),
            Ok(_) => {}
            Err(e) => return CheckOutcome::failed(e.to_string()),
        }
    }
    if unimported.is_empty() {
        CheckOutcome::ok("Something imports every media type grabbed")
    } else {
        CheckOutcome::failed(unimported.join("; "))
    }
}

/// The manifest, for what `cfg` keeps: each need once, for every media
/// type kept.
fn manifest_for(cfg: &Config) -> Manifest {
    let media_types = cfg
        .media_types
        .iter()
        .map(|(id, label)| {
            MediaType::new(id.clone(), label.clone()).field(Field::status()).browsed_by(Field::status().id)
        })
        .collect();
    let kept: Vec<String> = cfg.media_types.iter().map(|(id, _)| id.clone()).collect();
    let needs = [
        NeededCapability::new(service::INDEXER_SEARCH)
            .required()
            .reason("Read the indexers' latest releases for what's wanted"),
        NeededCapability::new(service::DOWNLOAD_SUBMIT)
            .required()
            .mode(DispatchMode::One)
            .reason("Hand a release to the download client for its protocol"),
        NeededCapability::new(service::DOWNLOAD_IMPORT)
            .mode(DispatchMode::One)
            .reason("Hand a finished download to whatever imports its media type"),
        NeededCapability::new(service::CATALOGUE_SEARCH).reason("Offer a catalogue's titles to wish for"),
        NeededCapability::new(service::CATALOGUE_LOOKUP)
            .mode(DispatchMode::One)
            .reason("Name a catalogue's title when it's wished for"),
    ]
    .map(|need| NeededCapability { media_types: kept.clone(), ..need })
    .to_vec();
    Manifest {
        uses: vec![palantarr_sdk::uses::Use::Manager],
        id: ID.into(),
        name: "Palantarr Wanted".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        media_types,
        offers: vec![
            OfferedCapability::new(service::LIBRARY),
            OfferedCapability::new(service::SEARCH),
            OfferedCapability::new(service::REQUEST),
            OfferedCapability::new(service::LOOKUP),
            OfferedCapability::new(service::CALENDAR),
            OfferedCapability::new(service::MEDIA_REMOVE),
        ],
        needs,
        subscriptions: palantarr_manager::subscriptions(),
        jobs: vec![
            ScheduledJob::every("rss-sync", "RSS sync", 900)
                .describe("Take the indexers' latest releases and grab what's wanted."),
        ],
        settings: settings(),
        checks: vec![PluginCheck { id: "imports".into(), label: "Something imports what it grabs".into() }],
        docs: vec![
            Doc::operating(
                "Wanted",
                "Wanted lets you ask for anything by name, for media types that have no manager of their own, and fetches it when a release appears.",
            ),
            Doc::administering("Wanted", "Wishes and subscriptions for any media type."),
        ],
        ..Default::default()
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("mediaTypes", "Media types", SettingKind::List)
            .describe("What's kept here, by media type id and label; files when none are set.")
            .fields(vec![
                Setting::new("id", "Media type", SettingKind::Text).required().describe("Its id, such as file."),
                Setting::new("label", "Label", SettingKind::Text).describe("What it's called, such as Files."),
            ]),
        Setting::new("subscriptions", "Subscriptions", SettingKind::List)
            .describe("Match rules that stay open: every new release whose name holds the words is grabbed.")
            .fields(vec![
                Setting::new("media_type", "Media type", SettingKind::Text)
                    .required()
                    .describe("The id of one kept here, such as file."),
                Setting::new("title", "Title", SettingKind::Text)
                    .required()
                    .describe("What it's listed as in the library."),
                Setting::new("terms", "Words", SettingKind::Text)
                    .describe("The words a release's name must hold; the title's when empty."),
            ]),
    ]
    .into_iter()
    .chain(palantarr_manager::seed::settings())
    .collect()
}

#[async_trait]
impl Plugin for Wanted {
    fn manifest(&self) -> Manifest {
        manifest_for(&Config::now())
    }

    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let mut items: Vec<Item> = self
            .entries
            .list()
            .await?
            .iter()
            .filter(|e| q.wants_media(&e.media_type))
            .map(WantedEntry::to_item)
            .collect();
        items.sort_by_key(|i| i.title.to_lowercase());
        Ok(items)
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let wanted = q.q.trim();
        if wanted.is_empty() {
            return Ok(vec![]);
        }
        let cfg = Config::now();
        let mut out = Vec::new();
        for (media_type, _) in cfg.media_types.iter().filter(|(id, _)| q.wants_media(id)) {
            for item in palantarr_manager::catalogue_search(media_type, wanted, 20).await? {
                let kept = self.find(media_type, &item.id).await?;
                out.push(SearchResult { item: kept.map_or(item, |e| e.to_item()), in_library: false });
            }
            let kept = self.find(media_type, wanted).await?;
            let item = Item {
                id: wanted.into(),
                media_type: media_type.clone(),
                title: wanted.into(),
                subtitle: Some("Want it: grabbed when an indexer has it".into()),
                ..Default::default()
            };
            out.push(SearchResult { item: kept.map_or(item, |e| e.to_item()), in_library: false });
        }
        Ok(out)
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if let Some(kept) = self.find(media_type, id).await? {
            return Ok(Some(kept.to_item()));
        }
        let titled = palantarr_manager::catalogue_lookup(media_type, id).await.map_err(PluginError::Upstream)?;
        Ok(titled.and_then(|t| palantarr_manager::catalogue_item(t, media_type)))
    }

    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        palantarr_manager::catalogue_image(reference, size).await
    }

    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_with(&Config::now(), &item).await
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let entries = self.entries.list().await?;
        Ok(palantarr_manager::request_statuses(
            items,
            |i| entries.iter().find(|e| e.wants(&i.media_type, &i.item_id)).map(|e| e.status.as_str()),
            &["done"],
        ))
    }

    async fn calendar(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let mut out = Vec::new();
        for entry in self.entries.list().await? {
            for grab in &entry.grabs {
                let Some(day) = grab.at.get(..10).and_then(|d| query.day(d)) else { continue };
                out.push(CalendarEntry {
                    id: format!("{}:{}", entry.id, grab.release),
                    media_type: entry.media_type.clone(),
                    title: grab.release.clone(),
                    subtitle: Some(entry.title.clone()),
                    label: "Grabbed".into(),
                    image: entry.image.clone(),
                    ..CalendarEntry::all_day(day)
                });
            }
        }
        out.sort_by_key(|e| e.at);
        Ok(out)
    }

    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.on_event_with(&event).await
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "imports" => Ok(imports_on(&palantarr_manager::served()?, &Config::now()).await),
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::MEDIA_REMOVE => {
                let asked = MediaRemoveRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
                Ok(serde_json::json!(self.remove(&asked.media_type, &asked.item_id).await?))
            }
            _ => Err(PluginError::Unsupported),
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        match id {
            "rss-sync" => Ok(JobOutcome::ok(self.sync_with(&Config::now()).await?.said())),
            _ => Err(PluginError::Unsupported),
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Wanted, Wanted::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_validates() {
        let m = Wanted::default().manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert_eq!(m.name, "Palantarr Wanted");
    }

    #[test]
    fn each_need_is_declared_once_for_every_media_type_kept() {
        let kept = |id: &str| (id.to_owned(), id.to_owned());
        let m = manifest_for(&Config { media_types: vec![kept("movie"), kept("file")], ..Config::default() });
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        let import = m.needs.iter().find(|n| n.capability == "download.import").unwrap();
        assert_eq!(
            (import.media_types.as_slice(), import.required),
            (["movie".to_owned(), "file".to_owned()].as_slice(), false)
        );
    }

    #[test]
    fn a_release_is_taken_by_its_words() {
        let release = |title: &str| Release { title: title.into(), ..Default::default() };
        let mut wish = WantedEntry::new("file", "Debian 13 netinst", false);
        assert!(wish.takes(&release("debian-13.0-NETINST_amd64.iso")));
        assert!(!wish.takes(&release("debian-12-netinst.iso")));
        wish.status = "downloading".into();
        assert!(!wish.takes(&release("debian-13-netinst.iso")));
        let mut follow = WantedEntry { terms: "alpine x86_64".into(), ..WantedEntry::new("file", "Alpine", true) };
        follow.grabs.push(Grab { release: "alpine-3.21-x86_64.iso".into(), ..Default::default() });
        assert!(!follow.takes(&release("alpine-3.21-x86_64.iso")));
        assert!(follow.takes(&release("alpine-3.22-x86_64.iso")));
        assert!(!follow.takes(&release("alpine-3.22-aarch64.iso")));
    }
}
