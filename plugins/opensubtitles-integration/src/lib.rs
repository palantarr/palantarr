//! palantarr-plugin-opensubtitles-integration: what files are by their
//! hash, from OpenSubtitles.com's REST API
//! (`https://api.opensubtitles.com/api/v1`), whose subtitles are listed by
//! the hash of the file they were made for.
//!
//! Offers `identify.hints`: for each item sent with its `size-ends-64k`
//! hash (OpenSubtitles' moviehash), the
//! feature most of the subtitles matching it name: a film's IMDb and TMDB
//! ids, an episode's series'. Items without one are never sent. It only
//! searches: it never downloads a subtitle.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_identify_hints::{Hinter, manifest};
use palantarr_sdk::integration::{Configured, Integration};
use palantarr_sdk::{
    CheckOutcome, Doc, IdentifyHint, IdentifyItem, Manifest, Setting, SettingKind, file_hash, http,
    runtime::{self, PluginError},
};
use palantarr_titles::{media_type, scheme};
use serde::Deserialize;

pub const ID: &str = "opensubtitles-integration";
const DEFAULT_API: &str = "https://api.opensubtitles.com/api/v1";
/// OpenSubtitles asks every app to name itself.
const USER_AGENT: &str = concat!("palantarr v", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Default)]
pub struct OpenSubtitles {
    http: http::Client,
}

#[derive(Clone)]
pub struct Config {
    pub api_url: String,
    pub api_key: String,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config").field("api_url", &self.api_url).finish_non_exhaustive()
    }
}

impl Config {
    pub fn now() -> Result<Self, PluginError> {
        let s = runtime::settings();
        let api_key =
            s.text("apiKey").ok_or_else(|| PluginError::Upstream(format!("{ID} apiKey isn't set")))?.to_owned();
        let api_url = s.url("apiUrl").unwrap_or(DEFAULT_API).to_owned();
        Ok(Self { api_url, api_key })
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("An OpenSubtitles.com consumer's API key (opensubtitles.com, API consumers)"),
        Setting::new("apiUrl", "OpenSubtitles API URL", SettingKind::Url)
            .default_value(DEFAULT_API)
            .describe("OpenSubtitles.com's REST API"),
    ]
}

#[derive(Debug, Default, Deserialize)]
struct Found {
    #[serde(default)]
    data: Vec<Listed>,
}

#[derive(Debug, Default, Deserialize)]
struct Listed {
    #[serde(default)]
    attributes: Attributes,
}

#[derive(Debug, Default, Deserialize)]
struct Attributes {
    #[serde(default)]
    moviehash_match: bool,
    #[serde(default)]
    feature_details: Option<Feature>,
}

/// What a subtitle is for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Feature {
    #[serde(default)]
    pub feature_id: u64,
    /// `Movie`, `Episode` or `Tvshow`.
    #[serde(default)]
    pub feature_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub imdb_id: Option<u64>,
    #[serde(default)]
    pub tmdb_id: Option<u64>,
    #[serde(default)]
    pub season_number: Option<u32>,
    #[serde(default)]
    pub episode_number: Option<u32>,
    #[serde(default)]
    pub parent_title: Option<String>,
    #[serde(default)]
    pub parent_imdb_id: Option<u64>,
    #[serde(default)]
    pub parent_tmdb_id: Option<u64>,
}

impl Feature {
    fn episode(&self) -> bool {
        self.feature_type.eq_ignore_ascii_case("episode")
    }

    /// A film's ids; an episode's series' (its own name a part, not a title).
    pub fn external_ids(&self) -> BTreeMap<String, String> {
        let (imdb, tmdb) =
            if self.episode() { (self.parent_imdb_id, self.parent_tmdb_id) } else { (self.imdb_id, self.tmdb_id) };
        let mut ids = BTreeMap::new();
        if let Some(i) = imdb.filter(|i| *i > 0) {
            ids.insert(scheme::IMDB.to_owned(), format!("tt{i:07}"));
        }
        if let Some(t) = tmdb.filter(|t| *t > 0) {
            ids.insert(scheme::TMDB.to_owned(), t.to_string());
        }
        ids
    }

    /// `Title (year)`, or `Series S01E02 Title (year)`.
    pub fn named(&self) -> String {
        let mut name = String::new();
        if self.episode() {
            if let Some(series) = self.parent_title.as_deref().filter(|t| !t.is_empty()) {
                name.push_str(series);
                name.push(' ');
            }
            if let (Some(s), Some(e)) = (self.season_number, self.episode_number) {
                name.push_str(&format!("S{s:02}E{e:02} "));
            }
        }
        name.push_str(&self.title);
        if let Some(y) = self.year.filter(|y| *y > 0) {
            name.push_str(&format!(" ({y})"));
        }
        name
    }
}

/// The feature more than half the `matched` subtitles name, with how many
/// do; none when they split evenly or no more.
pub fn most_named(matched: &[Feature]) -> Option<(&Feature, usize)> {
    let mut counts: Vec<(&Feature, usize)> = vec![];
    for f in matched {
        match counts.iter_mut().find(|(g, _)| g.feature_id == f.feature_id) {
            Some((_, n)) => *n += 1,
            None => counts.push((f, 1)),
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).filter(|(_, n)| n * 2 > matched.len())
}

/// `item`'s moviehash (its `size-ends-64k` hash), if it was sent one shaped
/// like it: 16 hex digits.
pub fn moviehash(item: &IdentifyItem) -> Option<String> {
    item.hashes
        .get(file_hash::SIZE_ENDS_64K)
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl OpenSubtitles {
    /// What the subtitles listed for `hash` were made for, those matching it only.
    async fn matched(&self, c: &Config, hash: &str) -> Result<Vec<Feature>, PluginError> {
        let found: Found = self
            .search(c, hash)
            .send()
            .await
            .map_err(PluginError::upstream)?
            .error_for_status()
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected OpenSubtitles answer: {e}")))?;
        Ok(found
            .data
            .into_iter()
            .filter(|l| l.attributes.moviehash_match)
            .filter_map(|l| l.attributes.feature_details)
            .collect())
    }

    fn search(&self, c: &Config, hash: &str) -> http::RequestBuilder {
        self.http
            .get(format!("{}/subtitles?moviehash={hash}", c.api_url))
            .header("Api-Key", &c.api_key)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/json")
    }
}

impl Configured for OpenSubtitles {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for OpenSubtitles {
    fn manifest(&self) -> Manifest {
        manifest(
            ID,
            "OpenSubtitles",
            env!("CARGO_PKG_VERSION"),
            "api.opensubtitles.com",
            &[media_type::MOVIE, media_type::SERIES],
            settings(),
            vec![
                Doc::operating("OpenSubtitles", "Files' ids by their hash, weighed when files are identified."),
                Doc::administering("OpenSubtitles", "What files are by their hash: their IMDb and TMDB ids."),
            ],
        )
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        match http::probe(self.search(c, "0000000000000000"), "OpenSubtitles", Some("API key")).await {
            Err(failed) => failed,
            Ok(_) => CheckOutcome::ok("OpenSubtitles answered"),
        }
    }
}

#[async_trait]
impl Hinter for OpenSubtitles {
    type Asking = (IdentifyItem, String);

    fn asking(&self, item: IdentifyItem) -> Option<(IdentifyItem, String)> {
        moviehash(&item).map(|h| (item, h))
    }

    async fn hint(
        &self,
        c: &Config,
        (item, hash): &(IdentifyItem, String),
    ) -> Result<Option<IdentifyHint>, PluginError> {
        let matched = self.matched(c, hash).await?;
        let Some((f, n)) = most_named(&matched) else { return Ok(None) };
        let external_ids = f.external_ids();
        if external_ids.is_empty() {
            return Ok(None);
        }
        let mut detail = format!("hash matches {}", f.named());
        if n < matched.len() {
            detail.push_str(&format!(", {n} of {} subtitles", matched.len()));
        }
        Ok(Some(IdentifyHint { key: item.key.clone(), external_ids, detail }))
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_identify_hints::Hints<OpenSubtitles>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = OpenSubtitles::default();
        assert!(p.manifest().problems().is_empty(), "{:?}", p.manifest().problems());
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn hints_are_offered_for_films_and_series_only() {
        // What a type's offer reaches is the shared crate's to test.
        assert_eq!(OpenSubtitles::default().manifest().offers[0].media_types, ["movie", "series"]);
    }

    #[test]
    fn only_a_moviehash_shaped_hash_is_asked_about() {
        let item = |h: &str| IdentifyItem {
            hashes: [(file_hash::SIZE_ENDS_64K.to_owned(), h.to_owned())].into(),
            ..Default::default()
        };
        assert_eq!(moviehash(&item(" 8E245D9679D31E12 ")).as_deref(), Some("8e245d9679d31e12"));
        for wrong in ["8e245d9679d31e1", "8e245d9679d31e12a", "8e245d9679d31e1g", ""] {
            assert_eq!(moviehash(&item(wrong)), None, "{wrong}");
        }
        assert_eq!(moviehash(&IdentifyItem::default()), None);
    }

    #[test]
    fn the_feature_most_subtitles_name_wins_and_a_split_says_nothing() {
        let f = |id| Feature { feature_id: id, ..Default::default() };
        assert_eq!(most_named(&[f(1), f(2), f(1)]).map(|(g, n)| (g.feature_id, n)), Some((1, 2)));
        assert_eq!(most_named(&[f(1), f(2)]), None);
        assert_eq!(most_named(&[f(1), f(2), f(3)]), None);
        assert_eq!(most_named(&[]), None);
    }

    #[test]
    fn a_debug_config_never_shows_its_key() {
        let c = Config { api_url: DEFAULT_API.into(), api_key: "hunter2".into() };
        assert!(!format!("{c:?}").contains("hunter2"));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_opensubtitles_answers() {
        // Who uploaded each subtitle, and what they said of it, isn't kept.
        let up = Upstream::start(DIR).await.hiding(&["uploader", "comments"]);
        let c = Config { api_url: up.url().into(), api_key: up.secret().into() };
        let s = palantarr_identify_hints::Hints(OpenSubtitles::default());
        up.hold(async |case| palantarr_corpus::answered(&s, &c, case).await).await;
    }
}
