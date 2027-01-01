//! palantarr-plugin-palantarr-comics: native comic library manager.
//!
//! - One record per comic book file (an issue, a collected volume, a
//!   one-shot): its series, volume and issue number
//! - Identifies comics from their files alone, keyless ([`identify`]):
//!   ComicInfo, the whole path, the folders inside the archive, its pages;
//!   a catalogue, the hints and the assistant weigh in where installed
//! - Wanted tracking with brokered `indexer.search` and `download.submit`,
//!   RSS sync and a profile's cutoff
//! - Download import and recycle via `palantarr-file-ops`, and idempotent
//!   import of another manager's comics (`library.import`)
//! - Dual-target: native HTTP (`plugin`) + `wasm32-wasip2` (`wasm`).

pub mod identify;

mod art;
mod config;
mod downloads;
mod grab;
mod import;
mod manifest;
mod record;
mod request;
mod routes;
mod scan;

use std::collections::{BTreeMap, BTreeSet};

use palantarr_sdk::{CalendarEntry, CalendarQuery, ItemRef, RequestOutcome, Tone, runtime::PluginError};
use palantarr_titles::media_type;
use serde_json::Value;

pub use crate::config::ComicsConfig;
pub use crate::record::{ComicRecord, comic_id, title_of};
pub use crate::scan::Issue;
pub use palantarr_manager::ScanSummary;
pub use palantarr_sdk::HistoryEntry;

pub const ID: &str = "palantarr-comics";
pub const MEDIA_TYPE: &str = media_type::COMIC;

/// Native comics manager plugin.
#[derive(Clone, Default)]
pub struct Comics {
    pub(crate) history: palantarr_manager::History,
    /// Its comics.
    pub comics: palantarr_manager::Collection<ComicRecord>,
}

impl palantarr_manager::Keeper for Comics {
    type Title = ComicRecord;
    const ID: &'static str = ID;

    fn titles(&self) -> &palantarr_manager::Collection<ComicRecord> {
        &self.comics
    }

    fn history(&self) -> &palantarr_manager::History {
        &self.history
    }

    /// Its title its series', its issue its part.
    fn candidate(c: &ComicRecord) -> palantarr_sdk::Candidate {
        palantarr_sdk::Candidate {
            title: c.series.clone(),
            parts: identify::part(c.volume, c.number.as_deref()).into_iter().collect(),
            ..c.about.candidate(MEDIA_TYPE)
        }
    }

    async fn request_title(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_comic(item).await
    }

    async fn dates(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.comics.calendar(&query, "Comic release", |c| c.publisher.clone()).await
    }

    /// How many comics it has; how many are wanted, of how many series.
    async fn summary(&self) -> Result<(usize, String, Tone), PluginError> {
        let comics = self.comics.list().await?;
        let owned = comics.iter().filter(|c| c.is_owned()).count();
        let missing = comics.iter().filter(|c| c.status == palantarr_manager::MISSING).count();
        let wanted = comics.len() - owned - missing;
        let series: BTreeSet<String> = comics.iter().map(|c| palantarr_titles::key(&c.series)).collect();
        let said = [(wanted, "wanted"), (missing, "missing"), (series.len(), "series")];
        let said = said.iter().filter(|(n, what)| *n > 0 || *what == "series").map(|(n, what)| format!("{n} {what}"));
        let caption = said.collect::<Vec<_>>().join(" · ");
        Ok((owned, caption, Tone::Ok))
    }

    fn row(c: ComicRecord) -> BTreeMap<String, Value> {
        palantarr_manager::dataset_row([
            ("id", Some(c.id.into())),
            ("title", Some(c.about.title.into())),
            ("series", Some(c.series.into())),
            ("status", Some(c.status.into())),
            ("number", c.number.map(Value::from)),
            ("publisher", c.publisher.map(Value::from)),
            ("year", c.about.year.map(Value::from)),
            ("pages", c.pages.map(Value::from)),
            ("size_bytes", c.size_bytes.map(Value::from)),
        ])
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Comics, Comics::default());
