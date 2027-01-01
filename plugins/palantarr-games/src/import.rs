//! Importing another manager's games: whatever plugin offers
//! `catalogue.export` for games answers with its library, and each title
//! becomes (or updates) a game here, idempotently, with a dry run to
//! preview it ([`palantarr_manager::Keeper::import_on`]). Games never calls
//! that manager itself.

use palantarr_manager::Described;
use palantarr_sdk::ExportedTitle;
use serde_json::Value;

use crate::{GameRecord, GamesConfig, PC, game_id};

/// A game's id, as another manager exports it, on the platform it's filed
/// on here ([`game_id`]).
pub(crate) fn import_id(t: &ExportedTitle, cfg: &GamesConfig) -> String {
    let about =
        Described { title: t.title.clone(), year: t.year, external_ids: t.external_ids.clone(), ..Default::default() };
    game_id(&platform(t, cfg).unwrap_or_else(|| PC.into()), &about)
}

/// The platform an exported game names (`platform`, else the first it was
/// `released_on`), as one configured here, else as its id would be
/// ([`platform_named`](crate::GameSettings::platform_named)).
fn platform(t: &ExportedTitle, cfg: &GamesConfig) -> Option<String> {
    let named = t.fields.get("platform").and_then(Value::as_str).or_else(|| {
        t.fields.get("released_on").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str)
    })?;
    Some(cfg.own.platform_named(named)).filter(|p| !p.is_empty())
}

/// A title as a game record, keeping what an existing one has that the
/// title doesn't say; its asset types only while its file is the one they
/// were read from, else as another file's name says.
pub(crate) fn record(t: &ExportedTitle, existing: Option<&GameRecord>, id: String, cfg: &GamesConfig) -> GameRecord {
    let platform = platform(t, cfg).or_else(|| existing.map(|e| e.platform.clone())).unwrap_or_else(|| PC.into());
    let quality =
        t.file.as_ref().map(|f| f.quality.clone().unwrap_or_else(|| palantarr_titles::quality::label_of(&f.path)));
    let rec = GameRecord::exported(t, existing, id, quality);
    let same_file = existing.is_some_and(|e| e.file_path == rec.file_path);
    let asset_types = match rec.file_path.as_deref() {
        Some(path) if !same_file => palantarr_manager::assets::file_types(path, None),
        _ => rec.asset_types.clone(),
    };
    GameRecord { platform, asset_types, ..rec }
}
