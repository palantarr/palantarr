//! A manager's history.

use chrono::Utc;
use palantarr_file_ops::ImportMethod;
use palantarr_sdk::{
    DocFilter, DocQuery, Evidence, HistoryEntry, HistoryPage, HistoryRequest, StoreIndex, TitleRemoved,
    events::{MEDIA_REMOVED, MediaRemoved},
    runtime::PluginError,
};

use crate::{Collection, Keyed, Placed, slug};

/// A manager's history, and when the catalogue last said not to be asked
/// before ([`Asking::scan`](crate::Asking::scan)). Clones share it.
#[derive(Clone, Default)]
pub struct History {
    entries: Collection<HistoryEntry>,
    pub(crate) resting: crate::asking::Resting,
}

/// What a scan says again each time, until it's put right.
const REPEATED: [&str; 2] = ["failed", "held"];
/// How many of a download's files left in it are named.
const NAMED: usize = 10;

impl History {
    /// Everything, newest first; a read that fails is an error.
    pub async fn list(&self) -> Result<Vec<HistoryEntry>, PluginError> {
        let mut all = self.entries.list().await?;
        all.sort_by_key(|e| std::cmp::Reverse(e.at));
        Ok(all)
    }

    pub async fn append(&self, event_type: &str, title: &str, quality: Option<String>, details: Option<String>) {
        self.keep(entry(event_type, title, quality, details)).await;
    }

    /// Records that a file was imported for `title` (`quality`), how and
    /// where it was `placed` and where what it replaced went, and each
    /// thing it disagreed with (`disagrees`, from [`Doubt`](crate::Doubt)):
    /// in its details, and one by one. One in place already is said once.
    pub async fn imported(&self, title: &str, quality: Option<String>, placed: &Placed, disagrees: &[Evidence]) {
        let Placed { path, method, recycled, .. } = placed;
        let there = *method == ImportMethod::InPlace;
        let mut details =
            if there { format!("Already in place at {path}") } else { format!("Imported via {method:?} to {path}") };
        if let Some(to) = recycled {
            details.push_str(&format!("; the file there recycled to {to}"));
        }
        if !disagrees.is_empty() {
            let said: Vec<&str> = disagrees.iter().map(|e| e.detail.as_str()).collect();
            details.push_str(&format!("; the file disagrees: {}", said.join("; ")));
        }
        let rec = HistoryEntry { disagrees: disagrees.to_vec(), ..entry("imported", title, quality, Some(details)) };
        if there {
            self.keep_once(rec).await;
        } else {
            self.keep(rec).await;
        }
    }

    /// The `history` answer of a manager of `media_type`: the page `asked`
    /// for.
    pub async fn answer(&self, media_type: &str, asked: &HistoryRequest) -> Result<HistoryPage, PluginError> {
        if !asked.wants_media(Some(media_type)) {
            return Ok(HistoryPage::default());
        }
        let all = self.list().await?;
        Ok(asked.answer(all.into_iter().map(|e| HistoryEntry { media_type: Some(media_type.into()), ..e })))
    }

    /// Records why a search or grab for `title` failed, once
    /// ([`Self::once`]): a scheduled search repeats.
    pub async fn record_failure(&self, title: &str, details: String) {
        self.once("failed", title, details).await;
    }

    /// Records which `files` of `title`'s download weren't imported, and
    /// stay in it; nothing when there are none.
    pub async fn left(&self, title: &str, files: &[String]) {
        if files.is_empty() {
            return;
        }
        let more = files.len().saturating_sub(NAMED);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        let named = files.iter().take(NAMED).map(String::as_str).collect::<Vec<_>>().join(", ");
        self.record_failure(title, format!("Not imported, and left in its download: {named}{more}")).await;
    }

    /// Records that the file `title` was kept as, at `path`, is gone, and
    /// what's there is `whose`.
    pub async fn file_lost(&self, title: &str, path: &str, whose: &str) {
        self.record_failure(title, format!("Its file is gone: {path} is {whose} now")).await;
    }

    /// Records that the file of `title` at `path` is gone, and that it's
    /// left so.
    pub async fn file_missing(&self, title: &str, path: &str) {
        self.record_failure(title, format!("Its file is gone: {path}. It's fetched again only if it's asked for"))
            .await;
    }

    /// Records `event_type` for `title`, unless its history says that
    /// already, with nothing but failures and waits ([`REPEATED`]) since. Not when its history can't be read: what
    /// repeats would be recorded each time (logged instead).
    pub async fn once(&self, event_type: &str, title: &str, details: String) {
        self.keep_once(entry(event_type, title, None, Some(details))).await;
    }

    /// Keeps `rec` as [`Self::once`] says.
    async fn keep_once(&self, rec: HistoryEntry) {
        let mine = DocQuery::default().and(DocFilter::eq("title", rec.title.as_str()));
        let mut had = match self.entries.query(&mine).await {
            Ok(had) => had,
            Err(e) => {
                let HistoryEntry { title, event_type, details, .. } = &rec;
                tracing::warn!(title, event_type, details, error = %e, "history not read: entry not recorded");
                return;
            }
        };
        let is_rec = |h: &HistoryEntry| h.event_type == rec.event_type && h.details == rec.details;
        had.sort_by_key(|h| std::cmp::Reverse(h.at));
        let since = had.iter().position(|h| !REPEATED.contains(&h.event_type.as_str())).map_or(had.len(), |i| i + 1);
        if had[..since].iter().any(is_rec) {
            return;
        }
        self.keep(rec).await;
    }

    /// Records, under `title`, why the catalogue couldn't be asked for `id`
    /// (see [`catalogue_lookup`](crate::catalogue_lookup)).
    pub async fn lookup_failed(&self, title: &str, id: &str, why: &str) {
        self.record_failure(title, format!("Couldn't look up {id} in the catalogue: {why}")).await;
    }

    /// A manager's answer once it has removed `gone` (a title, or its
    /// `part`), its files recycled to `gone.recycled`: history records it
    /// with its `quality`, and `media.removed` is emitted, saying whether
    /// its files were asked to go.
    pub async fn removed(
        &self,
        media_type: &str,
        quality: Option<String>,
        delete_files: bool,
        gone: TitleRemoved,
    ) -> TitleRemoved {
        let details = if gone.recycled.is_empty() {
            gone.part.as_ref().map(|p| format!("Removed part {p}"))
        } else {
            Some(format!("Recycled to {}", gone.recycled.join(", ")))
        };
        self.append("deleted", &gone.title, quality, details).await;
        let event = MediaRemoved { title: gone.title.clone(), part: gone.part.clone(), delete_files, reason: None };
        palantarr_sdk::announce::emit(MEDIA_REMOVED, media_type, &gone.item_id, &event).await;
        TitleRemoved { deleted_files: !gone.recycled.is_empty(), ..gone }
    }

    async fn keep(&self, rec: HistoryEntry) {
        // A failed write loses the entry, not the work.
        let _ = self.entries.put(&rec).await; // told: by the store, which logs a failed write
    }
}

/// A new entry, now, under an id of its own.
fn entry(event_type: &str, title: &str, quality: Option<String>, details: Option<String>) -> HistoryEntry {
    // Unique within the process too: two entries can share a millisecond.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = Utc::now();
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    HistoryEntry {
        id: format!("{}-{n}-{}", now.timestamp_millis(), slug(title, 40, "entry")),
        title: title.to_owned(),
        media_type: None,
        event_type: event_type.to_owned(),
        at: now,
        quality,
        details,
        disagrees: vec![],
    }
}

impl Keyed for HistoryEntry {
    const COLLECTION: &'static str = "history";
    fn key(&self) -> &str {
        &self.id
    }
}

/// The indexes a manager's collections need, for its manifest's
/// `store_indexes`: its own, and one on each of `fields` of its titles'
/// `collection`.
pub fn store_indexes(collection: &str, fields: &[&str]) -> Vec<StoreIndex> {
    let titles = fields.iter().map(|f| StoreIndex::new(collection, &[f]));
    [StoreIndex::new(HistoryEntry::COLLECTION, &["title"])].into_iter().chain(titles).collect()
}
