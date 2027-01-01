//! palantarr-plugin-prowlarr-integration: connects palantarr to Prowlarr for
//! indexer health checks in Doctor, an Indexers stat widget on Home,
//! interactive search, and the brokered `indexer.search` capability.

use palantarr_sdk::integration::{Configured, Datasets, Integration, Views};
use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_arr_client::ArrClient;
use palantarr_sdk::{
    CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, Fill, FillContext, FillData, IndexerSearchRequest,
    IndexerSearchResponse, Item, Manifest, OfferedCapability, PluginCheck, PluginReport, SearchQuery, SearchResult,
    Setting, SettingKind, Tone, http,
    runtime::{self, PluginError},
    service,
};
use palantarr_titles::media_type;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Prowlarr {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Prowlarr URL", SettingKind::Url)
            .example("http://prowlarr:9696")
            .required()
            .describe("Prowlarr as the plugin reaches it, e.g. http://prowlarr:9696"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .required()
            .describe("Prowlarr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://prowlarr.example")
            .describe("Prowlarr as your browser reaches it"),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("apiKey")
}

#[derive(Deserialize)]
struct Indexer {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    enable: bool,
    #[serde(default)]
    protocol: String,
    #[serde(default)]
    priority: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexerStatus {
    indexer_id: i64,
    #[serde(default)]
    disabled_till: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    guid: String,
    title: String,
    #[serde(default)]
    indexer: String,
    #[serde(default)]
    indexer_id: i64,
    #[serde(default)]
    protocol: String,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    seeders: Option<i64>,
    #[serde(default)]
    leechers: Option<i64>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    magnet_url: Option<String>,
    #[serde(default)]
    info_url: Option<String>,
    #[serde(default)]
    publish_date: Option<String>,
    #[serde(default)]
    categories: Vec<Category>,
    #[serde(default)]
    grabs: Option<i64>,
    /// Ids Prowlarr knows it by; 0 when it knows none.
    #[serde(default)]
    imdb_id: i64,
    #[serde(default)]
    tmdb_id: i64,
    #[serde(default)]
    tvdb_id: i64,
}

impl Release {
    /// The ids Prowlarr knows it by, by scheme.
    fn external_ids(&self) -> BTreeMap<String, String> {
        let imdb = (self.imdb_id > 0).then(|| (palantarr_titles::scheme::IMDB, format!("tt{:07}", self.imdb_id)));
        let numbered = [(palantarr_titles::scheme::TMDB, self.tmdb_id), (palantarr_titles::scheme::TVDB, self.tvdb_id)]
            .into_iter()
            .filter(|(_, id)| *id > 0)
            .map(|(scheme, id)| (scheme, id.to_string()));
        imdb.into_iter().chain(numbered).map(|(scheme, id)| (scheme.to_owned(), id)).collect()
    }
}

#[derive(Deserialize)]
struct Category {
    id: i64,
}

fn media_type_for_categories(cats: &[Category]) -> &'static str {
    for c in cats {
        match c.id / 1000 {
            2 => return media_type::MOVIE,
            5 => return media_type::SERIES,
            7 => return media_type::BOOK,
            _ => {}
        }
    }
    "release"
}

/// The IDs Prowlarr searches by, and the token each is written as.
const SEARCHED_IDS: [(&str, &str); 4] = [
    (palantarr_titles::scheme::IMDB, "ImdbId"),
    (palantarr_titles::scheme::TMDB, "TmdbId"),
    (palantarr_titles::scheme::TVDB, "TvdbId"),
    ("tvrage", "TvRageId"),
];

fn build_prowlarr_query(req: &IndexerSearchRequest) -> Result<Vec<(&'static str, String)>, PluginError> {
    let schemes = SEARCHED_IDS.map(|(scheme, _)| scheme);
    req.check(&schemes).map_err(PluginError::BadRequest)?;
    let tokens = req.ids_among(&schemes).into_iter().filter_map(|(scheme, id)| {
        let (_, token) = SEARCHED_IDS.iter().find(|(s, _)| *s == scheme)?;
        Some(format!("{{{token}:{id}}}"))
    });
    let trimmed = req.query.trim();
    let query: Vec<String> = (!trimmed.is_empty()).then(|| trimmed.to_owned()).into_iter().chain(tokens).collect();
    // The feed is a search with no terms: Prowlarr's latest releases.
    let kind = req.media_type.as_deref().and_then(media_type::search_kind).unwrap_or("search");
    let mut params: Vec<(&'static str, String)> = vec![("query", query.join(" ")), ("type", kind.to_owned())];
    params.extend(req.categories.iter().map(|c| ("categories", c.to_string())));
    params.extend(req.paging());
    Ok(params)
}

fn normalize_protocol(raw: &str, magnet_url: Option<&str>, seeders: Option<i64>) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "torrent" => "torrent".into(),
        "usenet" | "nzb" => "nzb".into(),
        _ => {
            if magnet_url.is_some() || seeders.is_some() {
                "torrent".into()
            } else {
                "nzb".into()
            }
        }
    }
}

fn non_empty(opt: Option<String>) -> Option<String> {
    opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

impl Prowlarr {
    fn client<'a>(&'a self, c: &'a Config) -> ArrClient<'a> {
        ArrClient::v1(&self.http, &c.url, &c.key, "Prowlarr")
    }

    async fn indexer_search(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req = IndexerSearchRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        let params = build_prowlarr_query(&req)?;
        let releases: Vec<Release> = self.client(c).get_json("search", &params).await?;
        let cap = req.kept();
        let wanted = req.protocol.as_deref().map(str::trim).filter(|p| !p.is_empty());
        let results: Vec<palantarr_sdk::Release> = releases
            .into_iter()
            .map(|r| {
                let external_ids = r.external_ids();
                let magnet_url = non_empty(r.magnet_url);
                let download_url = non_empty(r.download_url);
                let info_url = non_empty(r.info_url);
                let publish_date = non_empty(r.publish_date);
                let protocol = normalize_protocol(&r.protocol, magnet_url.as_deref(), r.seeders);
                palantarr_sdk::Release {
                    title: r.title,
                    guid: r.guid,
                    indexer: r.indexer,
                    indexer_id: r.indexer_id,
                    protocol,
                    size_bytes: r.size.max(0),
                    seeders: r.seeders,
                    leechers: r.leechers,
                    grabs: r.grabs,
                    download_url,
                    magnet_url,
                    info_url,
                    publish_date,
                    categories: r.categories.into_iter().map(|cat| cat.id).collect(),
                    external_ids,
                    ..Default::default()
                }
            })
            .filter(|r| wanted.is_none_or(|p| r.protocol.eq_ignore_ascii_case(p)))
            .take(cap)
            .collect();
        serde_json::to_value(IndexerSearchResponse { results })
            .map_err(|e| PluginError::Upstream(format!("failed to encode results: {e}")))
    }

    async fn check_indexers(&self, c: &Config) -> CheckOutcome {
        let indexers: Vec<Indexer> = match self.client(c).get_json("indexer", &[]).await {
            Ok(v) => v,
            Err(e) => return CheckOutcome::failed(format!("Could not read indexers: {e}")),
        };
        let statuses: Vec<IndexerStatus> = match self.client(c).get_json("indexerstatus", &[]).await {
            Ok(v) => v,
            Err(e) => return CheckOutcome::failed(format!("Could not read indexer status: {e}")),
        };
        let enabled = indexers.iter().filter(|i| i.enable).count();
        let failing: Vec<&str> = statuses
            .iter()
            .filter(|s| s.disabled_till.is_some())
            .filter_map(|s| indexers.iter().find(|i| i.id == s.indexer_id).map(|i| i.name.as_str()))
            .collect();
        if failing.is_empty() {
            CheckOutcome::ok(format!("{enabled} enabled indexers healthy"))
        } else {
            CheckOutcome::failed(format!("{} indexer(s) backed off: {}", failing.len(), failing.join(", ")))
        }
    }
}

#[async_trait]
impl Datasets for Prowlarr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "indexers" {
            return Err(PluginError::Unsupported);
        }
        let indexers: Vec<Indexer> = self.client(c).get_json("indexer", &[]).await?;
        let statuses: Vec<IndexerStatus> = self.client(c).get_json("indexerstatus", &[]).await?;
        let rows = indexers
            .into_iter()
            .map(|i| {
                let backed_off = statuses.iter().any(|s| s.indexer_id == i.id && s.disabled_till.is_some());
                let status = if !i.enable {
                    "disabled"
                } else if backed_off {
                    "backed_off"
                } else {
                    "healthy"
                };
                let protocol = if i.protocol.trim().is_empty() { "unknown".to_owned() } else { i.protocol };
                BTreeMap::from([
                    ("indexer".into(), json!(i.name)),
                    ("protocol".into(), json!(protocol)),
                    ("enabled".into(), json!(if i.enable { "yes" } else { "no" })),
                    ("status".into(), json!(status)),
                    ("priority".into(), json!(i.priority)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Views for Prowlarr {
    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let releases: Vec<Release> = self.client(c).get_json("search", &[("query", q.q.clone())]).await?;
        Ok(releases
            .into_iter()
            .filter_map(|r| {
                let mt = media_type_for_categories(&r.categories);
                if !q.wants_media(mt) {
                    return None;
                }
                let mut parts = vec![];
                if !r.indexer.is_empty() {
                    parts.push(r.indexer.clone());
                }
                if let Ok(size) = u64::try_from(r.size)
                    && size > 0
                {
                    parts.push(palantarr_sdk::byte_size(size));
                }
                if let Some(s) = r.seeders {
                    parts.push(format!("{s} seeders"));
                }
                let mut fields = BTreeMap::new();
                if !r.indexer.is_empty() {
                    fields.insert("indexer".into(), json!(r.indexer));
                }
                Some(SearchResult {
                    item: Item {
                        id: r.guid,
                        media_type: mt.into(),
                        title: r.title,
                        subtitle: (!parts.is_empty()).then(|| parts.join(" · ")),
                        overview: None,
                        image: None,
                        link: r.info_url.or_else(|| c.public_url.clone()),
                        available: false,
                        content_rating: None,
                        fields,
                        ..Default::default()
                    },
                    in_library: false,
                })
            })
            .take(30)
            .collect())
    }

    async fn fill(&self, c: &Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "indexers" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let indexers: Vec<Indexer> = self.client(c).get_json("indexer", &[]).await?;
        let statuses: Vec<IndexerStatus> = self.client(c).get_json("indexerstatus", &[]).await?;
        let enabled = indexers.iter().filter(|i| i.enable).count();
        let failing = statuses.iter().filter(|s| s.disabled_till.is_some()).count();
        Ok(FillData::Stat {
            value: enabled.to_string(),
            caption: Some(if failing > 0 { format!("{failing} backed off") } else { "All healthy".into() }),
            tone: Some(if failing > 0 { Tone::Warn } else { Tone::Ok }),
            link: c.public_url.clone(),
        })
    }
}

impl Configured for Prowlarr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Integration for Prowlarr {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Indexer],
            id: "prowlarr-integration".into(),
            name: "Prowlarr".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::INDEXER_SEARCH)
                    .tag(palantarr_sdk::protocol::TORRENT)
                    .tag(palantarr_sdk::protocol::NZB),
            ],
            fills: vec![Fill {
                needs: Some("manage_plugins".into()),
                ..Fill::stat("indexers", "Indexers (Prowlarr)", 35)
            }],
            settings: settings(),
            checks: vec![
                PluginCheck { id: "upstream".into(), label: "Prowlarr reachable".into() },
                PluginCheck { id: "indexers".into(), label: "Prowlarr indexers healthy".into() },
            ],
            datasets: vec![Dataset {
                id: "indexers".into(),
                label: "Prowlarr indexers".into(),
                description: Some(
                    "Configured indexers with protocol, priority and current health/backoff status.".into(),
                ),
                fields: vec![
                    Field::new("indexer", "Indexer", FieldKind::Text),
                    Field::new("protocol", "Protocol", FieldKind::Enum),
                    Field::new("enabled", "Enabled", FieldKind::Enum),
                    Field::status(),
                    Field::new("priority", "Priority", FieldKind::Number),
                ],
                needs: Some("manage_plugins".into()),
            }],
            reports: vec![
                PluginReport {
                    id: "indexers-by-status".into(),
                    name: "Indexers by status".into(),
                    description: Some("Breakdown of healthy, backed-off and disabled indexers in Prowlarr.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Indexers",
                            "source": "dataset:prowlarr-integration:indexers",
                            "metric": { "kind": "count" },
                            "group_by": "status",
                            "filters": []
                        }]
                    }),
                    needs: Some("manage_plugins".into()),
                    ..Default::default()
                },
                PluginReport {
                    id: "indexers-by-protocol".into(),
                    name: "Indexers by protocol".into(),
                    description: Some("Number of Prowlarr indexers per protocol (torrent vs nzb).".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Indexers",
                            "source": "dataset:prowlarr-integration:indexers",
                            "metric": { "kind": "count" },
                            "group_by": "protocol",
                            "filters": []
                        }]
                    }),
                    needs: Some("manage_plugins".into()),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating(
                    "Prowlarr",
                    "Prowlarr searches your indexers, both for you and for the plugins that fetch media.",
                ),
                Doc::administering("Prowlarr", "Indexer health checks, stats and search from Prowlarr."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    const CHECKS: &'static [&'static str] = &["indexers"];

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        self.client(c).check_system_status().await
    }

    async fn checked(&self, c: &Config, id: &str) -> CheckOutcome {
        match id {
            "indexers" => self.check_indexers(c).await,
            _ => self.check_upstream(c).await,
        }
    }
}

palantarr_sdk::broker_indexer!(Prowlarr);

palantarr_sdk::lacks!(Prowlarr: Requests, Artwork, Assets, Watching, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Prowlarr>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::integration::Brokered;

    use super::*;

    #[test]
    fn maps_newznab_categories_sizes_and_query_params() {
        assert_eq!(media_type_for_categories(&[Category { id: 2040 }]), "movie");
        assert_eq!(media_type_for_categories(&[Category { id: 5030 }]), "series");
        assert_eq!(media_type_for_categories(&[Category { id: 7020 }]), "book");
        assert_eq!(media_type_for_categories(&[Category { id: 8000 }]), "release");

        assert_eq!(normalize_protocol("torrent", None, None), "torrent");
        assert_eq!(normalize_protocol("Usenet", None, None), "nzb");
        assert_eq!(normalize_protocol("", Some("magnet:?xt=urn:btih:abc"), None), "torrent");
        assert_eq!(normalize_protocol("", None, Some(10)), "torrent");
        assert_eq!(normalize_protocol("", None, None), "nzb");

        // Empty query without external_ids is the feed; only unrecognized external_ids is rejected.
        assert_eq!(
            build_prowlarr_query(&IndexerSearchRequest { categories: vec![2000], ..Default::default() }).unwrap(),
            [("query", String::new()), ("type", "search".to_owned()), ("categories", "2000".to_owned())]
        );
        assert!(matches!(
            build_prowlarr_query(&IndexerSearchRequest {
                external_ids: BTreeMap::from([(palantarr_titles::scheme::ISBN.into(), "9780441172719".into())]),
                ..Default::default()
            }),
            Err(PluginError::BadRequest(_))
        ));
        // Negative/zero category and limit == 0 are rejected.
        assert!(matches!(
            build_prowlarr_query(&IndexerSearchRequest {
                query: "dune".into(),
                categories: vec![0],
                ..Default::default()
            }),
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(
            build_prowlarr_query(&IndexerSearchRequest { query: "dune".into(), limit: Some(0), ..Default::default() }),
            Err(PluginError::BadRequest(_))
        ));
        // Valid query with external_ids, categories, media_type, limit, offset.
        let params = build_prowlarr_query(&IndexerSearchRequest {
            query: "Dune".into(),
            categories: vec![2040, 2045],
            media_type: Some("movie".into()),
            external_ids: BTreeMap::from([
                (palantarr_titles::scheme::IMDB.into(), "tt1160419".into()),
                (palantarr_titles::scheme::TMDB.into(), "438631".into()),
            ]),
            limit: Some(25),
            offset: Some(10),
            ..Default::default()
        })
        .unwrap();
        assert!(params.contains(&("query", "Dune {ImdbId:tt1160419} {TmdbId:438631}".into())));
        assert!(params.contains(&("type", "movie".into())));
        assert!(params.contains(&("categories", "2040".into())));
        assert!(params.contains(&("categories", "2045".into())));
        assert!(params.contains(&("limit", "25".into())));
        assert!(params.contains(&("offset", "10".into())));
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Prowlarr::default();
        let m = p.manifest();
        assert!(m.problems().is_empty());
        let offer = m.offers.iter().find(|o| o.capability == "indexer.search").unwrap();
        assert_eq!(offer.tags, vec!["torrent", "nzb"]);
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("nope.md").is_none());
    }

    /// A Prowlarr with three indexers, one backed off and one off, and two
    /// releases to find; and the config that reaches it.
    async fn mock_prowlarr() -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let fake = Upstream::start(|asked| {
            if asked.header("x-api-key") != Some("pk") {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/system/status") {
                Answer::text("application/json", r#"{"version":"1.25.0"}"#)
            } else if asked.is("GET", "/api/v1/indexerstatus") {
                Answer::text("application/json", r#"[{"indexerId":2,"disabledTill":"2026-12-01T00:00:00Z"}]"#)
            } else if asked.is("GET", "/api/v1/indexer") {
                Answer::text("application/json", r#"[{"id":1,"name":"IndexerA","enable":true,"protocol":"torrent","priority":25},{"id":2,"name":"IndexerB","enable":true,"protocol":"usenet","priority":10},{"id":3,"name":"Off","enable":false,"protocol":"torrent","priority":50}]"#)
            } else if asked.is("GET", "/api/v1/search") {
                Answer::text(
                    "application/json",
                    r#"[
                        {
                            "guid":"g1",
                            "title":"Dune 2021 2160p",
                            "indexer":"IndexerA",
                            "indexerId":1,
                            "protocol":"torrent",
                            "size":2147483648,
                            "seeders":42,
                            "leechers":7,
                            "grabs":310,
                            "imdbId":1160419,
                            "tmdbId":438631,
                            "tvdbId":0,
                            "downloadUrl":"http://prowlarr/dl/g1",
                            "magnetUrl":"magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
                            "infoUrl":"https://tracker.example/g1",
                            "publishDate":"2026-11-01T10:00:00Z",
                            "categories":[{"id":2040},{"id":2045}]
                        },
                        {
                            "guid":"g2",
                            "title":"Silo S01",
                            "indexer":"IndexerB",
                            "indexerId":2,
                            "protocol":"usenet",
                            "size":104857600,
                            "downloadUrl":"http://prowlarr/dl/g2.nzb",
                            "publishDate":"2026-11-02T12:00:00Z",
                            "categories":[{"id":5030}]
                        }
                    ]"#,
                )
            } else {
                Answer::status(404)
            }
        })
        .await;
        let cfg = Config {
            url: fake.url().to_owned(),
            key: "pk".into(),
            public_url: Some("https://prowlarr.example".into()),
        };
        (fake, cfg)
    }

    #[tokio::test]
    async fn the_checks_read_the_version_key_and_backed_off_indexers() {
        let (_fake, cfg) = mock_prowlarr().await;
        let plugin = Prowlarr::default();
        let up = plugin.client(&cfg).check_system_status().await;
        assert!(up.ok && up.message == "Prowlarr v1.25.0", "{up:?}");
        let bad_key = Config { url: cfg.url.clone(), key: "bad".into(), public_url: None };
        let bad = plugin.client(&bad_key).check_system_status().await;
        assert!(!bad.ok && bad.message.contains("API key"), "{bad:?}");

        let idx = plugin.check_indexers(&cfg).await;
        assert!(!idx.ok && idx.message.contains("IndexerB"), "{idx:?}");
    }

    #[tokio::test]
    async fn search_results_say_indexer_size_and_seeders() {
        let (_fake, cfg) = mock_prowlarr().await;
        let plugin = Prowlarr::default();
        let hits =
            plugin.search(&cfg, SearchQuery { q: "dune".into(), media_type: Some("movie".into()) }).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].item.subtitle.as_deref(), Some("IndexerA · 2.0 GiB · 42 seeders"));
    }

    #[tokio::test]
    async fn indexer_search_forwards_its_params_and_normalizes_releases() {
        let (fake, cfg) = mock_prowlarr().await;
        let plugin = Prowlarr::default();
        // Brokered `indexer.search` capability returns normalized candidates and forwards params.
        let res_val = plugin
            .indexer_search(
                &cfg,
                json!({
                    "query": "Dune",
                    "media_type": "movie",
                    "categories": [2040],
                    "external_ids": { "imdb": "tt1160419" },
                    "limit": 10,
                    "offset": 0
                }),
            )
            .await
            .unwrap();
        let req_line = fake.asked().iter().rev().find(|a| a.is("GET", "/api/v1/search")).unwrap().query.clone();
        assert!(req_line.contains("type=movie"), "expected type=movie in {req_line}");
        assert!(req_line.contains("categories=2040"), "expected categories=2040 in {req_line}");
        assert!(req_line.contains("limit=10"), "expected limit=10 in {req_line}");
        assert!(req_line.contains("ImdbId"), "expected ImdbId token in {req_line}");

        let parsed: IndexerSearchResponse = serde_json::from_value(res_val).unwrap();
        assert_eq!(parsed.results.len(), 2);
        assert_eq!(parsed.results[0].title, "Dune 2021 2160p");
        assert_eq!(parsed.results[0].indexer_id, 1);
        assert_eq!(parsed.results[0].protocol, "torrent");
        assert_eq!(parsed.results[0].size_bytes, 2_147_483_648);
        assert_eq!(parsed.results[0].seeders, Some(42));
        assert_eq!(parsed.results[0].leechers, Some(7));
        assert_eq!(parsed.results[0].categories, vec![2040, 2045]);
        assert_eq!(parsed.results[0].grabs, Some(310));
        // An id of 0 is none.
        assert_eq!(
            parsed.results[0].external_ids,
            BTreeMap::from([("imdb".into(), "tt1160419".into()), ("tmdb".into(), "438631".into())])
        );
        assert_eq!(parsed.results[1].grabs, None);
        assert!(parsed.results[1].external_ids.is_empty());
        assert!(parsed.results[0].magnet_url.as_deref().unwrap().starts_with("magnet:?"));
        assert_eq!(parsed.results[1].protocol, "nzb");
        assert_eq!(parsed.results[1].download_url.as_deref(), Some("http://prowlarr/dl/g2.nzb"));

        // A protocol keeps only its releases.
        let usenet = plugin.indexer_search(&cfg, json!({ "query": "Dune", "protocol": "nzb" })).await.unwrap();
        let usenet: IndexerSearchResponse = serde_json::from_value(usenet).unwrap();
        assert_eq!(usenet.results.iter().map(|r| r.protocol.as_str()).collect::<Vec<_>>(), ["nzb"]);

        // Invalid payload & unsupported capability errors.
        assert!(matches!(
            plugin.indexer_search(&cfg, json!({ "external_ids": { "isbn": "9780441172719" } })).await,
            Err(PluginError::BadRequest(_))
        ));
        assert!(matches!(plugin.indexer_search(&cfg, json!("bad")).await, Err(PluginError::BadRequest(_))));
        assert!(matches!(plugin.capability(&cfg, "unknown.cap", json!({})).await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn the_widget_and_dataset_count_indexers_by_health() {
        let (_fake, cfg) = mock_prowlarr().await;
        let plugin = Prowlarr::default();
        let FillData::Stat { value, caption, tone, .. } =
            plugin.fill(&cfg, "indexers", Default::default()).await.unwrap()
        else {
            panic!("expected stat")
        };
        assert_eq!(value, "2");
        assert_eq!(caption.as_deref(), Some("1 backed off"));
        assert_eq!(tone, Some(Tone::Warn));
        assert!(matches!(plugin.fill(&cfg, "nope", Default::default()).await, Err(PluginError::BadRequest(_))));

        let ds = plugin.dataset(&cfg, "indexers").await.unwrap();
        assert_eq!(ds.rows.len(), 3);
        assert_eq!(ds.rows[0]["status"], "healthy");
        assert_eq!(ds.rows[1]["status"], "backed_off");
        assert_eq!(ds.rows[2]["status"], "disabled");
        assert_eq!(ds.rows[1]["protocol"], "usenet");
        assert!(matches!(plugin.dataset(&cfg, "nope").await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn an_unread_indexer_status_is_a_failure_not_all_healthy() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let fake = Upstream::start(|asked| {
            if asked.is("GET", "/api/v1/indexerstatus") {
                Answer::status(500)
            } else if asked.is("GET", "/api/v1/indexer") {
                Answer::text(
                    "application/json",
                    r#"[{"id":1,"name":"IndexerA","enable":true,"protocol":"torrent","priority":25}]"#,
                )
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Prowlarr::default();
        let cfg = Config { url: fake.url().to_owned(), key: "pk".into(), public_url: None };
        assert!(plugin.fill(&cfg, "indexers", Default::default()).await.is_err());
        assert!(plugin.dataset(&cfg, "indexers").await.is_err());
        let check = plugin.check_indexers(&cfg).await;
        assert!(!check.ok, "{check:?}");
    }
}

/// Held to what a real Prowlarr answers: the cases and recorded answers in
/// `tests/upstream` (see `palantarr_corpus`;
/// `tools/record-upstream.sh prowlarr` records them again).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_prowlarr_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            key: up.secret().into(),
            public_url: Some("https://prowlarr.example".into()),
        };
        let p = Prowlarr::default();
        up.hold(async |case| palantarr_corpus::answered(&p, &c, case).await).await;
    }
}
