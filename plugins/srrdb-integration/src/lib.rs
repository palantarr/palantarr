//! palantarr-plugin-srrdb-integration: what scene releases are, from srrDB
//! (`https://api.srrdb.com`), which lists them with their IMDb ids.
//!
//! Offers `identify.hints`: for each item whose name, or folder's name, is
//! shaped like a scene release (no spaces, a `-GROUP` at its end), the IMDb
//! id srrDB lists for that exact release. Names that aren't are never sent.

use std::path::Path;

use async_trait::async_trait;
use palantarr_identify_hints::{Hinter, manifest};
use palantarr_sdk::integration::{Configured, Integration};
use palantarr_sdk::{
    CheckOutcome, Doc, IdentifyHint, IdentifyItem, Manifest, Setting, SettingKind, http,
    runtime::{self, PluginError},
};
use palantarr_titles::media_type;
use serde::Deserialize;

pub const ID: &str = "srrdb-integration";
const DEFAULT_API: &str = "https://api.srrdb.com";
const DEFAULT_USER_AGENT: &str = "palantarr-srrdb-integration/0.1";

#[derive(Clone, Default)]
pub struct Srrdb {
    http: http::Client,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub api_url: String,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { api_url: DEFAULT_API.into(), user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            api_url: s.text("apiUrl").unwrap_or(DEFAULT_API).trim_end_matches('/').to_owned(),
            user_agent: s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned(),
        }
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("apiUrl", "srrDB API URL", SettingKind::Url).default_value(DEFAULT_API).describe("srrDB's API"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("Generic User-Agent sent with srrDB requests"),
    ]
}

#[derive(Debug, Default, Deserialize)]
struct Found {
    #[serde(default)]
    results: Vec<Listed>,
}

#[derive(Debug, Default, Deserialize)]
struct Listed {
    #[serde(default)]
    release: String,
    #[serde(default, rename = "imdbId")]
    imdb_id: Option<String>,
}

/// Whether `name` is shaped like a scene release: no spaces, words joined
/// by dots or underscores, and a group after its last dash.
pub fn release_shaped(name: &str) -> bool {
    let Some((body, group)) = name.rsplit_once('-') else { return false };
    !name.contains(char::is_whitespace)
        && (body.contains('.') || body.contains('_'))
        && !group.is_empty()
        && group.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The release names `item` may be listed as: its name without a file's
/// extension, then its folder's; only those [`release_shaped`].
pub fn release_names(item: &IdentifyItem) -> Vec<String> {
    let own = Path::new(&item.name);
    let stem = match own.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.len() <= 4 && ext.chars().all(|c| c.is_ascii_alphanumeric()) => {
            own.file_stem().and_then(|s| s.to_str()).unwrap_or(&item.name)
        }
        _ => &item.name,
    };
    let folder = item.path.as_deref().and_then(|p| Path::new(p).parent()?.file_name()?.to_str().map(str::to_owned));
    let mut names: Vec<String> = vec![];
    for n in std::iter::once(stem.to_owned()).chain(folder) {
        if release_shaped(&n) && !names.iter().any(|m| m.eq_ignore_ascii_case(&n)) {
            names.push(n);
        }
    }
    names
}

impl Srrdb {
    /// The release srrDB lists as exactly `name` (any case), if it has one.
    async fn listed(&self, c: &Config, name: &str) -> Result<Option<Listed>, PluginError> {
        let url = format!("{}/v1/search/r:{}", c.api_url, http::encode_component(name));
        let found: Found = self
            .http
            .get(url)
            .header("User-Agent", &c.user_agent)
            .send()
            .await
            .map_err(PluginError::upstream)?
            .error_for_status()
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected srrDB answer: {e}")))?;
        Ok(found.results.into_iter().find(|l| l.release.eq_ignore_ascii_case(name)))
    }
}

impl Configured for Srrdb {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for Srrdb {
    fn manifest(&self) -> Manifest {
        manifest(
            ID,
            "srrDB",
            env!("CARGO_PKG_VERSION"),
            "api.srrdb.com",
            &[media_type::MOVIE, media_type::SERIES],
            settings(),
            vec![
                Doc::operating("srrDB", "Scene releases' IMDb ids, weighed when files are identified."),
                Doc::administering("srrDB", "What scene releases are: their IMDb ids, by name."),
            ],
        )
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.listed(c, "palantarr.check-NONE").await, |_| "srrDB answered")
    }
}

#[async_trait]
impl Hinter for Srrdb {
    type Asking = IdentifyItem;

    fn asking(&self, item: IdentifyItem) -> Option<IdentifyItem> {
        (!release_names(&item).is_empty()).then_some(item)
    }

    /// The first of `item`'s release names srrDB lists with an IMDb id.
    async fn hint(&self, c: &Config, item: &IdentifyItem) -> Result<Option<IdentifyHint>, PluginError> {
        for name in release_names(item) {
            let Some(l) = self.listed(c, &name).await? else { continue };
            let Some(imdb) = l.imdb_id.as_deref().map(str::trim).filter(|i| i.bytes().all(|b| b.is_ascii_digit()))
            else {
                continue;
            };
            if imdb.is_empty() {
                continue;
            }
            return Ok(Some(IdentifyHint {
                key: item.key.clone(),
                external_ids: [(palantarr_titles::scheme::IMDB.to_owned(), format!("tt{imdb}"))].into(),
                detail: format!("listed as {}", l.release),
            }));
        }
        Ok(None)
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_identify_hints::Hints<Srrdb>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Srrdb::default();
        assert!(p.manifest().problems().is_empty(), "{:?}", p.manifest().problems());
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn hints_are_offered_for_films_and_series_only() {
        // What a type's offer reaches is the shared crate's to test.
        assert_eq!(Srrdb::default().manifest().offers[0].media_types, ["movie", "series"]);
    }

    #[test]
    fn only_release_shaped_names_are_asked_about() {
        for (name, shaped) in [
            ("Night.Of.The.Living.Dead.1968.1080p.Bluray.x264-hV", true),
            ("night_of_the_living_dead_1968_x264-grp", true),
            ("The Great Train Robbery (1903)", false),
            ("TheGreatTrainRobbery_512kb", false),
            ("Night.Of.The.Living.Dead.1968.1080p", false),
            ("Some-Thing", false),
            ("A.Film.2026-", false),
        ] {
            assert_eq!(release_shaped(name), shaped, "{name}");
        }
    }

    #[test]
    fn a_file_is_asked_as_its_name_then_its_folders() {
        let item = IdentifyItem {
            key: "k".into(),
            name: "hv-notld-720p.mkv".into(),
            path: Some("/media/downloads/Night.Of.The.Living.Dead.1968.720p.Bluray.x264-hV/hv-notld-720p.mkv".into()),
            ..Default::default()
        };
        assert_eq!(release_names(&item), ["Night.Of.The.Living.Dead.1968.720p.Bluray.x264-hV"]);
        let named = IdentifyItem { name: "a.film.2026.1080p.x264-grp.mkv".into(), ..Default::default() };
        assert_eq!(release_names(&named), ["a.film.2026.1080p.x264-grp"]);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_srrdb_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config { api_url: up.url().into(), ..Config::default() };
        let s = palantarr_identify_hints::Hints(Srrdb::default());
        up.hold(async |case| palantarr_corpus::answered(&s, &c, case).await).await;
    }
}
