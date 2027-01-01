//! What an admin configures: the directories read, and as whom.

use palantarr_sdk::{
    Setting, SettingKind,
    outbound::http_scheme,
    runtime::{self, PluginError},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::autoindex::{normalize_path, split_url};

pub(crate) const DEFAULT_MEDIA_TYPE: &str = "file";
pub(crate) const DEFAULT_USER_AGENT: &str = "palantarr-http-directory/0.1";

/// One configured HTTP directory index source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectorySource {
    pub name: String,
    pub url: String,
    #[serde(default = "default_media_type")]
    pub media_type: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Its files are a library here; else it only answers indexer searches
    /// of its media type, for a manager of that type to fetch from.
    #[serde(default = "in_library")]
    pub library: bool,
    #[serde(default = "default_max_depth")]
    pub max_depth: usize,
    /// Only the files whose name it matches (`*` any run, `?` any one
    /// character, in any case); none, every file.
    #[serde(default)]
    pub include: Option<String>,
    /// Its files' cover: an image's address, from the directory; none, the
    /// image listed beside each ([`beside`]).
    #[serde(default)]
    pub cover: Option<String>,
}

fn default_media_type() -> String {
    DEFAULT_MEDIA_TYPE.into()
}

fn default_max_depth() -> usize {
    1
}

fn in_library() -> bool {
    true
}

impl DirectorySource {
    pub fn from_value(v: &Value) -> Result<Self, PluginError> {
        let name = v
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| PluginError::BadRequest("source name is required".into()))?
            .to_owned();
        let raw_url = v
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| PluginError::BadRequest("source url is required".into()))?;
        if http_scheme(raw_url).is_none() {
            return Err(PluginError::BadRequest("source url must start with http:// or https://".into()));
        }
        let url = if raw_url.ends_with('/') { raw_url.to_owned() } else { format!("{raw_url}/") };
        let media_type = v
            .get("media_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_MEDIA_TYPE)
            .to_ascii_lowercase();
        let label = palantarr_sdk::plugin::text(v, "label").map(str::to_owned);
        let library =
            v.get("library").and_then(|b| SettingKind::Bool.accept(b)).and_then(|b| b.as_bool()).unwrap_or(true);
        let max_depth = v
            .get("max_depth")
            .and_then(|n| n.as_u64().or_else(|| n.as_str().and_then(|s| s.trim().parse::<u64>().ok())))
            .map(|n| (n as usize).min(3))
            .unwrap_or(1);
        let given = |key| palantarr_sdk::plugin::text(v, key).map(str::to_owned);
        let (include, cover) = (given("include"), given("cover"));
        Ok(Self { name, url, media_type, label, library, max_depth, include, cover })
    }

    /// Whether a file named `name` is one of its files.
    pub(crate) fn includes(&self, name: &str) -> bool {
        self.include.as_deref().is_none_or(|pattern| palantarr_titles::wildcard_match(pattern, name))
    }

    /// The address of the cover it gives its files, if it gives one: as it
    /// is, or from the directory (a path on its server, or relative).
    pub(crate) fn cover_url(&self) -> Option<String> {
        let given = self.cover.as_deref()?;
        if http_scheme(given).is_some() {
            return Some(given.to_owned());
        }
        let (scheme, authority, dir) = split_url(&self.url)?;
        let path = if given.starts_with('/') { given.to_owned() } else { format!("{dir}{given}") };
        Some(format!("{scheme}://{authority}{}", normalize_path(&path)?))
    }

    pub fn slug(&self) -> String {
        let s: String =
            self.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let trimmed = s.trim_matches('-');
        if trimmed.is_empty() { "source".into() } else { trimmed.to_owned() }
    }
}

/// Resolved runtime configuration for `palantarr-http-directory`.
#[derive(Clone, Debug)]
pub struct Config {
    pub sources: Vec<DirectorySource>,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { sources: vec![], user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        let sources = s
            .list("sources")
            .map(|entries| entries.iter().filter_map(|e| DirectorySource::from_value(e).ok()).collect())
            .unwrap_or_default();
        let user_agent = s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned();
        Self { sources, user_agent }
    }

    /// Its sources of `media_type` (or all): each answers indexer searches.
    pub(crate) fn indexed<'a>(&'a self, media_type: Option<&'a str>) -> impl Iterator<Item = &'a DirectorySource> {
        self.sources.iter().filter(move |s| media_type.is_none_or(|want| want == s.media_type))
    }

    /// Those of them whose files are a library here.
    pub(crate) fn shelved<'a>(&'a self, media_type: Option<&'a str>) -> impl Iterator<Item = &'a DirectorySource> {
        self.indexed(media_type).filter(|s| s.library)
    }
}

pub(crate) fn settings() -> Vec<Setting> {
    vec![
        Setting::new("sources", "Directory sources", SettingKind::List)
            .describe("Open HTTP directory index URLs to browse and search (Apache, nginx, Caddy, etc.).")
            .fields(vec![
                Setting::new("name", "Name", SettingKind::Text).required(),
                Setting::new("url", "Directory URL", SettingKind::Url)
                    .required()
                    .describe("Root URL of the HTTP autoindex, e.g. https://mirrors.example.org/isos/"),
                Setting::new("media_type", "Media type", SettingKind::Text)
                    .default_value(DEFAULT_MEDIA_TYPE)
                    .describe("Media type id for items from this source (e.g. file, book, movie)"),
                Setting::new("label", "Media type label", SettingKind::Text)
                    .describe("Optional plural display label for custom media types"),
                Setting::new("library", "In the library", SettingKind::Bool).default_value(true).describe(
                    "Off: its files are no library here, only releases for indexer searches of its media type, for a manager of that type to fetch",
                ),
                Setting::new("max_depth", "Max recursion depth", SettingKind::Number)
                    .default_value(1)
                    .describe("Subdirectory depth to traverse (0 = root page only, max 3)"),
                Setting::new("include", "Include", SettingKind::Text).describe(
                    "Only files whose name matches, e.g. *.iso or rfc1.txt (* any run, ? any one character); empty, every file",
                ),
                Setting::new("cover", "Cover", SettingKind::Text).describe(
                    "Its files' cover: an image's address, from the directory, e.g. front.jpg or ../art/front.png; empty, the image listed beside each file",
                ),
            ])
            .testable(),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("HTTP User-Agent sent when reading directory listings"),
    ]
}
