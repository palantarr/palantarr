//! palantarr-plugin-newznab-integration: native Newznab and Torznab indexer
//! plugin offering brokered `indexer.search` (tags `"nzb"` and `"torrent"`),
//! per-indexer live connection testing (`?t=caps`), and a Doctor health check.
//!
//! Compiles to both a native HTTP service (`plugin` feature) and a
//! `wasm32-wasip2` WebAssembly component (`wasm` feature); its RSS is read
//! with `palantarr-xml`.

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Doc, IndexerSearchRequest, IndexerSearchResponse, Item, Manifest, OfferedCapability, PluginCheck,
    SearchQuery, SearchResult, Setting, SettingKind, http,
    plugin::{self, required_text},
    runtime::{self, Plugin, PluginError},
    service,
};
use palantarr_titles::media_type;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod answers;

pub use answers::{CapsInfo, parse_caps_xml, parse_rss_xml};

const ID: &str = "newznab-integration";
const DEFAULT_USER_AGENT: &str = "palantarr-newznab-integration/0.1";

/// Native Newznab / Torznab indexer plugin.
#[derive(Clone, Default)]
pub struct Newznab {
    http: http::Client,
}

/// One configured Newznab or Torznab indexer endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexerEntry {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub categories: Vec<i64>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_protocol() -> String {
    "nzb".into()
}

fn default_true() -> bool {
    true
}

impl IndexerEntry {
    pub fn from_value(v: &Value) -> Result<Self, PluginError> {
        let name = required_text(v, "name", "indexer name")?.to_owned();
        let raw_url = required_text(v, "url", "indexer url")?;
        if !raw_url.starts_with("http://") && !raw_url.starts_with("https://") {
            return Err(PluginError::BadRequest("indexer url must start with http:// or https://".into()));
        }
        let api_key = plugin::text(v, "api_key").map(str::to_owned);
        let protocol = plugin::text(v, "protocol").unwrap_or("nzb").to_owned();
        let categories = each_category(v.get("categories")).flatten().collect();
        let enabled = v.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        Ok(Self { name, url: raw_url.trim_end_matches('/').to_owned(), api_key, protocol, categories, enabled })
    }
}

/// Each category a `categories` setting lists: its ID, or the text that
/// isn't one.
fn each_category(v: Option<&Value>) -> impl Iterator<Item = Result<i64, &str>> {
    let listed = v.and_then(Value::as_str).unwrap_or_default();
    let each = listed.split([',', ';', ' ']).filter(|p| !p.is_empty());
    each.map(|p| p.parse().ok().filter(|n| *n > 0).ok_or(p))
}

/// What `indexer`'s categories list that isn't one, which its searches
/// leave out.
fn unknown_categories(indexer: &Value) -> Vec<String> {
    let name = plugin::text(indexer, "name").unwrap_or("one with no name");
    let unknown = each_category(indexer.get("categories")).filter_map(Result::err);
    unknown.map(|c| format!("{name}: {CATEGORIES}: \"{c}\" isn't a category's ID, a number such as 2000")).collect()
}

/// Resolved runtime configuration for `newznab-integration`.
#[derive(Clone, Debug)]
pub struct Config {
    pub indexers: Vec<IndexerEntry>,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { indexers: vec![], user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        let indexers = s
            .list("indexers")
            .map(|entries| entries.iter().filter_map(|e| IndexerEntry::from_value(e).ok()).collect())
            .unwrap_or_default();
        let user_agent = s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned();
        Self { indexers, user_agent }
    }
}

/// What the setting of an indexer's categories is called.
const CATEGORIES: &str = "Default categories";

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("indexers", "Newznab / Torznab indexers", SettingKind::List)
            .describe("Configured Usenet (Newznab) and Torrent (Torznab) indexer endpoints.")
            .fields(vec![
                Setting::new("name", "Name", SettingKind::Text).required(),
                Setting::new("url", "API URL", SettingKind::Url)
                    .required()
                    .describe("Indexer API endpoint, e.g. https://indexer.example/api"),
                Setting::new("api_key", "API key", SettingKind::Secret).describe("Indexer API key (if required)"),
                Setting::new("protocol", "Protocol", SettingKind::Text)
                    .options([("nzb", "Newznab"), ("torrent", "Torznab")])
                    .default_value("nzb")
                    .describe("What the indexer speaks: Newznab for Usenet, Torznab for torrents"),
                Setting::new("categories", CATEGORIES, SettingKind::Text)
                    .describe("Optional comma-separated Newznab/Torznab category IDs, e.g. 2000,5000"),
                Setting::new("enabled", "Enabled", SettingKind::Bool).default_value(true),
            ])
            .testable(),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("HTTP User-Agent sent with indexer requests"),
    ]
}

/// The IDs Newznab searches by.
const SEARCHED_IDS: [&str; 3] =
    [palantarr_titles::scheme::IMDB, palantarr_titles::scheme::TMDB, palantarr_titles::scheme::TVDB];

/// The search `req` runs: its media type's, else the one its IDs ask for.
fn search_type(req: &IndexerSearchRequest, ids: &[(&str, &str)]) -> &'static str {
    let has = |scheme: &str| ids.iter().any(|(s, _)| *s == scheme);
    let kind = req.media_type.as_deref().and_then(palantarr_titles::media_type::search_kind);
    kind.unwrap_or(if has(palantarr_titles::scheme::TVDB) {
        "tvsearch"
    } else if has(palantarr_titles::scheme::IMDB) || has(palantarr_titles::scheme::TMDB) {
        "movie"
    } else {
        "search"
    })
}

fn build_newznab_query(
    entry: &IndexerEntry,
    req: &IndexerSearchRequest,
) -> Result<Vec<(&'static str, String)>, PluginError> {
    req.check(&SEARCHED_IDS).map_err(PluginError::BadRequest)?;
    let ids = req.ids_among(&SEARCHED_IDS);
    // The feed: a search with no terms, which every indexer answers.
    let search_t = if req.is_feed() { "search" } else { search_type(req, &ids) };
    let mut params = vec![("t", search_t.to_owned())];
    if let Some(key) = &entry.api_key {
        params.push(("apikey", key.clone()));
    }
    let trimmed_q = req.query.trim();
    if !trimmed_q.is_empty() {
        params.push(("q", trimmed_q.to_owned()));
    }
    for (scheme, id) in ids {
        match scheme {
            palantarr_titles::scheme::IMDB => params.push(("imdbid", id.trim_start_matches("tt").to_owned())),
            palantarr_titles::scheme::TMDB => params.push(("tmdbid", id.to_owned())),
            _ => params.push(("tvdbid", id.to_owned())),
        }
    }
    let cats = if !req.categories.is_empty() { &req.categories } else { &entry.categories };
    if !cats.is_empty() {
        let joined: Vec<String> = cats.iter().map(i64::to_string).collect();
        params.push(("cat", joined.join(",")));
    }
    params.extend(req.paging());
    Ok(params)
}

fn media_type_for_categories(cats: &[i64]) -> &'static str {
    for c in cats {
        match c / 1000 {
            2 => return media_type::MOVIE,
            5 => return media_type::SERIES,
            7 => return media_type::BOOK,
            3 => return media_type::MUSIC,
            _ => {}
        }
    }
    "release"
}

impl Newznab {
    async fn fetch_xml(&self, url: &str, params: &[(&str, String)], user_agent: &str) -> Result<String, PluginError> {
        let resp = self
            .http
            .get(url)
            .query_pairs(params)
            .header("user-agent", user_agent)
            .send()
            .await
            .map_err(|e| PluginError::Upstream(format!("indexer request failed: {e}")))?;
        if !resp.is_success() {
            return Err(PluginError::Upstream(format!("indexer returned HTTP {}", resp.status())));
        }
        Ok(resp.text())
    }

    pub async fn test_indexer(&self, entry: &IndexerEntry, user_agent: &str) -> CheckOutcome {
        let mut params = vec![("t", "caps".to_owned())];
        if let Some(key) = &entry.api_key {
            params.push(("apikey", key.clone()));
        }
        match self.fetch_xml(&entry.url, &params, user_agent).await {
            Ok(xml) => match parse_caps_xml(&xml) {
                Ok(caps) => {
                    let label = caps.title.as_deref().unwrap_or(&entry.name);
                    CheckOutcome::ok(format!("{label} ({}) reachable ({} categories)", entry.protocol, caps.categories))
                }
                Err(e) => CheckOutcome::failed(format!("{} caps error: {e}", entry.name)),
            },
            Err(e) => CheckOutcome::failed(format!("{} unreachable: {e}", entry.name)),
        }
    }

    pub async fn indexer_search_with(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let req = IndexerSearchRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        Ok(json!(self.indexer_search(cfg, &req).await?))
    }

    /// Every enabled indexer's releases for `req`; an error only when none answered.
    pub async fn indexer_search(
        &self,
        cfg: &Config,
        req: &IndexerSearchRequest,
    ) -> Result<IndexerSearchResponse, PluginError> {
        let active: Vec<(usize, &IndexerEntry)> = cfg
            .indexers
            .iter()
            .enumerate()
            .filter(|(_, idx)| idx.enabled)
            .filter(|(_, idx)| {
                req.protocol
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none_or(|p| idx.protocol.eq_ignore_ascii_case(p))
            })
            .collect();
        if active.is_empty() {
            return Ok(IndexerSearchResponse::default());
        }

        // Validate query parameters upfront against the first matching indexer.
        let _ = build_newznab_query(active[0].1, req)?;

        let cap = req.kept();
        let mut all_results = Vec::new();
        let mut last_err: Option<PluginError> = None;
        let mut succeeded = 0usize;

        for (i, entry) in active {
            let params = build_newznab_query(entry, req)?;
            match self.fetch_xml(&entry.url, &params, &cfg.user_agent).await {
                Ok(xml) => match parse_rss_xml(&xml, &entry.name, (i + 1) as i64, &entry.protocol) {
                    Ok(mut items) => {
                        succeeded += 1;
                        all_results.append(&mut items);
                    }
                    Err(e) => last_err = Some(e),
                },
                Err(e) => last_err = Some(e),
            }
        }

        if succeeded == 0
            && let Some(err) = last_err
        {
            return Err(err);
        }

        all_results.truncate(cap);
        Ok(IndexerSearchResponse { results: all_results })
    }

    pub async fn search_with(&self, cfg: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let needle = q.q.trim();
        if needle.is_empty() || cfg.indexers.is_empty() {
            return Ok(vec![]);
        }
        let req = IndexerSearchRequest {
            query: needle.to_owned(),
            media_type: q.media_type.clone(),
            limit: Some(30),
            ..Default::default()
        };
        Ok(self
            .indexer_search(cfg, &req)
            .await?
            .results
            .into_iter()
            .filter_map(|r| {
                let mt = media_type_for_categories(&r.categories);
                if !q.wants_media(mt) {
                    return None;
                }
                let mut parts = vec![r.indexer.clone()];
                if let Ok(size) = u64::try_from(r.size_bytes)
                    && size > 0
                {
                    parts.push(palantarr_sdk::byte_size(size));
                }
                if let Some(s) = r.seeders {
                    parts.push(format!("{s} seeders"));
                }
                let mut fields = BTreeMap::new();
                fields.insert("indexer".into(), json!(r.indexer));
                fields.insert("protocol".into(), json!(r.protocol));
                Some(SearchResult {
                    item: Item {
                        id: r.guid,
                        media_type: mt.into(),
                        title: r.title,
                        subtitle: Some(parts.join(" · ")),
                        overview: None,
                        image: None,
                        link: r.info_url,
                        available: false,
                        content_rating: None,
                        external_ids: r.external_ids,
                        fields,
                        ..Default::default()
                    },
                    in_library: false,
                })
            })
            .collect())
    }

    pub async fn check_indexers(&self, cfg: &Config) -> CheckOutcome {
        let enabled: Vec<&IndexerEntry> = cfg.indexers.iter().filter(|i| i.enabled).collect();
        if enabled.is_empty() {
            return CheckOutcome::ok("No Newznab/Torznab indexers configured");
        }
        let mut ok_count = 0usize;
        let mut failures = Vec::new();
        for entry in enabled {
            let outcome = self.test_indexer(entry, &cfg.user_agent).await;
            if outcome.ok {
                ok_count += 1;
            } else {
                failures.push(outcome.message);
            }
        }
        if failures.is_empty() {
            CheckOutcome::ok(format!("{ok_count} Newznab/Torznab indexer(s) healthy"))
        } else {
            CheckOutcome::failed(format!("{} indexer(s) failed: {}", failures.len(), failures.join("; ")))
        }
    }
}

#[async_trait]
impl Plugin for Newznab {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Indexer],
            id: ID.into(),
            name: "Newznab / Torznab".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            offers: vec![
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::INDEXER_SEARCH)
                    .tag(palantarr_sdk::protocol::NZB)
                    .tag(palantarr_sdk::protocol::TORRENT),
            ],
            settings: settings(),
            checks: vec![
                PluginCheck { id: "indexers".into(), label: "Newznab/Torznab indexers healthy".into() },
                PluginCheck::settings(),
            ],
            docs: vec![
                Doc::operating(
                    "Newznab / Torznab",
                    "Newznab / Torznab searches your instance's Usenet and torrent indexers.",
                ),
                Doc::administering(
                    "Newznab / Torznab",
                    "Native Newznab and Torznab indexer plugin offering brokered indexer.search.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        match id {
            "indexers" => Ok(self.check_indexers(&Config::now()).await),
            PluginCheck::SETTINGS => {
                let settings = runtime::settings();
                let indexers = settings.list("indexers").unwrap_or_default();
                Ok(CheckOutcome::known(&indexers.iter().flat_map(unknown_categories).collect::<Vec<_>>()))
            }
            _ => Err(PluginError::BadRequest(format!("no check {id}"))),
        }
    }

    async fn test_setting(&self, id: &str, entry: Value) -> Result<CheckOutcome, PluginError> {
        if id != "indexers" {
            return Err(PluginError::BadRequest(format!("setting {id} is not testable")));
        }
        let indexer = IndexerEntry::from_value(&entry)?;
        let unknown = unknown_categories(&entry);
        if !unknown.is_empty() {
            return Ok(CheckOutcome::known(&unknown));
        }
        Ok(self.test_indexer(&indexer, &Config::now().user_agent).await)
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.search_with(&Config::now(), q).await
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        match capability {
            service::INDEXER_SEARCH => self.indexer_search_with(&Config::now(), payload).await,
            _ => Err(PluginError::Unsupported),
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Newznab, Newznab::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use axum::{Router, extract::Query, routing::get};

    use super::*;

    #[test]
    fn manifest_validates_and_offers_indexer_search() {
        let p = Newznab::default();
        let m = p.manifest();
        assert_eq!(m.id, "newznab-integration");
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        let offer = m.offers.iter().find(|o| o.capability == "indexer.search").expect("indexer.search offer");
        assert!(offer.tags.contains(&"nzb".to_string()));
        assert!(offer.tags.contains(&"torrent".to_string()));
        assert!(p.doc_file("README.md").is_some());
    }

    #[test]
    fn an_indexer_setting_is_read_trimmed_with_its_defaults() {
        let read = |v: Value| IndexerEntry::from_value(&v);
        let geek = read(json!({ "name": " Geek ", "url": " https://geek.example/api/ " })).unwrap();
        assert_eq!(
            (geek.name.as_str(), geek.url.as_str(), geek.api_key, geek.protocol.as_str(), geek.enabled),
            ("Geek", "https://geek.example/api", None, "nzb", true)
        );
        assert!(geek.categories.is_empty());
        let full = read(json!({
            "name": "Tor", "url": "http://tor.example", "api_key": " k ", "protocol": "torrent",
            "categories": "2000, 5040;7020 x 0 -1", "enabled": false
        }))
        .unwrap();
        assert_eq!(
            (full.api_key.as_deref(), full.protocol.as_str(), full.categories, full.enabled),
            (Some("k"), "torrent", vec![2000, 5040, 7020], false)
        );
        let blank = read(json!({ "name": "i", "url": "https://i.example", "api_key": "  " })).unwrap();
        assert_eq!((blank.api_key, blank.categories), (None, vec![]));
    }

    #[test]
    fn a_category_that_isnt_an_id_is_said_by_its_indexer() {
        let said = |categories: &str| unknown_categories(&json!({ "name": "Geek", "categories": categories }));
        assert_eq!(said("2000, 5040;7020 100"), Vec::<String>::new());
        assert_eq!(said(""), Vec::<String>::new());
        let wrong = said("Movies, 5040, 0 -1");
        assert_eq!(wrong.len(), 3, "{wrong:?}");
        assert_eq!(wrong[0], "Geek: Default categories: \"Movies\" isn't a category's ID, a number such as 2000");
    }

    #[test]
    fn an_indexer_setting_without_a_name_or_a_web_url_is_refused() {
        for (entry, why) in [
            (json!({ "url": "https://i.example" }), "indexer name is required"),
            (json!({ "name": "  ", "url": "https://i.example" }), "indexer name is required"),
            (json!({ "name": 7, "url": "https://i.example" }), "indexer name is required"),
            (json!({ "name": "i" }), "indexer url is required"),
            (json!({ "name": "i", "url": " " }), "indexer url is required"),
            (json!({ "name": "i", "url": "ftp://i.example" }), "indexer url must start with http:// or https://"),
            (json!({ "name": "i", "url": "i.example" }), "indexer url must start with http:// or https://"),
        ] {
            let err = IndexerEntry::from_value(&entry).unwrap_err();
            assert!(matches!(&err, PluginError::BadRequest(m) if m == why), "{entry}: {err:?}");
        }
    }

    #[test]
    fn a_media_type_picks_its_search_and_without_one_the_ids_do() {
        let ids = |pairs: &[(&str, &str)]| pairs.iter().map(|(s, i)| ((*s).to_owned(), (*i).to_owned())).collect();
        for (media_type, given, search) in [
            (Some("movie"), vec![(palantarr_titles::scheme::TVDB, "1")], "movie"),
            (Some("anime"), vec![(palantarr_titles::scheme::IMDB, "tt1")], "tvsearch"),
            (Some("podcast"), vec![(palantarr_titles::scheme::TVDB, "1")], "tvsearch"),
            (None, vec![(palantarr_titles::scheme::IMDB, "tt1"), (palantarr_titles::scheme::TVDB, "1")], "tvsearch"),
            (None, vec![(palantarr_titles::scheme::TMDB, "1")], "movie"),
            (Some("podcast"), vec![], "search"),
            (None, vec![(palantarr_titles::scheme::ISBN, "978")], "search"),
        ] {
            let req = IndexerSearchRequest {
                media_type: media_type.map(str::to_owned),
                external_ids: ids(&given),
                ..Default::default()
            };
            assert_eq!(search_type(&req, &req.ids_among(&SEARCHED_IDS)), search, "{media_type:?} {given:?}");
        }
    }

    #[test]
    fn an_id_is_read_from_external_ids_only() {
        let entry = IndexerEntry {
            name: "i".into(),
            url: "https://i.example".into(),
            api_key: None,
            protocol: "nzb".into(),
            categories: vec![],
            enabled: true,
        };
        let req: IndexerSearchRequest =
            serde_json::from_value(json!({ "query": "Dune", "imdbId": "tt1160419", "tmdb_id": "438631" })).unwrap();
        assert_eq!(build_newznab_query(&entry, &req).unwrap(), [("t", "search".to_owned()), ("q", "Dune".to_owned())]);
    }

    #[test]
    fn an_empty_search_asks_for_the_feed_but_unusable_ids_are_refused() {
        let entry = IndexerEntry {
            name: "i".into(),
            url: "https://i.example".into(),
            api_key: None,
            protocol: "nzb".into(),
            categories: vec![2000],
            enabled: true,
        };
        let feed = IndexerSearchRequest { media_type: Some("movie".into()), ..Default::default() };
        assert_eq!(
            build_newznab_query(&entry, &feed).unwrap(),
            [("t", "search".to_owned()), ("cat", "2000".to_owned())]
        );
        let isbn_only = IndexerSearchRequest {
            external_ids: BTreeMap::from([(palantarr_titles::scheme::ISBN.into(), "9780441172719".into())]),
            ..feed
        };
        assert!(matches!(build_newznab_query(&entry, &isbn_only), Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn searches_mock_newznab_and_torznab_endpoints_and_checks_caps() {
        let app = Router::new()
            .route(
                "/nzb/api",
                get(|Query(params): Query<BTreeMap<String, String>>| async move {
                    if params.get("t").map(String::as_str) == Some("caps") {
                        return r#"<caps><server title="MockNZB"/><searching><search available="yes"/></searching><categories><category id="2000" name="Movies"/></categories></caps>"#;
                    }
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/">
  <channel>
    <item>
      <title>Dune.2021.2160p.UHD.BluRay</title>
      <guid isPermaLink="true">https://nzb.example/details/1</guid>
      <pubDate>Mon, 26 Oct 2026 12:00:00 +0000</pubDate>
      <enclosure url="https://nzb.example/getnzb/1.nzb" length="15000000000" type="application/x-nzb" />
      <newznab:attr name="category" value="2000" />
      <newznab:attr name="category" value="2045" />
      <newznab:attr name="imdb" value="1160419" />
      <newznab:attr name="grabs" value="42" />
    </item>
  </channel>
</rss>"#
                }),
            )
            .route(
                "/tor/api",
                get(|Query(params): Query<BTreeMap<String, String>>| async move {
                    if params.get("t").map(String::as_str) == Some("caps") {
                        return r#"<caps><server title="MockTor"/><searching><search available="yes"/></searching><categories><category id="5000" name="TV"/></categories></caps>"#;
                    }
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <item>
      <title><![CDATA[Dune & Part Two 1080p]]></title>
      <guid>tor-99</guid>
      <link>https://tor.example/download/99.torrent</link>
      <torznab:attr name="size" value="4200000000" />
      <torznab:attr name="seeders" value="25" />
      <torznab:attr name="peers" value="30" />
      <torznab:attr name="category" value="2040" />
      <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:abcdef" />
    </item>
  </channel>
</rss>"#
                }),
            );

        let url = palantarr_sdk::testing::serve(app).await;

        let cfg = Config {
            indexers: vec![
                IndexerEntry {
                    name: "MockNZB".into(),
                    url: format!("{url}/nzb/api"),
                    api_key: Some("secret1".into()),
                    protocol: "nzb".into(),
                    categories: vec![2000],
                    enabled: true,
                },
                IndexerEntry {
                    name: "MockTor".into(),
                    url: format!("{url}/tor/api"),
                    api_key: None,
                    protocol: "torrent".into(),
                    categories: vec![],
                    enabled: true,
                },
            ],
            user_agent: DEFAULT_USER_AGENT.into(),
        };
        let plugin = Newznab::default();

        assert!(plugin.check_indexers(&cfg).await.ok);
        assert!(plugin.test_indexer(&cfg.indexers[0], &cfg.user_agent).await.ok);

        let res = plugin
            .indexer_search_with(
                &cfg,
                json!({ "query": "Dune", "media_type": "movie", "external_ids": { "imdb": "tt1160419" } }),
            )
            .await
            .unwrap();
        let items = res["results"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["protocol"], json!("nzb"));
        assert_eq!(items[0]["external_ids"]["imdb"], json!("tt1160419"));
        assert_eq!(items[0]["grabs"], json!(42));
        assert_eq!(items[1]["protocol"], json!("torrent"));
        assert_eq!(items[1]["title"], json!("Dune & Part Two 1080p"));
        assert_eq!(items[1]["seeders"], json!(25));
        assert_eq!(items[1]["leechers"], json!(5));
        assert_eq!(items[1]["magnet_url"], json!("magnet:?xt=urn:btih:abcdef"));
    }
}
