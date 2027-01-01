//! `dashboard.tiles`: the tiles a plugin adds to the dashboard.

use serde::{Deserialize, Serialize};

/// `dashboard.tiles`: the services a provider knows, as dashboard tiles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DashboardTilesRequest {
    /// The viewer's groups; the dashboard filters by `allowed_groups`
    /// itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

/// The answer to `dashboard.tiles`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DashboardTiles {
    #[serde(default)]
    pub tiles: Vec<DashboardTile>,
}

/// A service on the dashboard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DashboardTile {
    pub id: String,
    pub group: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `up`, `degraded`, `down` or `unknown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<TileStat>,
    /// Only these groups see it; everyone if none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_groups: Vec<String>,
    /// Where it came from; the providing plugin if blank.
    #[serde(default)]
    pub source: String,
    /// Its place in its group (lower first).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}

/// A tile's (or its group's) id made from `raw`: lower-case ASCII letters
/// and digits, single dashes between; `fallback` when nothing's left.
pub fn tile_id(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() { fallback.into() } else { trimmed.to_owned() }
}

/// A figure on a tile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TileStat {
    pub label: String,
    pub value: String,
}

impl TileStat {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        TileStat { label: label.into(), value: value.into() }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_tile_id_keeps_letters_and_digits_with_single_dashes() {
        assert_eq!(tile_id("Manual -- Media/Shelfserver!", "tile"), "manual-media-shelfserver");
        assert_eq!(tile_id("  --Ünïcode-- ", "tile"), "n-code");
        assert_eq!(tile_id("***", "item"), "item");
    }

    #[test]
    fn a_tile_reads_with_only_its_name_and_says_nothing_it_lacks() {
        let tiles: DashboardTiles =
            serde_json::from_value(json!({ "tiles": [{ "id": "a", "group": "g", "name": "A" }] })).unwrap();
        let tile = &tiles.tiles[0];
        assert_eq!((tile.source.as_str(), tile.stats.len(), tile.order), ("", 0, None));
        let mut tile = tile.clone();
        tile.stats.push(TileStat::new("Pods", "1/1"));
        assert_eq!(
            serde_json::to_value(&tile).unwrap(),
            json!({ "id": "a", "group": "g", "name": "A", "source": "", "stats": [{ "label": "Pods", "value": "1/1" }] })
        );
    }
}
