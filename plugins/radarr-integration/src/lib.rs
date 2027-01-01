//! palantarr-plugin-radarr-integration: offers Radarr's films as the `movie` media type:
//! its calendar, its library, search through Radarr's lookup, and requests
//! that add a film to Radarr and search for it.
//!
//! A film's item id is its TMDB id, which Radarr uses for lookups and which
//! is the same in the library, search and requests.
//!
//! Its settings are declared in its manifest (see [`settings`]), set in its
//! environment (`PALANTARR_RADARR_INTEGRATION_URL`, `PALANTARR_RADARR_INTEGRATION_API_KEY`, ...) or
//! by an admin in palantarr, and read on each call.

mod brokered;
mod dataset;
mod export;
mod request;
mod upstream;
mod views;

use async_trait::async_trait;
use palantarr_arr_client::{dataset_fields, variant::Variant};
use palantarr_sdk::integration::{Configured, Integration};
use palantarr_sdk::{
    ArtworkRole, CheckOutcome, Dataset, Doc, ItemRef, Manifest, MediaType, OfferedCapability, PluginReport, Resolved,
    Setting, SettingKind, http,
    runtime::{self, PluginError, Upstream},
    service, variant,
};
use palantarr_titles::media_type::MOVIE;
use serde_json::json;

use crate::views::fields;

const PLUGIN_ID: &str = "radarr-integration";

/// A film reel, as a `data:` URL, in a grey that reads on light and dark.

#[derive(Default)]
pub struct Radarr {
    http: http::Client,
}

impl Configured for Radarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Integration for Radarr {
    fn manifest(&self) -> Manifest {
        let mut movie = MediaType::new(MOVIE, "Movies")
            .icon(palantarr_sdk::icon::FILM)
            .browsed_by(palantarr_sdk::Field::genre().id);
        movie.fields = fields();
        Manifest {
            artwork_roles: vec![ArtworkRole::Cover, ArtworkRole::Backdrop],
            artwork_schemes: vec![palantarr_titles::scheme::TMDB.into(), palantarr_titles::scheme::IMDB.into()],
            settings: settings(),
            datasets: vec![Dataset {
                id: "movies".into(),
                label: "Radarr movies".into(),
                description: Some(
                    "All movies in Radarr with disk size, runtime, certification, rating and status.".into(),
                ),
                // A film's own fields, but its variant: a dataset is one Radarr's.
                fields: dataset_fields("Title")
                    .into_iter()
                    .chain(fields().into_iter().filter(|f| f.id != variant::FIELD))
                    .collect(),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "radarr-storage-by-year".into(),
                    name: "Movie storage by release year".into(),
                    description: Some("Total disk usage of Radarr movies grouped by year.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Size",
                            "source": "dataset:radarr-integration:movies",
                            "metric": { "kind": "sum", "field": "size_bytes" },
                            "group_by": "year",
                            "filters": [{ "field": "available", "op": "eq", "value": "yes" }]
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "radarr-by-certification".into(),
                    name: "Movies by certification".into(),
                    description: Some("Count of Radarr movies grouped by age rating / certification.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Movies",
                            "source": "dataset:radarr-integration:movies",
                            "metric": { "kind": "count" },
                            "group_by": "certification",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Radarr", "Radarr adds your Radarr films to palantarr as Movies."),
                Doc::administering("Radarr", "Movies in palantarr, from Radarr."),
            ],
            ..palantarr_arr_client::brokered::manifest(
                "Radarr",
                env!("CARGO_PKG_VERSION"),
                vec![palantarr_titles::table::logged(movie)],
                &brokered::FILMS,
            )
            .offering([
                // Its art comes with what it manages: after a media server's.
                OfferedCapability::new(service::ARTWORK).priority(10),
                OfferedCapability::new(service::CATALOGUE_EXPORT).media_type(MOVIE),
            ])
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome {
        palantarr_arr_client::brokered::checked(self, c, "upstream").await
    }
}

impl Radarr {
    fn tmdb_id(r: &ItemRef) -> Result<i64, PluginError> {
        palantarr_arr_client::title_id(r, MOVIE, "Radarr has films", "TMDB")
    }
}

/// The settings, as the plugin uses them: one Radarr.
#[derive(Clone)]
pub struct Config {
    variant: Variant,
    up: Upstream,
    quality_profile: Option<String>,
    root_folder: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        Self::from_settings(&runtime::settings())
    }

    fn from_settings(s: &Resolved) -> Result<Config, PluginError> {
        Ok(Config {
            variant: Variant::read("Radarr", s),
            up: s.upstream("apiKey")?,
            quality_profile: s.str("qualityProfile").map(str::to_owned),
            root_folder: s.str("rootFolder").map(str::to_owned),
        })
    }
}

/// What the plugin needs set.
fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Radarr URL", SettingKind::Url)
            .example("http://radarr:7878")
            .required()
            .describe("Radarr as the plugin reaches it, e.g. http://radarr:7878"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Radarr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://radarr.example")
            .describe("Radarr as a browser reaches it, for links"),
        Setting::new("qualityProfile", "Quality profile", SettingKind::Text)
            .example("HD-1080p")
            .describe("For requested films, by name or id; Radarr's first if unset"),
        Setting::new("rootFolder", "Root folder", SettingKind::Text)
            .example("/movies")
            .describe("Where requested films go, by path or id; Radarr's first if unset"),
        Variant::setting("Radarr", "films", "film"),
    ]
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<palantarr_arr_client::integration::Managed<Radarr>>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::upstream::Movie;
    use palantarr_arr_client::integration::Managed;
    use serde_json::Value;

    /// A Radarr at `url`, with no variant.
    pub(crate) fn config(url: &str) -> Config {
        Config {
            variant: Variant::new("Radarr", None),
            up: Upstream { url: url.into(), key: "k".into(), public_url: None },
            quality_profile: None,
            root_folder: None,
        }
    }

    pub(crate) fn movie(v: Value) -> Movie {
        serde_json::from_value(v).expect("a movie as the upstream sends it")
    }

    pub(crate) fn film(id: &str) -> ItemRef {
        ItemRef::new(MOVIE, id)
    }

    #[test]
    fn its_settings_are_declared_validly() {
        palantarr_sdk::testing::requires(&Managed(Radarr::default()).manifest(), &["url", "apiKey"]);
    }

    #[tokio::test]
    async fn it_has_no_other_check() {
        assert!(matches!(Radarr::default().check("nope").await, Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn its_variant_is_read_from_its_settings() {
        let resolve = |variant: &str| {
            let stored = BTreeMap::from([
                ("url".to_owned(), json!("http://radarr-4k:7878")),
                ("apiKey".to_owned(), json!("k")),
                ("variant".to_owned(), json!(variant)),
            ]);
            Config::from_settings(&Resolved::resolve(PLUGIN_ID, &settings(), &stored, |_| None)).unwrap()
        };
        assert_eq!(resolve(" 4k ").variant, Variant::new("Radarr", Some("4k")));
        assert_eq!(resolve("  ").variant, Variant::new("Radarr", None));
    }
}

/// Held to what a real Radarr answers: the cases and recorded answers in
/// `tests/upstream` (see `palantarr_corpus`;
/// `tools/record-upstream.sh radarr` records them again).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;
    use palantarr_arr_client::integration::Managed;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_radarr_answers() {
        let up = Upstream::start(DIR).await;
        let public_url = Some("https://radarr.example".into());
        let c = Config {
            up: palantarr_sdk::runtime::Upstream { url: up.url().into(), key: up.secret().into(), public_url },
            ..tests::config("")
        };
        let r = Managed(Radarr::default());
        up.hold(async |case| palantarr_corpus::answered(&r, &c, case).await).await;
    }
}
