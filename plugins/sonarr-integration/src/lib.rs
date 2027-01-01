//! palantarr-plugin-sonarr-integration: offers Sonarr's series as the `series` media
//! type: its calendar (episodes airing), its library, search through
//! Sonarr's lookup, and requests that add a series to Sonarr and search for
//! its episodes.
//!
//! A series' item id is its TVDB id, which Sonarr uses for lookups and which
//! is the same in the library, search and requests.
//!
//! Its settings are declared in its manifest (see [`settings`]), set in its
//! environment (`PALANTARR_SONARR_INTEGRATION_URL`, `PALANTARR_SONARR_INTEGRATION_API_KEY`, ...) or
//! by an admin in palantarr, and read on each call.

mod brokered;
mod dataset;
mod export;
mod request;
mod upstream;
mod views;

use async_trait::async_trait;
use palantarr_arr_client::{dataset_fields, variant::Variant};
use palantarr_sdk::{
    ArtworkRole, CheckOutcome, Dataset, Doc, Field, FieldKind, ItemRef, Manifest, MediaType, OfferedCapability,
    Resolved, Setting, SettingKind, http,
    integration::{Configured, Integration},
    runtime::{self, PluginError, Upstream},
    service,
};
use palantarr_titles::media_type::SERIES;

use crate::{dataset::reports, views::fields};

const PLUGIN_ID: &str = "sonarr-integration";

/// A television, as a `data:` URL, in a grey that reads on light and dark.

#[derive(Default)]
pub struct Sonarr {
    http: http::Client,
}

impl Configured for Sonarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Sonarr {
    fn manifest(&self) -> Manifest {
        let mut series =
            MediaType::new(SERIES, "TV series").icon(palantarr_sdk::icon::TV).browsed_by(Field::genre().id);
        series.fields = fields();
        Manifest {
            artwork_roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
            artwork_schemes: vec![
                palantarr_titles::scheme::TVDB.into(),
                palantarr_titles::scheme::IMDB.into(),
                palantarr_titles::scheme::TMDB.into(),
            ],
            settings: settings(),
            datasets: vec![Dataset {
                id: "series".into(),
                label: "Sonarr series".into(),
                description: Some(
                    "All TV series in Sonarr with episode counts, missing episodes, disk size and network.".into(),
                ),
                fields: [
                    dataset_fields("Title").to_vec(),
                    vec![
                        Field::year(),
                        Field::status(),
                        Field::new("network", "Network", FieldKind::Enum),
                        Field::new("certification", "Certification", FieldKind::Enum),
                    ],
                    palantarr_titles::episode::count_fields().to_vec(),
                    vec![Field::rating(), Field::genre()],
                ]
                .concat(),
                ..Default::default()
            }],
            reports: reports(),
            docs: vec![
                Doc::operating("Sonarr", "Sonarr adds your Sonarr series to palantarr as TV series."),
                Doc::administering("Sonarr", "TV series and airing episodes in palantarr, from Sonarr."),
            ],
            ..palantarr_arr_client::brokered::manifest(
                "Sonarr",
                env!("CARGO_PKG_VERSION"),
                vec![series],
                &brokered::SHOWS,
            )
            .offering([
                // Its art comes with what it manages: after a media server's.
                OfferedCapability::new(service::ARTWORK).priority(10),
                OfferedCapability::new(service::CATALOGUE_EXPORT).media_type(SERIES),
            ])
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome {
        palantarr_arr_client::brokered::checked(self, c, "upstream").await
    }
}

impl Sonarr {
    fn tvdb_id(r: &ItemRef) -> Result<i64, PluginError> {
        palantarr_arr_client::title_id(r, SERIES, "Sonarr has series", "TVDB")
    }
}

/// The settings, as one call uses them: one Sonarr.
pub struct Config {
    variant: Variant,
    up: Upstream,
    quality_profile: Option<String>,
    root_folder: Option<String>,
    language_profile: Option<String>,
}

impl Config {
    /// From the plugin's settings now. The server doesn't call a plugin
    /// that's missing a required one, but a call can race a change.
    fn now() -> Result<Config, PluginError> {
        Self::from_settings(&runtime::settings())
    }

    fn from_settings(s: &Resolved) -> Result<Config, PluginError> {
        Ok(Config {
            variant: Variant::read("Sonarr", s),
            up: s.upstream("apiKey")?,
            quality_profile: s.str("qualityProfile").map(str::to_owned),
            root_folder: s.str("rootFolder").map(str::to_owned),
            language_profile: s.str("languageProfile").map(str::to_owned),
        })
    }
}

/// What the plugin needs set.
fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Sonarr URL", SettingKind::Url)
            .example("http://sonarr:8989")
            .required()
            .describe("Sonarr as the plugin reaches it, e.g. http://sonarr:8989"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Sonarr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://sonarr.example")
            .describe("Sonarr as a browser reaches it, for links"),
        Setting::new("qualityProfile", "Quality profile", SettingKind::Text)
            .example("HD-1080p")
            .describe("For requested series, by name or id; Sonarr's first if unset"),
        Setting::new("rootFolder", "Root folder", SettingKind::Text)
            .example("/tv")
            .describe("Where requested series go, by path or id; Sonarr's first if unset"),
        Setting::new("languageProfile", "Language profile", SettingKind::Text)
            .describe("Sonarr v3 only, by name or id; Sonarr's first if unset"),
        Variant::setting("Sonarr", "series", "series"),
    ]
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_arr_client::integration::Managed<Sonarr>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::upstream::Series;
    use palantarr_arr_client::integration::Managed;
    use serde_json::Value;

    /// A Sonarr at `url`.
    pub(crate) fn config(url: &str) -> Config {
        Config {
            variant: Variant::new("Sonarr", None),
            up: Upstream { url: url.into(), key: "k".into(), public_url: None },
            quality_profile: None,
            root_folder: None,
            language_profile: None,
        }
    }

    pub(crate) fn series(v: Value) -> Series {
        serde_json::from_value(v).expect("a series as the upstream sends it")
    }

    pub(crate) fn library_series() -> Value {
        json!({
            "id": 12, "tvdbId": 81189, "title": "Breaking Bad", "year": 2008, "titleSlug": "breaking-bad",
            "overview": "A teacher turns to crime.", "network": "AMC", "status": "ended", "certification": "TV-MA",
            "genres": ["Crime", "Drama"], "ratings": {"votes": 100, "value": 9.46},
            "images": [{"coverType": "poster", "remoteUrl": "https://img/bb.jpg"}],
            "statistics": {"seasonCount": 5, "episodeFileCount": 40, "episodeCount": 62, "totalEpisodeCount": 62}
        })
    }

    #[test]
    fn its_settings_are_declared_validly() {
        palantarr_sdk::testing::requires(&Managed(Sonarr::default()).manifest(), &["url", "apiKey"]);
    }

    #[tokio::test]
    async fn it_has_no_other_check() {
        assert!(matches!(Sonarr::default().check("nope").await, Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn its_variant_is_read_from_its_settings() {
        let stored = std::collections::BTreeMap::from([
            ("url".to_owned(), json!("http://sonarr-4k:8989")),
            ("apiKey".to_owned(), json!("k")),
            ("variant".to_owned(), json!(" 4k ")),
        ]);
        let c = Config::from_settings(&palantarr_sdk::Resolved::resolve(PLUGIN_ID, &settings(), &stored, |_| None));
        assert_eq!(c.unwrap().variant, Variant::new("Sonarr", Some("4k")));
    }
}

/// Held to what a real Sonarr answers: the cases and recorded answers in
/// `tests/upstream` (see `palantarr_corpus`;
/// `tools/record-upstream.sh sonarr` records them again).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {

    use palantarr_corpus::Upstream;

    use super::*;
    use palantarr_arr_client::integration::Managed;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_sonarr_answers() {
        let up = Upstream::start(DIR).await;
        let public_url = Some("https://sonarr.example".into());
        let c = Config {
            up: palantarr_sdk::runtime::Upstream { url: up.url().into(), key: up.secret().into(), public_url },
            ..tests::config("")
        };
        let s = Managed(Sonarr::default());
        up.hold(async |case| palantarr_corpus::answered(&s, &c, case).await).await;
    }
}
