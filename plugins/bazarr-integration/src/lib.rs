//! palantarr-plugin-bazarr-integration: connects palantarr to Bazarr for
//! subtitle visibility: missing subtitle counts on Home, wanted subtitle list,
//! per-item subtitle panel in the inspector, and upstream health checks.

use palantarr_sdk::integration::{Configured, Datasets, Integration, Views};
use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_arr_client::ArrClient;
use palantarr_sdk::{
    CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, Fill, FillContent, FillContext, FillData, ListItem,
    Manifest, PluginCheck, PluginReport, PolicyItem, Setting, SettingKind, Tone, http,
    runtime::{self, PluginError},
};
use palantarr_titles::media_type::{MOVIE, SERIES};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

#[derive(Default)]
pub struct Bazarr {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Bazarr URL", SettingKind::Url)
            .example("http://bazarr:6767")
            .required()
            .describe("Bazarr as the plugin reaches it, e.g. http://bazarr:6767"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Bazarr: Settings, General, Security, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://bazarr.example")
            .describe("Bazarr as your browser reaches it"),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("apiKey")
}

#[derive(Deserialize)]
struct Badges {
    #[serde(default)]
    episodes: i64,
    #[serde(default)]
    movies: i64,
    #[serde(default)]
    providers: i64,
}

#[derive(Deserialize)]
struct DataList<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}

#[derive(Deserialize)]
struct WantedMovie {
    title: String,
    #[serde(rename = "radarrId", default)]
    radarr_id: i64,
    #[serde(default)]
    missing_subtitles: Vec<SubLang>,
}

#[derive(Deserialize)]
struct WantedEpisode {
    #[serde(rename = "seriesTitle", default)]
    series_title: String,
    #[serde(rename = "sonarrSeriesId", default)]
    sonarr_series_id: i64,
    #[serde(rename = "episode_number", default)]
    episode_number: String,
    #[serde(default)]
    missing_subtitles: Vec<SubLang>,
}

#[derive(Deserialize)]
struct BazarrMovie {
    #[serde(default)]
    title: String,
    #[serde(rename = "tmdbId", default)]
    tmdb_id: String,
    #[serde(default)]
    subtitles: Vec<SubLang>,
    #[serde(default)]
    missing_subtitles: Vec<SubLang>,
}

/// A title Bazarr's search found: a film has its Radarr id.
#[derive(Deserialize)]
struct Found {
    #[serde(rename = "radarrId", default)]
    radarr_id: Option<i64>,
}

#[derive(Deserialize)]
struct SubLang {
    #[serde(default)]
    name: String,
    #[serde(default)]
    code2: String,
}

impl SubLang {
    fn label(&self) -> &str {
        if !self.name.is_empty() { &self.name } else { &self.code2 }
    }
}

/// A title of Bazarr's, as the policies are asked about it: by its id in
/// Bazarr, unrated (Bazarr keeps no rating).
fn policy_item(media_type: &str, id: i64) -> PolicyItem {
    PolicyItem {
        plugin: "bazarr-integration".into(),
        media_type: media_type.into(),
        item_id: id.to_string(),
        ..Default::default()
    }
}

/// Of the wanted `movies` and `episodes`, those the caller may see.
async fn visible(movies: Vec<WantedMovie>, episodes: Vec<WantedEpisode>) -> (Vec<WantedMovie>, Vec<WantedEpisode>) {
    let movies = runtime::visible(movies, |m| policy_item(MOVIE, m.radarr_id)).await;
    let episodes = runtime::visible(episodes, |e| policy_item(SERIES, e.sonarr_series_id)).await;
    (movies, episodes)
}

impl Bazarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::api(&self.http, &c.url, &c.key, "Bazarr")
    }

    async fn get<T: DeserializeOwned>(
        &self,
        c: &Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError> {
        Ok(self.client(c).get_json(path, query).await?)
    }

    /// The film a panel is for: of the films Bazarr finds by `context`'s
    /// title, the one whose TMDB id is its item's id, else the only one of
    /// that title; none when that's no one film.
    async fn film(&self, c: &Config, context: &FillContext) -> Result<Option<BazarrMovie>, PluginError> {
        let Some(title) = context.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
            return Ok(None);
        };
        let found: Vec<Found> = self.get(c, "system/searches", &[("query", title.to_owned())]).await?;
        let ids: Vec<(&str, String)> =
            found.iter().filter_map(|f| f.radarr_id).map(|id| ("radarrid[]", id.to_string())).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let films: DataList<BazarrMovie> = self.get(c, "movies", &ids).await?;
        let mut films = films.data;
        if let Some(at) = films.iter().position(|m| context.item_id.as_deref() == Some(m.tmdb_id.as_str())) {
            return Ok(Some(films.swap_remove(at)));
        }
        films.retain(|m| m.title.eq_ignore_ascii_case(title));
        Ok((films.len() == 1).then(|| films.swap_remove(0)))
    }

    async fn check_providers(&self, c: &Config) -> CheckOutcome {
        match self.get::<Badges>(c, "badges", &[]).await {
            Ok(b) if b.providers > 0 => CheckOutcome::failed(format!("{} subtitle provider(s) throttled", b.providers)),
            Ok(b) => CheckOutcome::ok(format!(
                "All subtitle providers healthy ({} movies, {} episodes wanted)",
                b.movies, b.episodes
            )),
            Err(e) => CheckOutcome::failed(format!("Could not read subtitle provider status: {e}")),
        }
    }
}

#[async_trait]
impl Datasets for Bazarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "wanted" {
            return Err(PluginError::Unsupported);
        }
        let movies: DataList<WantedMovie> =
            self.get(c, "movies/wanted", &[("start", "0".into()), ("length", "500".into())]).await?;
        let episodes: DataList<WantedEpisode> =
            self.get(c, "episodes/wanted", &[("start", "0".into()), ("length", "500".into())]).await?;
        let (movies, episodes) = visible(movies.data, episodes.data).await;
        let mut rows = Vec::new();
        for m in movies {
            for lang in m.missing_subtitles {
                rows.push(BTreeMap::from([
                    ("kind".into(), json!("movie")),
                    ("title".into(), json!(m.title)),
                    ("language".into(), json!(lang.label())),
                    ("episode".into(), json!("")),
                ]));
            }
        }
        for e in episodes {
            for lang in e.missing_subtitles {
                rows.push(BTreeMap::from([
                    ("kind".into(), json!("episode")),
                    ("title".into(), json!(e.series_title)),
                    ("language".into(), json!(lang.label())),
                    ("episode".into(), json!(e.episode_number)),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Views for Bazarr {
    async fn fill(&self, c: &Config, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        match id {
            "missing" => {
                let b: Badges = self.get(c, "badges", &[]).await?;
                let total = b.movies + b.episodes;
                let caption = if b.providers > 0 {
                    format!("{} movies · {} episodes · {} throttled providers", b.movies, b.episodes, b.providers)
                } else {
                    format!("{} movies · {} episodes", b.movies, b.episodes)
                };
                Ok(FillData::Stat {
                    value: total.to_string(),
                    caption: Some(caption),
                    tone: Some(if total == 0 { Tone::Ok } else { Tone::Warn }),
                    link: c.public_url.clone(),
                })
            }
            "wanted" => {
                let movies: DataList<WantedMovie> =
                    self.get(c, "movies/wanted", &[("start", "0".into()), ("length", "5".into())]).await?;
                let eps: DataList<WantedEpisode> =
                    self.get(c, "episodes/wanted", &[("start", "0".into()), ("length", "5".into())]).await?;
                let (movies, eps) = visible(movies.data, eps.data).await;
                let mut items: Vec<ListItem> = movies
                    .into_iter()
                    .map(|m| ListItem {
                        title: m.title,
                        subtitle: Some(format!(
                            "Movie · {}",
                            m.missing_subtitles.iter().map(SubLang::label).collect::<Vec<_>>().join(", ")
                        )),
                        image: None,
                        link: c.public_url.as_ref().map(|u| format!("{u}/wanted/movies")),
                        at: None,
                        item: None,
                    })
                    .collect();
                items.extend(eps.into_iter().map(|e| {
                    let langs = e.missing_subtitles.iter().map(SubLang::label).collect::<Vec<_>>().join(", ");
                    let sub =
                        if e.episode_number.is_empty() { langs } else { format!("{} · {langs}", e.episode_number) };
                    ListItem {
                        title: e.series_title,
                        subtitle: Some(sub),
                        image: None,
                        link: c.public_url.as_ref().map(|u| format!("{u}/wanted/episodes")),
                        at: None,
                        item: None,
                    }
                }));
                items.truncate(7);
                Ok(FillData::List { items })
            }
            "item-subtitles" => {
                if context.media_type.as_deref() != Some(MOVIE) {
                    return Ok(FillData::List { items: vec![] });
                }
                let Some(m) = self.film(c, &context).await? else {
                    return Ok(FillData::List { items: vec![] });
                };
                let mut items: Vec<ListItem> = m
                    .subtitles
                    .iter()
                    .map(|s| ListItem {
                        title: s.label().to_owned(),
                        subtitle: Some("Available".into()),
                        image: None,
                        link: None,
                        at: None,
                        item: None,
                    })
                    .collect();
                items.extend(m.missing_subtitles.iter().map(|s| ListItem {
                    title: s.label().to_owned(),
                    subtitle: Some("Missing".into()),
                    image: None,
                    link: None,
                    at: None,
                    item: None,
                }));
                Ok(FillData::List { items })
            }
            _ => Err(PluginError::BadRequest(format!("no fill {id}"))),
        }
    }
}

impl Configured for Bazarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Integration for Bazarr {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Metadata],
            id: "bazarr-integration".into(),
            name: "Bazarr".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            fills: vec![
                Fill::stat("missing", "Missing subtitles", 30),
                Fill {
                    id: "wanted".into(),
                    slot: "home.widget".into(),
                    label: "Wanted subtitles".into(),
                    order: 31,
                    content: FillContent::List,
                    needs: Some("browse".into()),
                    size: Some(palantarr_sdk::WidgetSize::new(6, 4).min(3, 2)),
                    ..Default::default()
                },
                // A film's subtitles: Bazarr manages no media of its own.
                Fill {
                    id: "item-subtitles".into(),
                    slot: "item.panel".into(),
                    label: "Subtitles (Bazarr)".into(),
                    order: 20,
                    content: FillContent::List,
                    needs: Some("browse".into()),
                    ..Default::default()
                }
                .for_media_types(&[MOVIE]),
            ],
            settings: settings(),
            checks: vec![
                PluginCheck { id: "upstream".into(), label: "Bazarr reachable".into() },
                PluginCheck { id: "providers".into(), label: "Subtitle providers healthy".into() },
            ],
            datasets: vec![Dataset {
                id: "wanted".into(),
                label: "Missing subtitles (Bazarr)".into(),
                description: Some("Wanted subtitles across movies and episodes, one row per missing language.".into()),
                fields: vec![
                    Field::new("kind", "Media kind", FieldKind::Enum),
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("language", "Language", FieldKind::Enum),
                    Field::new("episode", "Episode", FieldKind::Text),
                ],
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "missing-subtitles-by-language".into(),
                    name: "Missing subtitles by language".into(),
                    description: Some("Count of wanted subtitles grouped by language.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Missing",
                            "source": "dataset:bazarr-integration:wanted",
                            "metric": { "kind": "count" },
                            "group_by": "language",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "missing-subtitles-by-kind".into(),
                    name: "Missing subtitles by media kind".into(),
                    description: Some("Movies vs episodes awaiting subtitles in Bazarr.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Missing",
                            "source": "dataset:bazarr-integration:wanted",
                            "metric": { "kind": "count" },
                            "group_by": "kind",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Bazarr", "Bazarr shows which subtitles are missing."),
                Doc::administering("Bazarr", "Subtitle status and missing subtitle tracking from Bazarr."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    const CHECKS: &'static [&'static str] = &["providers"];

    async fn checked(&self, c: &Config, id: &str) -> CheckOutcome {
        match id {
            "providers" => self.check_providers(c).await,
            _ => self.check_upstream(c).await,
        }
    }

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        self.client(c).check_system_status().await
    }
}

palantarr_sdk::lacks!(Bazarr: Requests, Artwork, Assets, Watching, Arrivals, Jobs, Brokered);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Bazarr>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Bazarr::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("other.md").is_none());
    }

    #[tokio::test]
    async fn health_check_badges_and_wanted_work_end_to_end() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            let json = |body: &str| Answer::text("application/json", body);
            if asked.header("x-api-key") != Some("k1") {
                Answer::status(401)
            } else if asked.is("GET", "/api/system/status") {
                json(r#"{"data":{"bazarr_version":"1.5.1"}}"#)
            } else if asked.is("GET", "/api/badges") {
                json(r#"{"episodes":3,"movies":2,"providers":1}"#)
            } else if asked.is("GET", "/api/movies/wanted") {
                json(r#"{"data":[{"title":"Dune","missing_subtitles":[{"name":"English","code2":"en"}]}]}"#)
            } else if asked.is("GET", "/api/episodes/wanted") {
                json(r#"{"data":[{"seriesTitle":"Silo","episode_number":"S01E02","missing_subtitles":[{"name":"","code2":"fr"}]}]}"#)
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Bazarr::default();
        let cfg = Config { url: url.clone(), key: "k1".into(), public_url: Some("https://bazarr.example".into()) };

        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message == "Bazarr v1.5.1", "{ok:?}");
        let bad = plugin.check_upstream(&Config { url, key: "no".into(), public_url: None }).await;
        assert!(!bad.ok && bad.message.contains("API key"), "{bad:?}");

        let FillData::Stat { value, caption, tone, .. } =
            plugin.fill(&cfg, "missing", FillContext::default()).await.unwrap()
        else {
            panic!("expected stat")
        };
        assert_eq!(value, "5");
        assert!(caption.unwrap().contains("1 throttled"));
        assert_eq!(tone, Some(Tone::Warn));

        let FillData::List { items } = plugin.fill(&cfg, "wanted", FillContext::default()).await.unwrap() else {
            panic!("expected list")
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Dune");
        assert_eq!(items[1].subtitle.as_deref(), Some("S01E02 · fr"));

        let book_ctx = FillContext { media_type: Some("book".into()), ..Default::default() };
        let FillData::List { items } = plugin.fill(&cfg, "item-subtitles", book_ctx).await.unwrap() else {
            panic!("expected list")
        };
        assert!(items.is_empty());
        assert!(matches!(plugin.fill(&cfg, "nope", FillContext::default()).await, Err(PluginError::BadRequest(_))));

        let prov = plugin.check_providers(&cfg).await;
        assert!(!prov.ok && prov.message.contains("throttled"), "{prov:?}");

        let ds = plugin.dataset(&cfg, "wanted").await.unwrap();
        assert_eq!(ds.rows.len(), 2);
        assert_eq!(ds.rows[0]["kind"], "movie");
        assert_eq!(ds.rows[0]["language"], "English");
        assert_eq!(ds.rows[1]["kind"], "episode");
        assert_eq!(ds.rows[1]["language"], "fr");
        assert!(matches!(plugin.dataset(&cfg, "nope").await, Err(PluginError::Unsupported)));
    }
}
