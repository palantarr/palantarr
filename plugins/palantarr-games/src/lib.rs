//! palantarr-plugin-palantarr-games: native game library manager.
//!
//! Manages a local game collection without shipping any ROMs or ROM sources:
//! - Configurable platforms (`SettingKind::List`) with `FieldOption` icons
//! - Folder scanning + IEEE CRC-32 & SHA-1 hashing (`palantarr_manager::hash`)
//! - Pure-Rust Logiqx / No-Intro / Redump XML `.dat` verification
//! - Identifies game files from their hashes, contents and names ([`identify`])
//! - Wanted & monitored tracking with brokered `catalogue.*`, `indexer.search`,
//!   and `download.submit`
//! - Crash-safe import & recycle via `palantarr-file-ops`
//! - RSS sync, a profile's cutoff, and idempotent import of another manager's games (`library.import`)
//! - Dual-target: native HTTP (`plugin`) + `wasm32-wasip2` (`wasm`).

pub mod gamelist;
pub mod identify;
pub mod sets;

mod brought;
mod config;
mod copies;
mod dat;
mod downloads;
mod grab;
mod import;
mod manifest;
mod names;
mod platforms;
mod record;
mod request;
mod routes;
mod scan;
mod tagged;
mod together;

use std::collections::{BTreeMap, BTreeSet};

use palantarr_sdk::{Tone, runtime::PluginError};
use palantarr_titles::media_type;
use serde_json::Value;

pub use crate::config::{GameSettings, GamesConfig, PlatformConfig};
pub use crate::dat::{DatBy, DatHit, DatIndex, DatRomEntry, Held, dat_index, held, held_as, parse_dat_xml};
pub use crate::platforms::default_platforms;
pub use crate::record::{GameFile, GameRecord, file_kind, game_id};
pub use palantarr_manager::ScanSummary;
pub use palantarr_sdk::HistoryEntry;

pub const ID: &str = "palantarr-games";
pub const MEDIA_TYPE: &str = media_type::GAME;
/// The platform a game that names none is filed on.
pub(crate) const PC: &str = "pc";

/// Native game library manager plugin.
#[derive(Clone, Default)]
pub struct Games {
    pub(crate) history: palantarr_manager::History,
    /// Its games.
    pub games: palantarr_manager::Collection<GameRecord>,
}

impl palantarr_manager::Keeper for Games {
    type Title = GameRecord;
    const ID: &'static str = ID;
    const LISTS_COPIES: bool = true;

    fn titles(&self) -> &palantarr_manager::Collection<GameRecord> {
        &self.games
    }

    fn history(&self) -> &palantarr_manager::History {
        &self.history
    }

    /// Its part its platform: two of one name may be on two.
    fn candidate(g: &GameRecord) -> palantarr_sdk::Candidate {
        palantarr_sdk::Candidate {
            parts: Some(g.platform.clone()).filter(|p| !p.is_empty()).into_iter().collect(),
            ..g.about.candidate(MEDIA_TYPE)
        }
    }

    /// Its platform, one of `cfg`'s.
    fn tag_fields(cfg: &GamesConfig) -> Vec<palantarr_sdk::Field> {
        vec![manifest::platform_field(cfg)]
    }

    /// A game goes to the platform a person said its file is for, at once.
    async fn retagged(&self, cfg: &GamesConfig, id: &str, path: &str) -> Result<(), PluginError> {
        self.platform_corrected(cfg, id, path).await
    }

    async fn copies(&self, cfg: &GamesConfig, id: &str) -> Result<Vec<palantarr_manager::TitleCopy>, PluginError> {
        self.copies_of(cfg, id).await
    }

    async fn choose_copy(&self, cfg: &GamesConfig, id: &str, path: &str) -> Result<(), PluginError> {
        self.open_copy(cfg, id, path).await
    }

    async fn request_title(&self, item: &palantarr_sdk::ItemRef) -> Result<palantarr_sdk::RequestOutcome, PluginError> {
        self.request_game(item).await
    }

    async fn dates(
        &self,
        query: palantarr_sdk::CalendarQuery,
    ) -> Result<Vec<palantarr_sdk::CalendarEntry>, PluginError> {
        self.games.calendar(&query, "Game release", |g| Some(g.platform.to_uppercase())).await
    }

    /// How many games it has; how many are wanted, on how many platforms.
    async fn summary(&self) -> Result<(usize, String, Tone), PluginError> {
        let games = self.games.list().await?;
        let owned = games.iter().filter(|g| g.is_owned()).count();
        let missing = games.iter().filter(|g| g.status == palantarr_manager::MISSING).count();
        let wanted = games.len() - owned - missing;
        let platforms: BTreeSet<&str> = games.iter().map(|g| g.platform.as_str()).collect();
        let said = [(wanted, "wanted"), (missing, "missing"), (platforms.len(), "platforms")];
        let said =
            said.iter().filter(|(n, what)| *n > 0 || *what == "platforms").map(|(n, what)| format!("{n} {what}"));
        let caption = said.collect::<Vec<_>>().join(" · ");
        Ok((owned, caption, Tone::Ok))
    }

    fn row(g: GameRecord) -> BTreeMap<String, Value> {
        palantarr_manager::dataset_row([
            ("id", Some(g.id.into())),
            ("title", Some(g.about.title.into())),
            ("platform", Some(g.platform.into())),
            ("status", Some(g.status.into())),
            ("year", g.about.year.map(Value::from)),
            ("size_bytes", g.size_bytes.map(Value::from)),
            ("crc32", g.crc32.map(Value::from)),
            ("sha1", g.sha1.map(Value::from)),
            ("file_path", g.file_path.map(Value::from)),
        ])
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Games, Games::default());
