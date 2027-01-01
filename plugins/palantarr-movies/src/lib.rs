//! palantarr-plugin-palantarr-movies: native movie library manager.
//!
//! - Declares `movie` media type with rich metadata fields (`status`, `quality`,
//!   `resolution`, `year`, `genres`, `rating`, `edition`, `monitored`, `size_bytes`)
//! - Folder scanner, with palantarr-titles' film parser
//! - Releases judged by the quality plugin (`release.score`)
//! - Event-driven & scheduled download import via `palantarr-file-ops` with
//! - Admin-triggered idempotent import of another manager's films (`import`), through `catalogue.export`
//! - Dual-target: native HTTP (`plugin`) + `wasm32-wasip2` (`wasm`).
//!
//! What every native manager does is `palantarr-manager`'s; what's here is
//! what a film is.

pub mod identify;

mod config;
mod downloads;
mod grab;
mod import;
mod manifest;
mod record;
mod request;
mod routes;
mod scan;

use std::collections::BTreeMap;

use palantarr_manager::{COMING, Collection, GradedManager, History, MISSING, OWNED};
use palantarr_sdk::{AppRequest, CalendarEntry, CalendarQuery, ItemRef, RequestOutcome, Tone, runtime::PluginError};
use palantarr_titles::media_type;
use serde_json::Value;

pub use crate::config::MoviesConfig;
pub use crate::record::{MovieRecord, film_id};
pub use palantarr_manager::ScanSummary;
pub use palantarr_sdk::HistoryEntry;

pub const ID: &str = "palantarr-movies";
pub const MEDIA_TYPE: &str = media_type::MOVIE;
/// A film's poster beside it, as media servers name it: its own
/// (`<file>-poster`), else its folder's.
const ART: palantarr_manager::art::Names =
    palantarr_manager::art::Names { own: &["poster"], folder: &["poster", "folder", "cover"] };
/// A film's fanart beside it, as media servers name it.
const FANART: palantarr_manager::art::Names =
    palantarr_manager::art::Names { own: &["fanart"], folder: &["fanart", "backdrop"] };

/// Native Movies manager plugin.
#[derive(Clone, Default)]
pub struct Movies {
    history: History,
    /// Its films.
    pub movies: Collection<MovieRecord>,
}

impl palantarr_manager::Keeper for Movies {
    type Title = MovieRecord;
    const ID: &'static str = ID;

    fn titles(&self) -> &Collection<MovieRecord> {
        &self.movies
    }

    fn history(&self) -> &History {
        &self.history
    }

    async fn request_title(&self, item: &ItemRef) -> Result<RequestOutcome, PluginError> {
        self.request_movie(item).await
    }

    async fn dates(&self, query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.movies.calendar(&query, "Movie release", |m| m.about.year.map(|y| y.to_string())).await
    }

    /// How many films it has; how many are wanted, and how many below
    /// their cutoff.
    async fn summary(&self) -> Result<(usize, String, Tone), PluginError> {
        let count = |statuses| async move { self.movies.count(&palantarr_manager::with_status(statuses)).await };
        let owned = count(OWNED).await?;
        let wanted = count(COMING).await?;
        let cutoff = count(&["cutoff_unmet"]).await?;
        let missing = count(&[MISSING]).await?;
        let said = [(wanted, "wanted"), (cutoff, "cutoff unmet"), (missing, "missing")];
        let said: Vec<String> = said.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}")).collect();
        let caption = if said.is_empty() { "All monitored cutoffs met".into() } else { said.join(" · ") };
        Ok((owned as usize, caption, if cutoff + missing > 0 { Tone::Warn } else { Tone::Ok }))
    }

    fn row(m: MovieRecord) -> BTreeMap<String, Value> {
        palantarr_manager::dataset_row([
            ("id", Some(m.id.into())),
            ("title", Some(m.about.title.into())),
            ("status", Some(m.status.into())),
            ("monitored", Some(m.monitored.into())),
            ("quality_profile", Some(m.quality_profile.into())),
            ("quality", m.quality.map(Value::from)),
            ("resolution", m.resolution.map(Value::from)),
            ("year", m.about.year.map(Value::from)),
            ("rating", m.about.rating.map(Value::from)),
            ("edition", m.edition.map(Value::from)),
            ("size_bytes", m.size_bytes.map(Value::from)),
        ])
    }

    /// `POST search-wanted`, for whoever manages plugins: the wanted films
    /// searched for (or the one its body's `id` names).
    async fn route(&self, request: &AppRequest) -> Option<Result<Value, PluginError>> {
        if !(request.method.eq_ignore_ascii_case("POST") && request.path.trim_matches('/') == "search-wanted") {
            return None;
        }
        Some(
            async {
                palantarr_sdk::runtime::require("manage_plugins")?;
                let only_id = request
                    .body
                    .as_ref()
                    .and_then(|b| b.get("id").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let summary = self.search_wanted(only_id).await?;
                serde_json::to_value(summary).map_err(|e| PluginError::Upstream(e.to_string()))
            }
            .await,
        )
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Movies, Movies::default());
