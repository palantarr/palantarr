//! Games' settings: every manager's, as Games names them, and its
//! platforms.

use std::path::Path;

use palantarr_manager::{Own, Reading};
use palantarr_sdk::{Resolved, Setting, SettingKind};
use palantarr_titles::platform::{FOLDER_ONLY, key, same};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Games;
use crate::names::normalize_platform_id;
use crate::platforms::default_platforms;

/// One configured gaming platform entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformConfig {
    pub id: String,
    pub name: String,
    pub folder: String,
    /// Comma-separated file extensions (e.g. `".sfc,.smc,.zip"`).
    pub extensions: String,
    /// Optional `data:image/...` icon shown in library filters and pinned sidebar entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl PlatformConfig {
    pub fn extension_list(&self) -> Vec<String> {
        self.extensions
            .split([',', ';', ' '])
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Whether extension `ext` (lower case, no dot) is among its own.
    pub(crate) fn keeps(&self, ext: &str) -> bool {
        self.extension_list().iter().any(|e| e == ext)
    }

    pub fn valid_icon(&self) -> Option<String> {
        self.icon.as_deref().map(str::trim).filter(|s| s.starts_with("data:image/")).map(str::to_owned)
    }
}

/// Resolved runtime configuration for `plugins/palantarr-games`.
pub type GamesConfig = palantarr_manager::Config<Games>;

impl palantarr_manager::Configured for Games {
    const FOLDER: &'static str = "games";
    const FILE: &'static str = "game";
    const RENAME_TEMPLATE: &'static str = "{platform}/{title} ({year})/{title}.{ext}";
    const PLACEHOLDERS: &'static [&'static str] = &["platform", "title", "year", "quality", "ext"];
    type Own = GameSettings;
}

/// The settings only Games has: its platforms, where its DAT files are, and
/// how much of a file a scan reads.
#[derive(Clone, Debug)]
pub struct GameSettings {
    pub platforms: Vec<PlatformConfig>,
    pub dat_dir: Option<String>,
    pub reading: Reading,
}

impl Default for GameSettings {
    /// The starter platforms, and no DAT files.
    fn default() -> Self {
        Self { platforms: default_platforms(), dat_dir: None, reading: Reading::default() }
    }
}

impl Own for GameSettings {
    fn read(s: &Resolved) -> Self {
        let platforms = parse_platforms_setting(s.values.get("platforms")).unwrap_or_else(default_platforms);
        let dat_dir = s.text("datDir").map(|d| palantarr_sdk::local_path(d).to_string_lossy().into_owned());
        Self { platforms, dat_dir, reading: Reading::read(s) }
    }

    /// Its platforms first; its DAT files' folder and how files are
    /// read before the rename template.
    fn settings(every: Vec<Setting>, template: Setting) -> Vec<Setting> {
        let platform_subfields = vec![
            Setting::new("id", "Platform ID", SettingKind::Text).required().describe("Short platform slug, e.g. snes."),
            Setting::new("name", "Display name", SettingKind::Text)
                .required()
                .describe("Human-readable label, e.g. SNES."),
            Setting::new("folder", "Library subfolder", SettingKind::Text)
                .required()
                .describe("Its folder in the library root, e.g. snes."),
            Setting::new("extensions", "File extensions", SettingKind::Text)
                .describe("Comma-separated extensions, e.g. .sfc,.smc,.zip."),
            Setting::new("icon", "Icon (data:image/ URL)", SettingKind::Text)
                .describe("Optional data:image/ SVG or PNG icon shown in filters and sidebar."),
        ];
        let platforms = Setting::new("platforms", "Platforms", SettingKind::List)
            .fields(platform_subfields)
            .describe("Configured gaming platforms, folder names, extensions, and optional data:image/ icons.");
        let dats = Setting::new("datDir", "DAT directory", SettingKind::Directory)
            .example("/media/dats")
            .describe("Optional directory containing Logiqx / No-Intro / Redump XML .dat files for hash verification.");
        [vec![platforms], every, vec![dats, Reading::setting(), template]].concat()
    }
}

impl GameSettings {
    pub fn platform_by_id(&self, id: &str) -> Option<&PlatformConfig> {
        self.platforms.iter().find(|p| p.id.eq_ignore_ascii_case(id))
    }

    /// The id of the platform `named` names, as a folder's name does
    /// ([`Self::platform_for_folder`]); else `named` as an id
    /// ([`normalize_platform_id`]).
    pub fn platform_named(&self, named: &str) -> String {
        self.platform_for_folder(named).map_or_else(|| normalize_platform_id(named), |p| p.id.clone())
    }

    /// The platform folder `folder` is: the one whose folder or id it is,
    /// else whose name (`Game Boy Color`, `game-boy-color`), else the one
    /// usually called that (`psx`: `ps1`).
    pub fn platform_for_folder(&self, folder: &str) -> Option<&PlatformConfig> {
        let first = |is: &dyn Fn(&PlatformConfig) -> bool| self.platforms.iter().find(|p| is(p));
        let named = key(folder);
        first(&|p| p.folder.eq_ignore_ascii_case(folder) || p.id.eq_ignore_ascii_case(folder)).or_else(|| {
            if named.is_empty() {
                return None;
            }
            first(&|p| key(&p.folder) == named || key(&p.id) == named)
                .or_else(|| first(&|p| key(&p.name) == named))
                .or_else(|| first(&|p| same(&key(&p.id), &named)))
        })
    }

    /// The folder of `library` that the platform `id` names has its files
    /// in: its own, or while that isn't there, one there by another of its
    /// names. None for a platform not known.
    pub fn folder_in(&self, library: &Path, id: &str) -> Option<String> {
        let platform = self.platform_by_id(id)?;
        let own = platform.folder.clone();
        if library.join(&own).is_dir() {
            return Some(own);
        }
        let dirs = std::fs::read_dir(library).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
        let theirs = |name: &String| self.platform_for_folder(name).is_some_and(|p| p.id == platform.id);
        Some(dirs.filter_map(|e| e.file_name().into_string().ok()).filter(theirs).min().unwrap_or(own))
    }

    /// The platforms whose files have extension `ext` (lower case, no dot);
    /// none for one that says so only in its platform's folder
    /// ([`FOLDER_ONLY`]).
    pub fn platforms_keeping(&self, ext: &str) -> Vec<&PlatformConfig> {
        self.platforms.iter().filter(|p| !FOLDER_ONLY.contains(&ext) && p.keeps(ext)).collect()
    }

    /// Every extension that says a file is a platform's, once each.
    pub fn extensions(&self) -> Vec<String> {
        let mut all: Vec<String> = self.platforms.iter().flat_map(PlatformConfig::extension_list).collect();
        all.retain(|e| !FOLDER_ONLY.contains(&e.as_str()));
        all.sort();
        all.dedup();
        all
    }
}

fn parse_platforms_setting(val: Option<&Value>) -> Option<Vec<PlatformConfig>> {
    let arr = val?.as_array()?;
    let mut out = Vec::new();
    for entry in arr {
        let id = entry.get("id").and_then(Value::as_str).map(str::trim).unwrap_or("");
        let name = entry.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let folder = entry.get("folder").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(id);
        let extensions = entry.get("extensions").and_then(Value::as_str).map(str::trim).unwrap_or("");
        let icon = entry
            .get("icon")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.starts_with("data:image/"))
            .map(str::to_owned);
        out.push(PlatformConfig {
            id: id.to_ascii_lowercase(),
            name: name.to_owned(),
            folder: folder.to_owned(),
            extensions: extensions.to_owned(),
            icon,
        });
    }
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_platforms_setting_keeps_each_named_platform_and_none_is_the_defaults() {
        let icon = "data:image/svg+xml;base64,AA==";
        let set = json!([
            { "id": " SNES ", "name": " Super Nintendo ", "folder": " ", "extensions": " .sfc,.smc ", "icon": icon },
            { "id": "gba", "name": "Game Boy Advance", "folder": "Game Boy Advance", "icon": "https://example.com/i.png" },
            { "id": "", "name": "No id" },
            { "id": "no-name", "name": "  " },
            { "name": "No id at all" }
        ]);
        let got = parse_platforms_setting(Some(&set)).unwrap();
        assert_eq!(
            got,
            [
                PlatformConfig {
                    id: "snes".into(),
                    name: "Super Nintendo".into(),
                    // No folder of its own: its id, as written.
                    folder: "SNES".into(),
                    extensions: ".sfc,.smc".into(),
                    icon: Some(icon.into()),
                },
                PlatformConfig {
                    id: "gba".into(),
                    name: "Game Boy Advance".into(),
                    folder: "Game Boy Advance".into(),
                    extensions: String::new(),
                    // Only a data: image is an icon.
                    icon: None,
                },
            ]
        );
        for unset in [None, Some(json!("snes")), Some(json!([])), Some(json!([{ "id": "x" }]))] {
            assert_eq!(parse_platforms_setting(unset.as_ref()), None, "{unset:?}");
        }
    }
}
