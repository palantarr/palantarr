//! A device's copy of the server it follows (see [`crate::follow`]), kept in
//! its data folder so it works offline:
//!
//! - the listing as last seen there ([`LISTING`]): the server's merged
//!   library, media types and calendar (a window around today), taken
//!   every [`LISTING_EVERY`] by a pass that gets through, and in this
//!   server's merged views (the library, its counts, the media types,
//!   search and the calendar) beside its own plugins' items ([`views`]);
//! - items kept offline ([`KEPT`]`/<plugin>/<media type>/<item>`): an
//!   item's files fetched as ones to keep (`.../keep/`, for who has
//!   `keep_offline` there, and its policies), its art beside them (`art/`),
//!   in a folder named in what was kept ([`RECORD`]), checked on start and
//!   whenever it's listed or served. A new copy replaces it only once
//!   whole ([`keeping`]), and with what opens it here ([`openers`]). One
//!   the server converts as it plays may be kept converted instead
//!   (`KeepRules::converted`): its parts one after another in one file;
//! - and what looks after them ([`tending`]): a kept item the server has
//!   another copy of is kept again, and the user's rules ([`rules`]) keep
//!   what they asked for or tagged, under a limit.
//!
//! In the library, a listed item is available when it's kept here with
//! every file still there: `available` means playable from here (the page
//! says so, `available_here`). A kept item's art is its own, beside it;
//! a held item's (available there) is the server's, passed through and
//! never kept, so offline it's out of reach and the page shows a
//! placeholder. A title held neither there nor here (wanted, upcoming)
//! has its art passed through and a thumbnail of it kept ([`ART_CACHE`],
//! [`art_cache`]), which answers offline; dropped once it's held.
//!
//! Its files are served as the server's downloads would be (`GET
//! /api/v1/downloads/...` for a plugin not running here), so a viewer
//! plays a kept item with the server out of reach.

mod art_cache;
mod book;
mod for_plugins;
mod keeping;
mod openers;
mod playing;
mod routes;
pub(crate) use routes::read;
mod rules;
mod tending;
mod unfinished;
mod views;

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use chrono::{DateTime, Days, Utc};
use palantarr_api::{KeepProgress, KeepRules, KeptItem, KeptItems, RequestedItems, ServerCopy};
use palantarr_sdk::{
    CalendarEntry, Field, FromPlugin, Item, ItemRef, LibraryPage, MediaAsset, MediaTypeView, MergedCalendar,
    ProgressItem,
    file_names::folder_name,
    http::encode_component as enc,
    sync::{Locked as _, RwLocked as _},
};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt as _;

pub(crate) use for_plugins::{file_for_plugin, list_for_plugin};
pub use keeping::OnFetching;
pub use routes::routes;
pub(crate) use routes::{kept_assets, kept_file, refused};
pub(crate) use views::{add_media_types, listed, listed_calendar};

use self::{
    art_cache::ArtCache,
    book::Book,
    keeping::Fetching,
    openers::{KeptNeed, Openers},
    playing::Plays,
    rules::KeptBy,
    tending::Lately,
};
use crate::follow::Follow;

/// Where thumbnails of art for titles not held are kept, in the data folder.
pub const ART_CACHE: &str = "art-cache";
/// The most those thumbnails take, unless set (`PALANTARR_ART_CACHE_MB`).
pub const ART_CACHE_DEFAULT: u64 = 200 << 20;
/// How often the listing is taken again.
pub const LISTING_EVERY: Duration = Duration::from_secs(10 * 60);
/// Where items are kept, in the data folder.
pub const KEPT: &str = "kept";
/// The listing as last seen, in the data folder.
pub const LISTING: &str = "followed-listing.json";
/// What was kept of an item, in its folder.
const RECORD: &str = "kept.json";
/// An item's art, in its folder.
const ART: &str = "art";
/// Items asked for a page at a time, taking the listing.
const LISTING_PAGE: usize = 500;
/// The calendar taken: the days before today, and after.
const CALENDAR_BEHIND: Days = Days::new(30);
const CALENDAR_AHEAD: Days = Days::new(120);
/// The most one page of the listing may hold.
const LISTING_PAGE_MAX: usize = 64 << 20;

/// One item of the server followed: its plugin there, media type and id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemKey {
    pub plugin: String,
    pub media_type: String,
    pub item_id: String,
}

impl ItemKey {
    pub fn new(plugin: &str, media_type: &str, item_id: &str) -> ItemKey {
        ItemKey { plugin: plugin.into(), media_type: media_type.into(), item_id: item_id.into() }
    }

    fn of(i: &FromPlugin<Item>) -> ItemKey {
        ItemKey::new(&i.plugin, &i.item.media_type, &i.item.id)
    }

    fn named(i: &FromPlugin<ItemRef>) -> ItemKey {
        ItemKey::new(&i.plugin, &i.item.media_type, &i.item.item_id)
    }

    /// Its folder under `kept`: each part a folder of its own
    /// ([`folder_name`]), safe on every system and never another's.
    fn folder(&self, kept: &Path) -> Result<PathBuf, String> {
        let mut at = kept.to_path_buf();
        for part in [&self.plugin, &self.media_type, &self.item_id] {
            at.push(folder_name(part).ok_or_else(|| format!("{part:?} can't name a folder"))?);
        }
        Ok(at)
    }

    /// Where its user got to in it, on a server.
    pub(crate) fn place(&self) -> String {
        format!("/api/v1/progress/{}/{}/{}", enc(&self.plugin), enc(&self.media_type), enc(&self.item_id))
    }

    /// `/api/v1/kept/{plugin}/{media_type}/{item_id}`, and `rest` after it.
    fn url(&self, rest: &str) -> String {
        format!("/api/v1/kept/{}/{}/{}{rest}", enc(&self.plugin), enc(&self.media_type), enc(&self.item_id))
    }
}

/// The server's merged library as last seen: its media types, fields and
/// items; its calendar's entries around then; what the user may do there,
/// and what they asked for.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Listing {
    media_types: Vec<MediaTypeView>,
    fields: Vec<Field>,
    items: Vec<FromPlugin<Item>>,
    #[serde(default)]
    calendar: Vec<FromPlugin<CalendarEntry>>,
    #[serde(default)]
    permissions: Vec<String>,
    /// What the user asked for there, whoever took it.
    #[serde(default)]
    asked: Vec<ItemKey>,
    /// Every plugin there answered for the items and what was asked for:
    /// what's missing isn't there, or isn't asked for any more.
    #[serde(default)]
    whole: bool,
    taken_at: Option<DateTime<Utc>>,
}

/// Who the user is there: what they may do, by name.
#[derive(Deserialize)]
struct Me {
    permissions: Vec<String>,
}

/// What was kept of an item ([`RECORD`]): the item as it was then, its
/// files and its art, each by its name in the item's folder.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Record {
    item: FromPlugin<Item>,
    files: Vec<KeptFile>,
    /// By what it was: `image`, or an artwork role.
    art: BTreeMap<String, KeptArt>,
    kept_at: DateTime<Utc>,
    /// The folder in the item's own that this copy is in.
    dir: String,
    /// The rule that keeps it; none, it was kept by hand.
    rule: Option<KeptBy>,
    /// Whether the server's copy is this one, when last asked.
    server_copy: ServerCopy,
    /// When a viewer last opened it.
    opened_at: Option<DateTime<Utc>>,
    /// Where its user had got to in it then, as the server said.
    place: Option<KeptPlace>,
    /// What opens it here.
    openers: Openers,
}

/// Where `user`, by their id on the server, got to in a kept item.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptPlace {
    user: String,
    item: ProgressItem,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptFile {
    asset: MediaAsset,
    file: String,
    size: u64,
    /// One kept converted: the file it was converted from, as it was listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<MediaAsset>,
    /// And its parts, in the order they're in the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<KeptPart>,
}

impl KeptFile {
    /// What's asked for of it: `part`, or with none, the whole file.
    fn part(&self, part: Option<&str>) -> Option<KeptPart> {
        match part {
            Some(name) => self.parts.iter().find(|p| p.name == name).cloned(),
            None if self.parts.is_empty() => {
                let content_type = self.asset.content_type.clone();
                Some(KeptPart { name: String::new(), at: 0, size: self.size, content_type })
            }
            None => None,
        }
    }
}

/// One part of what's kept converted: its `size` bytes, from `at` in the file.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptPart {
    name: String,
    at: u64,
    size: u64,
    content_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptArt {
    /// Under [`ART`].
    file: String,
    content_type: String,
    size: u64,
}

impl Record {
    /// Of `item`, kept now by hand: without files or art, its copy not
    /// yet anywhere.
    fn of(item: FromPlugin<Item>) -> Record {
        Record {
            item,
            files: vec![],
            art: BTreeMap::new(),
            kept_at: Utc::now(),
            dir: String::new(),
            rule: None,
            server_copy: ServerCopy::Unknown,
            opened_at: None,
            place: None,
            openers: Openers::default(),
        }
    }

    /// Its files not there, in the `folder` its copy is in, at the size they
    /// were kept at.
    fn missing(&self, folder: &Path) -> Vec<String> {
        let there = |file: &str, size: u64| std::fs::metadata(folder.join(file)).is_ok_and(|m| m.len() == size);
        self.files.iter().filter(|f| !there(&f.file, f.size)).map(|f| f.file.clone()).collect()
    }

    /// [`Self::missing`], of `key` under `kept`.
    fn missing_in(&self, key: &ItemKey, kept: &Path) -> Vec<String> {
        key.folder(kept).map(|f| self.missing(&f.join(&self.dir))).unwrap_or_default()
    }

    /// Its files' and art's size on disk (art kept once for several roles counted once).
    fn size(&self) -> u64 {
        let mut art: Vec<(&str, u64)> = self.art.values().map(|a| (a.file.as_str(), a.size)).collect();
        art.sort_unstable();
        art.dedup();
        self.files.iter().map(|f| f.size).sum::<u64>() + art.iter().map(|(_, size)| size).sum::<u64>()
    }

    /// The item as kept: available, its art its own.
    fn shown(&self, key: &ItemKey, mut item: FromPlugin<Item>) -> FromPlugin<Item> {
        item.item.available = true;
        if self.art.contains_key("image") {
            item.item.image = Some(key.url("/art/image"));
        }
        for (role, url) in &mut item.item.artwork {
            let name = role_name(*role);
            if self.art.contains_key(&name) {
                *url = key.url(&format!("/art/{name}"));
            }
        }
        item
    }
}

/// An artwork role as its name in the contract (`cover`, `backdrop`, ...).
fn role_name(role: palantarr_sdk::ArtworkRole) -> String {
    serde_json::to_value(role).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// An item being kept: its title (once read), how it goes, and the rule
/// it's for; none, by hand.
#[derive(Clone, Debug)]
struct Keeping {
    title: String,
    /// The folder in the item's own that it's fetched into.
    dir: String,
    progress: KeepProgress,
    rule: Option<KeptBy>,
}

/// What the app the device's server is in knows of its network, asked when
/// it's needed: the answer may be waited on.
pub trait Network: Send + Sync {
    /// Whether what goes over it is paid for by how much it is; none, not known.
    fn metered(&self) -> Option<bool>;
}

/// A device's copy of the server it follows: the listing and the items kept.
pub struct Offline {
    dir: PathBuf,
    listing: RwLock<Listing>,
    /// When the listing was last taken, this run.
    listed: Mutex<Option<Instant>>,
    kept: RwLock<BTreeMap<ItemKey, Record>>,
    keeping: Mutex<BTreeMap<ItemKey, Keeping>>,
    /// Those the user asked for, as last written ([`unfinished`]).
    unfinished: tokio::sync::Mutex<Vec<unfinished::Unfinished>>,
    /// Held while an item's record, or its folder, is changed.
    writing: tokio::sync::Mutex<()>,
    /// Shared while what opens an item is had, until that's in its record;
    /// alone, to let what's no longer needed go.
    gathering: tokio::sync::RwLock<()>,
    /// What opened items since removed or kept anew: let go, unless another needs it.
    unneeded: Mutex<Vec<KeptNeed>>,
    /// The user's rules, and what came of them.
    book: Mutex<Book>,
    /// Held while what's kept is looked after.
    tending: Arc<tokio::sync::Mutex<()>>,
    lately: Mutex<Lately>,
    plays: Mutex<Plays>,
    network: RwLock<Option<Arc<dyn Network>>>,
    /// Told when fetching starts and when none is left.
    fetching: Mutex<Fetching>,
    /// Thumbnails of art for titles not held.
    art: ArtCache,
    /// The art of titles held neither there nor here, by its address on
    /// this server ([`art_cache::art_key`]): what the thumbnails may be of.
    unheld_art: RwLock<HashSet<String>>,
}

impl Offline {
    /// The copy kept in `dir`: the listing as last seen, each item kept,
    /// checked (a file gone is said, and the item isn't available), and
    /// thumbnails of art for titles not held, to `art_cap` bytes.
    pub fn open(dir: &Path, art_cap: u64) -> Result<Offline, String> {
        let listing = match std::fs::read(dir.join(LISTING)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "the listing last seen can't be read: taken again when online");
                Listing::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Listing::default(),
            Err(e) => return Err(format!("read {}: {e}", dir.join(LISTING).display())),
        };
        let kept = records(&dir.join(KEPT));
        for (key, record) in &kept {
            let missing = record.missing_in(key, &dir.join(KEPT));
            if !missing.is_empty() {
                tracing::warn!(?key, ?missing, "a kept item's files are gone: not available offline until kept again");
            }
        }
        let unfinished = unfinished::read(dir);
        let copy = Offline {
            dir: dir.to_path_buf(),
            listing: RwLock::new(listing),
            listed: Mutex::new(None),
            kept: RwLock::new(kept),
            keeping: Mutex::new(unfinished::failed(&unfinished)),
            unfinished: tokio::sync::Mutex::new(unfinished),
            writing: tokio::sync::Mutex::default(),
            gathering: tokio::sync::RwLock::default(),
            unneeded: Mutex::default(),
            book: Mutex::new(Book::open(dir)),
            tending: Arc::default(),
            lately: Mutex::default(),
            plays: Mutex::default(),
            network: RwLock::default(),
            fetching: Mutex::default(),
            art: ArtCache::open(dir.join(ART_CACHE), art_cap),
            unheld_art: RwLock::default(),
        };
        copy.art_held_again();
        Ok(copy)
    }

    fn kept_dir(&self) -> PathBuf {
        self.dir.join(KEPT)
    }

    // --- The network ---

    /// Asks `network` before fetching anything nobody asked for just now.
    pub fn on_network(&self, network: Arc<dyn Network>) {
        *self.network.writing() = Some(network);
    }

    /// Tells `told` when this starts fetching what's kept, and when it's
    /// through: Android stops an app out of sight that doesn't say it's busy.
    pub fn on_fetching(&self, told: OnFetching) {
        self.fetching.locked().told = Some(told);
    }

    /// Whether the network is a metered one; none, not known.
    async fn metered(&self) -> Option<bool> {
        let network = self.network.reading().clone()?;
        tokio::task::spawn_blocking(move || network.metered()).await.ok().flatten()
    }

    /// Whether the rules let anything be fetched unasked over the network
    /// now: one not known to be metered isn't taken for one.
    async fn network_lets(&self) -> bool {
        !self.rules().unmetered_only || self.metered().await != Some(true)
    }

    // --- The rules ---

    /// The rules as they are. Not set yet, they keep nothing, and wait for
    /// a network that isn't metered where the app can tell one.
    fn rules(&self) -> KeepRules {
        let set = self.book.locked().rules.clone();
        set.unwrap_or_else(|| KeepRules { unmetered_only: self.knows_network(), ..KeepRules::default() })
    }

    /// Whether the app says what the network is.
    fn knows_network(&self) -> bool {
        self.network.reading().is_some()
    }

    /// Starts the rules as the user's frontend has them (`keep`), once: not
    /// when they've been set, by it or by the user.
    pub(crate) async fn starting_with(&self, keep: &KeepRules) {
        if self.book.locked().rules.is_some() {
            return;
        }
        let unmetered_only = keep.unmetered_only || self.knows_network();
        match self.set_rules(KeepRules { unmetered_only, ..keep.clone() }).await {
            Ok(()) => tracing::info!("what's kept offline starts as the user's frontend has it"),
            Err(e) => tracing::error!(error = %e, "what the user's frontend keeps offline couldn't be kept as rules"),
        }
    }

    /// Sets the user's rules; the listing is taken again at the next pass.
    async fn set_rules(&self, rules: KeepRules) -> Result<(), String> {
        {
            let mut book = self.book.locked();
            if !rules.any() {
                book.keep_notes(|_| false);
            }
            book.rules = Some(rules);
        }
        // How what's kept should be may have changed with them.
        self.look_again();
        self.save_book().await
    }

    async fn save_book(&self) -> Result<(), String> {
        let book = self.book.locked().clone();
        book.save(&self.dir).await
    }

    // --- The listing ---

    /// Whether the listing is to be taken: not yet this run, or not lately.
    pub(crate) fn listing_due(&self) -> bool {
        self.listed.locked().is_none_or(|at| at.elapsed() >= LISTING_EVERY)
    }

    /// Takes the server's media types, merged library (a page at a time)
    /// and calendar around today, and what the user may do there, and keeps
    /// them.
    pub(crate) async fn take_listing(&self, f: &Follow) -> Result<(), String> {
        let media_types = f.get_json("/api/v1/media-types", LISTING_PAGE_MAX).await?;
        let Me { permissions } = f.get_json("/api/v1/me", LISTING_PAGE_MAX).await?;
        let today = Utc::now().date_naive();
        let (start, end) = (today - CALENDAR_BEHIND, today + CALENDAR_AHEAD);
        // A frontend with no calendar, or no library, refuses its users each.
        let calendar: Option<MergedCalendar> =
            f.get_json_if_let(&format!("/api/v1/calendar?start={start}&end={end}"), LISTING_PAGE_MAX).await?;
        let calendar = calendar.map(|c| c.entries).unwrap_or_default();
        let RequestedItems { items: asked, failures } = f.get_json("/api/v1/requested", LISTING_PAGE_MAX).await?;
        let mut listing = Listing {
            media_types,
            calendar,
            permissions,
            asked: asked.iter().map(ItemKey::named).collect(),
            whole: failures.is_empty(),
            taken_at: Some(Utc::now()),
            ..Listing::default()
        };
        loop {
            let path = format!("/api/v1/library/page?limit={LISTING_PAGE}&offset={}", listing.items.len());
            let Some(page) = f.get_json_if_let::<LibraryPage>(&path, LISTING_PAGE_MAX).await? else { break };
            if listing.items.is_empty() {
                listing.fields = page.fields;
            }
            listing.whole &= page.failures.is_empty();
            let more = !page.rows.is_empty() && listing.items.len() + page.rows.len() < page.total;
            listing.items.extend(page.rows.into_iter().map(|r| r.item));
            if !more {
                break;
            }
        }
        let text = serde_json::to_vec(&listing).map_err(|e| e.to_string())?;
        write_whole(&self.dir.join(LISTING), &text).await?;
        tracing::info!(items = listing.items.len(), calendar = listing.calendar.len(), "the server's listing taken");
        *self.listing.writing() = listing;
        *self.listed.locked() = Some(Instant::now());
        self.art_held_again();
        Ok(())
    }

    /// Whether the user may do `permission` there, as the listing last said;
    /// with none taken, no.
    fn may_there(&self, permission: &str) -> bool {
        self.listing.reading().permissions.iter().any(|p| p == permission)
    }

    /// The listing's media types, as they were there.
    fn media_types(&self) -> Vec<MediaTypeView> {
        self.listing.reading().media_types.clone()
    }

    /// The fields of the listing's media types.
    fn fields(&self) -> Vec<Field> {
        self.listing.reading().fields.clone()
    }

    /// The listing's calendar entries, as they were there.
    fn calendar(&self) -> Vec<FromPlugin<CalendarEntry>> {
        self.listing.reading().calendar.clone()
    }

    /// The listing's items as this device has them: available when kept
    /// here with every file there, a kept one's art its own; then any kept
    /// item the listing no longer has.
    fn items(&self) -> Vec<FromPlugin<Item>> {
        let kept = self.kept.reading();
        let at = self.kept_dir();
        let here = |key: &ItemKey, r: &Record| r.missing_in(key, &at).is_empty();
        let listed = self.listing.reading();
        let mut items: Vec<FromPlugin<Item>> = listed
            .items
            .iter()
            .map(|i| {
                let key = ItemKey::of(i);
                match kept.get(&key) {
                    Some(r) if here(&key, r) => r.shown(&key, i.clone()),
                    _ => FromPlugin { plugin: i.plugin.clone(), item: Item { available: false, ..i.item.clone() } },
                }
            })
            .collect();
        for (key, r) in kept.iter() {
            if !listed.items.iter().any(|i| ItemKey::of(i) == *key) {
                let mut item = r.shown(key, r.item.clone());
                item.item.available = here(key, r);
                items.push(item);
            }
        }
        items
    }

    // --- What's kept ---

    /// Each item kept, being kept or failed to be, with sizes.
    pub fn list(&self) -> KeptItems {
        let at = self.kept_dir();
        let keeping = self.keeping.locked().clone();
        let kept = self.kept.reading();
        let mut items: Vec<KeptItem> = kept
            .iter()
            .map(|(key, r)| KeptItem {
                title: r.item.item.title.clone(),
                size_bytes: r.size(),
                files: r.files.len(),
                kept_at: Some(r.kept_at),
                missing: r.missing_in(key, &at),
                progress: keeping.get(key).map(|k| k.progress.clone()),
                server_copy: r.server_copy,
                rule: r.rule.as_ref().map(KeptBy::words),
                needs_server: r.openers.needs_server.clone(),
                ..line(key)
            })
            .collect();
        for (key, k) in keeping.iter().filter(|(key, _)| !kept.contains_key(key)) {
            items.push(KeptItem {
                title: k.title.clone(),
                size_bytes: k.progress.done_bytes,
                progress: Some(k.progress.clone()),
                rule: k.rule.as_ref().map(KeptBy::words),
                ..line(key)
            });
        }
        items.sort_by_key(|a| a.title.to_lowercase());
        drop(kept);
        let openers_bytes = self.openers_size();
        let total_bytes = items.iter().map(|i| i.size_bytes).sum::<u64>() + openers_bytes;
        let permissions = self.listing.reading().permissions.clone();
        let (passed_over, did) = self.book.locked().shown();
        KeptItems {
            keeping: true,
            items,
            total_bytes,
            openers_bytes,
            permissions,
            rules: self.rules(),
            metered: None,
            passed_over,
            did,
        }
    }

    /// The record of `key`, with the folder its copy is in, when every file is there.
    fn whole(&self, key: &ItemKey) -> Option<(Record, PathBuf)> {
        self.record(key).filter(|(record, folder)| record.missing(folder).is_empty())
    }

    /// The record of `key`, with the folder its copy is in, whatever's missing.
    fn record(&self, key: &ItemKey) -> Option<(Record, PathBuf)> {
        let record = self.kept.reading().get(key)?.clone();
        let folder = key.folder(&self.kept_dir()).ok()?.join(&record.dir);
        Some((record, folder))
    }

    /// Changes what's noted of kept item `key`; nothing, if it isn't kept.
    async fn amend(&self, key: &ItemKey, change: impl FnOnce(&mut Record)) -> Result<(), String> {
        let _one = self.writing.lock().await;
        let Some(mut record) = self.kept.reading().get(key).cloned() else { return Ok(()) };
        change(&mut record);
        write_record(&key.folder(&self.kept_dir())?, &record).await?;
        self.kept.writing().insert(key.clone(), record);
        Ok(())
    }

    /// `key` is the user's own to keep from now, whatever a rule said of
    /// it: whether that's all there is to do, a rule having kept it whole
    /// and as the server has it.
    async fn taken_over(&self, key: &ItemKey) -> Result<bool, String> {
        self.book.locked().forget(std::slice::from_ref(key));
        self.save_book().await?;
        let Some((record, _)) = self.whole(key).filter(|(r, _)| r.rule.is_some()) else { return Ok(false) };
        self.amend(key, |r| r.rule = None).await?;
        Ok(record.server_copy != ServerCopy::Changed)
    }

    /// Removes `key` by the user's hand: no rule keeps it again.
    async fn remove_by_hand(&self, key: &ItemKey) -> Result<bool, String> {
        let title = self.kept.reading().get(key).map_or_else(|| key.item_id.clone(), |r| r.item.item.title.clone());
        let had = self.remove(key).await?;
        if !had || !self.rules().any() {
            return Ok(had);
        }
        self.book.locked().pass(book::Passed {
            key: key.clone(),
            title,
            why: "you removed it".into(),
            by_hand: true,
            needs: None,
            settled: true,
        });
        self.save_book().await?;
        Ok(had)
    }

    /// Removes `key`'s files and art, and what's said of it; whether there was any.
    pub async fn remove(&self, key: &ItemKey) -> Result<bool, String> {
        let _one = self.writing.lock().await;
        let folder = key.folder(&self.kept_dir())?;
        let kept = self.kept.writing().remove(key);
        let had = kept.is_some() | self.keeping.locked().remove(key).is_some();
        self.unneeded.locked().extend(kept.into_iter().flat_map(|r| r.openers.needs));
        // told: by the removal, just below.
        let there = tokio::fs::try_exists(&folder).await.unwrap_or(true);
        // Its record first: what's left without one goes at the next start.
        removed_file(&folder.join(RECORD)).await?;
        removed(&folder).await?;
        self.note_unfinished().await;
        self.art_held_again();
        Ok(had || there)
    }
}

/// `PALANTARR_ART_CACHE_MB`: the most, in megabytes, the thumbnails of art
/// for titles not held take; [`ART_CACHE_DEFAULT`] unset.
pub fn art_cap(var: impl Fn(&str) -> Option<String>) -> Result<u64, String> {
    crate::start::megabytes(var, "PALANTARR_ART_CACHE_MB", ART_CACHE_DEFAULT)
}

/// `key`'s line, with nothing kept yet.
fn line(key: &ItemKey) -> KeptItem {
    KeptItem {
        plugin: key.plugin.clone(),
        media_type: key.media_type.clone(),
        item_id: key.item_id.clone(),
        ..KeptItem::default()
    }
}

/// What's in `dir`; nothing in one that isn't there, nor, said in the log, in
/// one that can't be read.
fn entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    let read = std::fs::read_dir(dir).inspect_err(|e| {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(at = %dir.display(), error = %e, "what's kept on this device can't be listed");
        }
    });
    read.into_iter().flatten().flatten()
}

/// Every record under `kept` (`<plugin>/<media type>/<item>/kept.json`);
/// one that can't be read is said and left out. What a keeping cut short
/// left behind goes: a folder without a record, and any copy beside the
/// one a record names.
fn records(kept: &Path) -> BTreeMap<ItemKey, Record> {
    let mut out = BTreeMap::new();
    let dirs = |at: &Path| -> Vec<PathBuf> { entries(at).map(|e| e.path()).filter(|p| p.is_dir()).collect() };
    for plugin in dirs(kept) {
        for media_type in dirs(&plugin) {
            for item in dirs(&media_type) {
                if let Some(r) = opened(&item) {
                    out.insert(ItemKey::of(&r.item), r);
                }
            }
        }
    }
    out
}

/// The record in an item's `folder`, with nothing left beside its copy.
fn opened(folder: &Path) -> Option<Record> {
    let at = folder.join(RECORD);
    let read = match std::fs::read(&at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!(at = %folder.display(), "an item half kept when the server last stopped: cleared");
            if let Err(e) = std::fs::remove_dir_all(folder) {
                tracing::warn!(at = %folder.display(), error = %e, "an item half kept couldn't be cleared");
            }
            return None;
        }
        read => read.map_err(|e| e.to_string()),
    };
    match read.and_then(|b| serde_json::from_slice::<Record>(&b).map_err(|e| e.to_string())) {
        Ok(r) => {
            if let Err(e) = swept(folder, &r.dir) {
                tracing::warn!(at = %folder.display(), error = %e, "what's left beside a kept copy couldn't be cleared");
            }
            Some(r)
        }
        Err(e) => {
            tracing::warn!(at = %at.display(), error = %e, "a kept item's record can't be read: left out");
            None
        }
    }
}

/// Everything in an item's `folder` gone but its record and its copy, in `dir`.
fn swept(folder: &Path, dir: &str) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name() == RECORD || entry.file_name() == dir {
            continue;
        }
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        } else {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Writes `record` in its item's `folder`: whole, or as it was.
async fn write_record(folder: &Path, record: &Record) -> Result<(), String> {
    let text = serde_json::to_vec(record).map_err(|e| e.to_string())?;
    write_whole(&folder.join(RECORD), &text).await
}

/// The file at `path` gone, if it was there.
async fn removed_file(path: &Path) -> Result<(), String> {
    match tokio::fs::remove_file(path).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("remove {}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// `dir` and all in it gone, if it was there.
async fn removed(dir: &Path) -> Result<(), String> {
    match tokio::fs::remove_dir_all(dir).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("remove {}: {e}", dir.display())),
    }
}

/// Writes `bytes` to `path` whole or not at all.
async fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let partial = path.with_extension("partial");
    let failed = |e: std::io::Error| format!("write {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await.map_err(failed)?;
    }
    let mut out = tokio::fs::File::create(&partial).await.map_err(failed)?;
    out.write_all(bytes).await.map_err(failed)?;
    out.sync_all().await.map_err(failed)?;
    drop(out);
    tokio::fs::rename(&partial, path).await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_art_caches_cap_is_set_in_megabytes() {
        use palantarr_sdk::testing::env;
        assert_eq!(art_cap(env(&[])), Ok(ART_CACHE_DEFAULT));
        assert_eq!(art_cap(env(&[("PALANTARR_ART_CACHE_MB", " 50 ".into())])), Ok(50 << 20));
        assert_eq!(art_cap(env(&[("PALANTARR_ART_CACHE_MB", "0".into())])), Ok(0), "none kept");
        for bad in ["-1", "1.5", "lots", "99999999999999999"] {
            assert!(art_cap(env(&[("PALANTARR_ART_CACHE_MB", bad.into())])).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_items_folder_is_its_parts_encoded_and_never_a_step_up() {
        let kept = Path::new("kept");
        let key = ItemKey::new("vault", "film", "a/b:c");
        assert_eq!(key.folder(kept).unwrap(), kept.join("vault").join("film").join("a%2fb%3ac"));
        assert_eq!(folder_of("."), "%2e");
        assert_eq!(folder_of(".."), ".%2e");
        assert!(ItemKey::new("vault", "film", "").folder(kept).is_err());
        assert_eq!(key.url("/art/image"), "/api/v1/kept/vault/film/a%2Fb%3Ac/art/image");
    }

    /// The folder `id` names, as an item's.
    fn folder_of(id: &str) -> String {
        let at = ItemKey::new("vault", "film", id).folder(Path::new("")).unwrap();
        at.file_name().unwrap().to_str().unwrap().to_owned()
    }

    #[test]
    fn an_id_never_names_a_folder_a_system_reserves() {
        for id in ["CON", "con", "nul", "Nul.txt", "COM1", "com9.part1.zip", "LPT9", "lpt1.mkv", "aux", "PRN.x"] {
            let folder = folder_of(id);
            assert!(!palantarr_sdk::file_names::windows_reserved(&folder), "{id:?} named {folder:?}");
        }
        for id in ["trailing.", "trailing ", "a..", "...", " "] {
            let folder = folder_of(id);
            assert!(!folder.ends_with(['.', ' ']), "{id:?} named {folder:?}");
        }
    }

    #[test]
    fn a_new_copy_cut_short_leaves_the_one_before() {
        let tmp = palantarr_sdk::testing::TempDir::new("offline-cut-short");
        let kept = tmp.path().join(KEPT);
        let item = Item { id: "1".into(), media_type: "film".into(), ..Item::default() };
        let record = Record { dir: "old".into(), ..Record::of(FromPlugin { plugin: "vault".into(), item }) };
        let key = ItemKey::of(&record.item);
        let folder = key.folder(&kept).unwrap();
        let first_ever = ItemKey::new("vault", "film", "2").folder(&kept).unwrap();
        for half in [folder.join("old"), folder.join("new"), first_ever.join("new")] {
            std::fs::create_dir_all(&half).unwrap();
            std::fs::write(half.join("A Film.mkv"), "bytes").unwrap();
        }
        std::fs::write(folder.join(RECORD), serde_json::to_vec(&record).unwrap()).unwrap();
        std::fs::write(folder.join("kept.partial"), "{").unwrap();

        // Stopped before the record named the new copy: the old one is it.
        let read = records(&kept);
        assert_eq!(read[&key].dir, "old");
        assert!(folder.join("old").join("A Film.mkv").is_file());
        assert!(!folder.join("new").exists() && !folder.join("kept.partial").exists());
        assert!(!first_ever.exists(), "and one never kept whole goes");
    }

    #[test]
    fn a_folder_of_whats_kept_that_cant_be_listed_is_said_and_one_not_there_isnt() {
        let logs = palantarr_sdk::testing::Logs::capture();
        let tmp = palantarr_sdk::testing::TempDir::new("offline-unlisted");
        assert!(records(&tmp.path().join(KEPT)).is_empty());
        assert_eq!(logs.text(), "");
        std::fs::write(tmp.path().join(KEPT), "not a folder").unwrap();
        assert!(records(&tmp.path().join(KEPT)).is_empty());
        assert!(logs.text().contains("can't be listed"), "{}", logs.text());
    }

    #[test]
    fn a_long_ids_item_is_read_back_by_its_id_not_its_folder() {
        let tmp = palantarr_sdk::testing::TempDir::new("offline-long-id");
        let kept = tmp.path().join(KEPT);
        let id = format!("{}/{}", "Long".repeat(80), "é".repeat(40));
        let key = ItemKey::new("vault", "film", &id);
        let folder = key.folder(&kept).unwrap();
        assert!(folder.file_name().unwrap().len() <= palantarr_sdk::file_names::NAME_MAX);
        let item = Item { id, media_type: "film".into(), title: "Long".into(), ..Item::default() };
        let record = Record { dir: "1".into(), ..Record::of(FromPlugin { plugin: "vault".into(), item }) };
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(RECORD), serde_json::to_vec(&record).unwrap()).unwrap();
        assert_eq!(records(&kept).into_keys().collect::<Vec<_>>(), [key]);
    }

    #[test]
    fn two_ids_never_share_a_folder_even_where_case_is_ignored() {
        let ids =
            ["film", "Film", "FILM", "con", "CON", "a.", "a", "a%2e", "a%2E", "%63on", "é", "É", ".", "..", "x y"];
        let folders: Vec<String> = ids.iter().map(|id| folder_of(id).to_lowercase()).collect();
        let mut unique = folders.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "{folders:?}");
        // And each is its id again, decoded.
        for (id, folder) in ids.iter().zip(&folders) {
            assert_eq!(palantarr_sdk::http::decode_component(folder), *id, "{folder}");
        }
    }
}
