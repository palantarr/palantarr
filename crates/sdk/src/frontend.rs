//! Instance branding, and custom frontends (portals).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(doc)]
use crate::Manifest;
use crate::yes;

/// Default instance name when no whitelabel name is configured.
pub const DEFAULT_APP_NAME: &str = "palantarr";

/// Optional request header naming the active custom frontend slug, used by the
/// server to enforce frontend scope on UI API calls.
pub const FRONTEND_HEADER: &str = "x-palantarr-frontend";

/// Reserved slugs that cannot be used for a custom frontend (`/f/<slug>` or `/p/<slug>`).
pub const RESERVED_FRONTEND_SLUGS: &[&str] = &[
    "api", "assets", "vendor", "docs", "healthz", "oauth2", "f", "p", "public", "home", "plugins", "users", "doctor",
    "view", "settings", "premade", "locks",
];

/// Reference to one plugin view included in a custom frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FrontendViewRef {
    pub plugin: String,
    pub view: String,
}

/// Reference to one widget placed on a custom frontend's grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FrontendWidgetRef {
    pub plugin: String,
    pub widget: String,
    #[serde(default)]
    pub x: u8,
    #[serde(default)]
    pub y: u8,
    pub w: u8,
    pub h: u8,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

/// A premade custom frontend (portal) template declared in [`Manifest::frontends`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PremadeFrontend {
    /// Unique within the plugin: lower-case letters, digits and hyphens.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Suggested URL slug (`/f/<default_slug>`).
    pub default_slug: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<FrontendViewRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widgets: Vec<FrontendWidgetRef>,
    #[serde(default)]
    pub allow_search: bool,
    #[serde(default = "yes")]
    pub hide_sidebar: bool,
    /// Large type and controls that never wait for a hover: for a screen
    /// across the room, driven by a remote or a pad.
    #[serde(default)]
    pub large: bool,
    /// The media types it shows: everything the server answers in it is of
    /// these alone. None: all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_types: Vec<String>,
    /// What a device that keeps a copy starts by keeping offline for its
    /// user, until they choose otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<KeepRules>,
}

/// The most the rules keep, by default: 20 GiB.
const KEEP_LIMIT_DEFAULT: u64 = 20 << 30;

/// What a device keeps offline without being asked (`PUT
/// /api/v1/kept/rules`), each off until the user turns it on. What a rule
/// kept, a rule may remove; what's kept by hand, none does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct KeepRules {
    /// What the user asked for, as it arrives.
    pub requested: bool,
    /// What has one of these tags, in any case.
    pub tags: Vec<String>,
    /// The most everything kept may take for a rule to keep more; past it,
    /// what a rule kept goes, the least lately opened first.
    pub limit_bytes: u64,
    /// Nothing is fetched by itself over a network known to be metered.
    pub unmetered_only: bool,
    /// What the server can convert as it plays is kept converted, in place
    /// of the file, however it came to be kept: for a device that can't
    /// play every file.
    pub converted: bool,
    /// The kinds of a title's files (`MediaAsset::kind`,
    /// in any case) that aren't kept, however it came to be kept: by
    /// default, its other copies. A title of nothing else is kept whole.
    pub leave_out: Vec<String>,
}

impl KeepRules {
    /// Whether any rule is on.
    pub fn any(&self) -> bool {
        self.requested || !self.tags.is_empty()
    }
}

impl Default for KeepRules {
    fn default() -> Self {
        KeepRules {
            requested: false,
            tags: vec![],
            limit_bytes: KEEP_LIMIT_DEFAULT,
            unmetered_only: false,
            converted: false,
            leave_out: vec![crate::file_kind::COPY.into()],
        }
    }
}

/// Validates a custom frontend slug (`[a-z0-9][a-z0-9-]{0,47}`, non-reserved).
pub fn is_valid_frontend_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 48
        && slug.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !RESERVED_FRONTEND_SLUGS.contains(&slug)
}

#[cfg(test)]
mod tests {
    use crate::Manifest;

    use super::*;

    #[test]
    fn a_premade_frontend_names_what_it_shows_and_where() {
        let view = |plugin: &str, view: &str| FrontendViewRef { plugin: plugin.into(), view: view.into() };
        let widget = |plugin: &str, widget: &str, w: u8, h: u8| FrontendWidgetRef {
            plugin: plugin.into(),
            widget: widget.into(),
            x: 0,
            y: 0,
            w,
            h,
            params: BTreeMap::new(),
        };
        let frontend = |id: &str, name: &str, slug: &str| PremadeFrontend {
            id: id.into(),
            name: name.into(),
            default_slug: slug.into(),
            ..Default::default()
        };
        let good = PremadeFrontend {
            views: vec![view("calendar", "calendar")],
            widgets: vec![widget("calendar", "this-week", 12, 1), widget("calendar", "today", 1, 4)],
            ..frontend("kiosk", "Kiosk", "kiosk-2")
        };
        let ok = Manifest { id: "portal".into(), frontends: vec![good.clone()], ..Default::default() };
        assert_eq!(ok.problems(), Vec::<String>::new());

        let bad = Manifest {
            id: "portal".into(),
            frontends: vec![
                good,
                frontend("kiosk", " ", "api"),
                frontend("Bad", "Bad", "-lead"),
                frontend("upper", "Upper", "Upper"),
                frontend("long", "Long", &"a".repeat(49)),
                frontend("empty", "Empty", ""),
                PremadeFrontend {
                    views: vec![view("", "v"), view("p", " ")],
                    widgets: vec![
                        widget(" ", "w", 1, 1),
                        widget("p", "", 1, 1),
                        widget("p", "zero-wide", 0, 1),
                        widget("p", "too-wide", 13, 1),
                        widget("p", "flat", 4, 0),
                    ],
                    ..frontend("refs", "Refs", "refs")
                },
            ],
            ..Default::default()
        };
        let p = bad.problems();
        let slug = |id: &str, slug: &str| {
            format!(
                "frontend {id:?}: default_slug {slug:?} must be 1-48 lower-case letters, digits or hyphens and not reserved"
            )
        };
        for expected in [
            "frontend \"kiosk\" is declared twice".to_owned(),
            "frontend \"kiosk\": name must not be empty".to_owned(),
            slug("kiosk", "api"),
            "frontend \"Bad\": id must be lower-case letters, digits and hyphens".to_owned(),
            slug("Bad", "-lead"),
            slug("upper", "Upper"),
            slug("long", &"a".repeat(49)),
            slug("empty", ""),
            "frontend \"refs\": widget \"zero-wide\" has invalid size 0x1".to_owned(),
            "frontend \"refs\": widget \"too-wide\" has invalid size 13x1".to_owned(),
            "frontend \"refs\": widget \"flat\" has invalid size 4x0".to_owned(),
        ] {
            assert!(p.contains(&expected), "missing {expected:?} in:\n{}", p.join("\n"));
        }
        let count = |s: &str| p.iter().filter(|x| x.as_str() == s).count();
        assert_eq!(count("frontend \"refs\": view reference must name both plugin and view"), 2);
        assert_eq!(count("frontend \"refs\": widget reference must name both plugin and widget"), 2);
        assert_eq!(p.len(), 15, "nothing else: {p:#?}");
    }
}
