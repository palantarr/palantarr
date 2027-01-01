//! palantarr-plugin-seerr-integration: bridges palantarr to Seerr
//! (Overseerr / Jellyseerr) for movie & TV discovery search, forwarding
//! requests, and Home widgets showing pending and recent Seerr requests.

use palantarr_sdk::integration::{Configured, Datasets, Integration, Requests, Views, Watching};
use palantarr_titles::media_type::{MOVIE, SERIES};
use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    CheckOutcome, Dataset, DatasetRows, DiscoverItem, DiscoverList, DiscoverRequest, Discovered, Doc, Field, FieldKind,
    Fill, FillContent, FillContext, FillData, Item, ItemRef, ItemStatus, ListItem, Manifest, MediaType,
    OfferedCapability, PluginCheck, PluginReport, RequestOutcome, RequestStatus, SearchQuery, SearchResult, Setting,
    SettingKind, Tone, http,
    runtime::{self, PluginError},
    service,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Seerr {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Seerr URL", SettingKind::Url)
            .example("http://seerr:5055")
            .required()
            .describe("Seerr (or Overseerr / Jellyseerr) as the plugin reaches it, e.g. http://seerr:5055"),
        Setting::new("apiKey", "API key", SettingKind::Secret).required().describe("Seerr: Settings, General, API Key"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://seerr.example")
            .describe("Seerr as your browser reaches it"),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("apiKey")
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    version: String,
}

#[derive(Deserialize)]
struct RequestCount {
    #[serde(default)]
    pending: i64,
    #[serde(default)]
    approved: i64,
    #[serde(default)]
    available: i64,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchHit {
    id: i64,
    #[serde(default)]
    media_type: String,
    title: Option<String>,
    name: Option<String>,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    vote_average: Option<f64>,
    media_info: Option<MediaInfo>,
}

#[derive(Deserialize)]
struct MediaInfo {
    #[serde(default)]
    status: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaRequest {
    id: i64,
    #[serde(default)]
    status: i32,
    #[serde(rename = "type", default)]
    media_type: String,
    media: Option<RequestMedia>,
    requested_by: Option<RequestUser>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestMedia {
    #[serde(default)]
    tmdb_id: i64,
    #[serde(default)]
    status: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestUser {
    display_name: Option<String>,
    email: Option<String>,
}

fn map_media_status(status: i32) -> RequestStatus {
    // Seerr MediaStatus: 2=PENDING, 3=PROCESSING, 4=PARTIALLY_AVAILABLE, 5=AVAILABLE
    match status {
        4 | 5 => RequestStatus::Available,
        2 | 3 => RequestStatus::Approved,
        _ => RequestStatus::Requested,
    }
}

fn map_request_status_label(status: i32) -> &'static str {
    // Seerr MediaRequestStatus: 1=PENDING, 2=APPROVED, 3=DECLINED
    match status {
        1 => "Pending",
        2 => "Approved",
        3 => "Declined",
        _ => "Unknown",
    }
}

fn to_search_result(hit: &SearchHit, public_url: Option<&str>) -> Option<SearchResult> {
    let mt = match hit.media_type.as_str() {
        "movie" => MOVIE,
        "tv" => SERIES,
        _ => return None,
    };
    let title = hit.title.as_deref().or(hit.name.as_deref())?.to_owned();
    let date = hit.release_date.as_deref().or(hit.first_air_date.as_deref());
    let year = date.and_then(palantarr_sdk::year_of);
    let available = hit.media_info.as_ref().is_some_and(|m| m.status >= 4);
    let in_library = hit.media_info.as_ref().is_some_and(|m| m.status >= 2);
    let mut fields = BTreeMap::new();
    if let Some(y) = year {
        fields.insert("year".into(), json!(y));
    }
    if let Some(r) = hit.vote_average.filter(|r| *r > 0.0) {
        fields.insert("rating".into(), json!(palantarr_sdk::rounded(r, 1)));
    }
    let seerr_path = if mt == MOVIE { "movie" } else { "tv" };
    Some(SearchResult {
        item: Item {
            id: hit.id.to_string(),
            media_type: mt.into(),
            title,
            subtitle: year.map(|y| y.to_string()),
            overview: hit.overview.clone().filter(|o| !o.is_empty()),
            link: public_url.map(|u| format!("{u}/{seerr_path}/{}", hit.id)),
            available,
            content_rating: None,
            fields,
            external_ids: BTreeMap::from([(palantarr_titles::scheme::TMDB.into(), hit.id.to_string())]),
            ..Default::default()
        },
        in_library,
    })
}

fn to_discover_item(
    hit: &SearchHit,
    default_mt: Option<&'static str>,
    public_url: Option<&str>,
) -> Option<DiscoverItem> {
    let mt = match hit.media_type.as_str() {
        "movie" => MOVIE,
        "tv" => SERIES,
        "" => default_mt?,
        _ => return None,
    };
    let title = hit.title.as_deref().or(hit.name.as_deref()).map(str::trim).filter(|s| !s.is_empty())?.to_owned();
    let date = hit.release_date.as_deref().or(hit.first_air_date.as_deref());
    let year = date.and_then(palantarr_sdk::year_of);
    let seerr_path = if mt == MOVIE { "movie" } else { "tv" };
    Some(DiscoverItem {
        id: hit.id.to_string(),
        media_type: mt.into(),
        title,
        subtitle: year.map(|y| y.to_string()),
        year,
        overview: hit.overview.as_deref().map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned),
        external_ids: BTreeMap::from([(palantarr_titles::scheme::TMDB.into(), hit.id.to_string())]),
        in_library: hit.media_info.as_ref().is_some_and(|m| m.status >= 4),
        link: public_url.map(|u| format!("{u}/{seerr_path}/{}", hit.id)),
        // TMDB's poster and rating are TMDB's to give, by its id.
        image: None,
        content_rating: None,
    })
}

fn read<T: DeserializeOwned>(res: http::Response) -> Result<T, PluginError> {
    res.error_for_status()
        .map_err(PluginError::upstream)?
        .json()
        .map_err(|e| PluginError::Upstream(format!("unexpected response: {e}")))
}

impl Seerr {
    async fn get<T: DeserializeOwned>(
        &self,
        c: &Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError> {
        read(self.asked(c, path, query).await?)
    }

    async fn asked(&self, c: &Config, path: &str, query: &[(&str, String)]) -> Result<http::Response, PluginError> {
        let asked = self.http.get(format!("{}/api/v1/{path}", c.url)).header("X-Api-Key", &c.key).query_pairs(query);
        asked.send().await.map_err(PluginError::upstream)
    }

    /// One of Seerr's discover pages, as items: each of `media_type`, or of
    /// its own when `None`.
    async fn discover_page(
        &self,
        c: &Config,
        path: &str,
        media_type: Option<&'static str>,
    ) -> Result<Vec<DiscoverItem>, PluginError> {
        let page = self.get::<Page<SearchHit>>(c, path, &[("page", "1".into())]).await?;
        Ok(page.results.iter().filter_map(|h| to_discover_item(h, media_type, c.public_url.as_deref())).collect())
    }

    /// Seerr's trending titles of the media types asked, films and series
    /// together as Seerr ranks them.
    async fn trending(
        &self,
        c: &Config,
        req: &DiscoverRequest,
        limit: usize,
    ) -> Result<Option<DiscoverList>, PluginError> {
        let found = self.discover_page(c, "discover/trending", None).await?;
        let items = found.into_iter().filter(|i| req.wants_media(&i.media_type)).take(limit).collect();
        Ok(Some(DiscoverList { id: "trending".into(), label: "Trending".into(), items }))
    }

    /// Seerr's popular films and series, of those asked, taken in turn: one
    /// page alone when the other fails (the other added to `without`), the
    /// first error when both do.
    async fn popular(
        &self,
        c: &Config,
        req: &DiscoverRequest,
        limit: usize,
        without: &mut Vec<String>,
    ) -> Result<Option<DiscoverList>, PluginError> {
        let movies = if req.wants_media(MOVIE) {
            Some(self.discover_page(c, "discover/movies", Some(MOVIE)).await)
        } else {
            None
        };
        let shows =
            if req.wants_media(SERIES) { Some(self.discover_page(c, "discover/tv", Some(SERIES)).await) } else { None };
        let mut read = |what, page: Option<Result<Vec<DiscoverItem>, PluginError>>| match page {
            Some(Err(e)) => {
                without.push(format!("{what}: {e}"));
                vec![]
            }
            page => page.and_then(Result::ok).unwrap_or_default(),
        };
        let items = match (movies, shows) {
            (None, None) => return Ok(None),
            (Some(Err(e)), None | Some(Err(_))) | (None, Some(Err(e))) => return Err(e),
            (movies, shows) => alternate(read("popular films", movies), read("popular series", shows), limit),
        };
        Ok(Some(DiscoverList { id: "popular".into(), label: "Popular".into(), items }))
    }

    /// Seerr's upcoming films, when films are asked: it has no upcoming
    /// series.
    async fn upcoming(
        &self,
        c: &Config,
        req: &DiscoverRequest,
        limit: usize,
    ) -> Result<Option<DiscoverList>, PluginError> {
        if !req.wants_media(MOVIE) {
            return Ok(None);
        }
        let found = self.discover_page(c, "discover/movies/upcoming", Some(MOVIE)).await?;
        let items = found.into_iter().take(limit).collect();
        Ok(Some(DiscoverList { id: "upcoming".into(), label: "Upcoming".into(), items }))
    }
}

#[async_trait]
impl Watching for Seerr {
    async fn discover(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        let limit = req.limit_or(20, 50);
        let mut reads = Vec::new();
        let mut without = Vec::new();
        for list_id in req.lists(&["trending", "popular", "upcoming"], &[MOVIE, SERIES]) {
            let read = match list_id {
                "trending" => self.trending(c, &req, limit).await,
                "popular" => self.popular(c, &req, limit, &mut without).await,
                "upcoming" => self.upcoming(c, &req, limit).await,
                _ => Ok(None),
            };
            reads.extend(read.transpose().map(|read| (list_id, read)));
        }
        // Failed only when nothing was read: else the lists that were, and
        // what it answers without.
        let mut found = Discovered::read(reads)?;
        found.failures.extend(without);
        Ok(json!(found))
    }
}

#[async_trait]
impl Datasets for Seerr {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "requests" {
            return Err(PluginError::Unsupported);
        }
        let page: Page<MediaRequest> =
            self.get(c, "request", &[("take", "200".into()), ("sort", "added".into())]).await?;
        let rows = page
            .results
            .into_iter()
            .map(|r| {
                let mt = if r.media_type == "tv" { SERIES } else { MOVIE };
                let req_status = map_request_status_label(r.status);
                let media_status = match r.media.as_ref().map_or(0, |m| m.status) {
                    5 => "Available",
                    4 => "Partially available",
                    3 => "Processing",
                    2 => "Pending",
                    _ => "Unknown",
                };
                let who = r
                    .requested_by
                    .and_then(|u| u.display_name.or(u.email))
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Unknown".into());
                let tmdb = r.media.map_or(0, |m| m.tmdb_id);
                BTreeMap::from([
                    ("media_type".into(), json!(mt)),
                    ("request_status".into(), json!(req_status)),
                    ("media_status".into(), json!(media_status)),
                    ("requested_by".into(), json!(who)),
                    ("tmdb_id".into(), json!(tmdb)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for Seerr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let tmdb_id: i64 =
            r.item_id.parse().map_err(|_| PluginError::BadRequest(format!("{} is not a TMDB id", r.item_id)))?;
        let payload = match r.media_type.as_str() {
            MOVIE => json!({ "mediaType": "movie", "mediaId": tmdb_id }),
            SERIES => json!({ "mediaType": "tv", "mediaId": tmdb_id, "seasons": "all" }),
            other => return Err(PluginError::BadRequest(format!("Seerr handles movies and series, not {other}"))),
        };
        let resp = self
            .http
            .post(format!("{}/api/v1/request", c.url))
            .header("X-Api-Key", &c.key)
            .json(&payload)
            .map_err(PluginError::upstream)?
            .send()
            .await
            .map_err(PluginError::upstream)?;
        if resp.status() == 409 {
            return Ok(RequestOutcome {
                status: RequestStatus::Approved,
                message: Some("Already requested in Seerr".into()),
            });
        }
        resp.error_for_status().map_err(PluginError::upstream)?;
        Ok(RequestOutcome { status: RequestStatus::Requested, message: Some("Sent to Seerr".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let page: Page<MediaRequest> =
            self.get(c, "request", &[("take", "100".into()), ("sort", "added".into())]).await?;
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let want_type = match item.media_type.as_str() {
                    MOVIE => "movie",
                    SERIES => "tv",
                    _ => return None,
                };
                let tmdb: i64 = item.item_id.parse().ok()?;
                let req = page
                    .results
                    .iter()
                    .find(|r| r.media_type == want_type && r.media.as_ref().is_some_and(|m| m.tmdb_id == tmdb))?;
                let status = if req.status == 3 {
                    RequestStatus::Declined
                } else {
                    map_media_status(req.media.as_ref().map_or(0, |m| m.status))
                };
                Some(ItemStatus { status, item, ..Default::default() })
            })
            .collect())
    }
}

#[async_trait]
impl Views for Seerr {
    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let page: Page<SearchHit> = self.get(c, "search", &[("query", q.q.clone())]).await?;
        Ok(page
            .results
            .iter()
            .filter_map(|h| to_search_result(h, c.public_url.as_deref()))
            .filter(|r| q.wants_media(&r.item.media_type))
            .collect())
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let kind = match media_type {
            MOVIE => "movie",
            SERIES => "tv",
            _ => return Ok(None),
        };
        let Ok(id) = id.parse::<u64>() else { return Ok(None) };
        let res = self.asked(c, &format!("{kind}/{id}"), &[]).await?;
        if res.status() == 404 {
            return Ok(None);
        }
        // It doesn't say again which of the two it is.
        let hit = SearchHit { media_type: kind.into(), ..read(res)? };
        Ok(to_search_result(&hit, c.public_url.as_deref()).map(|r| r.item))
    }

    async fn fill(&self, c: &Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        match id {
            "counts" => {
                let cnt: RequestCount = self.get(c, "request/count", &[]).await?;
                Ok(FillData::Stat {
                    value: cnt.pending.to_string(),
                    caption: Some(format!(
                        "{} pending · {} approved · {} available",
                        cnt.pending, cnt.approved, cnt.available
                    )),
                    tone: Some(if cnt.pending > 0 { Tone::Warn } else { Tone::Ok }),
                    link: c.public_url.as_ref().map(|u| format!("{u}/requests")),
                })
            }
            "recent" => {
                let page: Page<MediaRequest> =
                    self.get(c, "request", &[("take", "7".into()), ("sort", "added".into())]).await?;
                let items = page
                    .results
                    .iter()
                    .map(|r| {
                        let tmdb = r.media.as_ref().map(|m| m.tmdb_id).unwrap_or(0);
                        let kind = if r.media_type == "tv" { "Series" } else { "Movie" };
                        let status = map_request_status_label(r.status);
                        let who =
                            r.requested_by.as_ref().and_then(|u| u.display_name.clone().or_else(|| u.email.clone()));
                        let subtitle = match who {
                            Some(w) => format!("{status} · {w}"),
                            None => status.into(),
                        };
                        ListItem {
                            title: format!("{kind} #{tmdb} (request #{})", r.id),
                            subtitle: Some(subtitle),
                            image: None,
                            link: c.public_url.as_ref().map(|u| format!("{u}/{}/{tmdb}", r.media_type)),
                            at: None,
                            item: None,
                        }
                    })
                    .collect();
                Ok(FillData::List { items })
            }
            _ => Err(PluginError::BadRequest(format!("no fill {id}"))),
        }
    }
}

/// `a` and `b` taken in turn, `a` first, until there are `limit` or both
/// run out.
fn alternate<T>(a: Vec<T>, b: Vec<T>, limit: usize) -> Vec<T> {
    let mut combined = Vec::with_capacity(limit);
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    while combined.len() < limit {
        let mut pushed = false;
        if let Some(x) = a.next() {
            combined.push(x);
            pushed = true;
            if combined.len() >= limit {
                break;
            }
        }
        if let Some(y) = b.next() {
            combined.push(y);
            pushed = true;
        }
        if !pushed {
            break;
        }
    }
    combined
}

impl Configured for Seerr {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Integration for Seerr {
    fn manifest(&self) -> Manifest {
        Manifest {
            upstream: Some(palantarr_sdk::Upstream::Local),
            uses: vec![palantarr_sdk::uses::Use::Requests],
            id: "seerr-integration".into(),
            name: "Seerr".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![
                palantarr_titles::table::logged(MediaType::new(MOVIE, "Movies").icon(palantarr_sdk::icon::FILM)),
                MediaType::new(SERIES, "Series").icon(palantarr_sdk::icon::TV),
            ],
            offers: vec![
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::REQUEST),
                OfferedCapability::new(service::LOOKUP),
                OfferedCapability::new(service::DISCOVER).media_type(MOVIE).media_type(SERIES),
            ],
            fills: vec![
                Fill::stat("counts", "Seerr requests", 32),
                Fill {
                    id: "recent".into(),
                    slot: "home.widget".into(),
                    label: "Recent Seerr requests".into(),
                    order: 33,
                    content: FillContent::List,
                    needs: Some("browse".into()),
                    size: Some(palantarr_sdk::WidgetSize::new(6, 4).min(3, 2)),
                    ..Default::default()
                },
            ],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Seerr reachable".into() }],
            datasets: vec![Dataset {
                id: "requests".into(),
                label: "Seerr requests".into(),
                description: Some("Recent Seerr media requests with status, media state and requester.".into()),
                fields: vec![
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::new("request_status", "Request status", FieldKind::Enum),
                    Field::new("media_status", "Media status", FieldKind::Enum),
                    Field::new("requested_by", "Requested by", FieldKind::Text),
                    Field::new("tmdb_id", "TMDB ID", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "seerr-requests-by-status".into(),
                    name: "Seerr requests by status".into(),
                    description: Some("Pending, approved and declined requests in Seerr.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Requests",
                            "source": "dataset:seerr-integration:requests",
                            "metric": { "kind": "count" },
                            "group_by": "request_status",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "seerr-requests-by-user".into(),
                    name: "Seerr requests by user".into(),
                    description: Some("Who has submitted the most media requests in Seerr.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Requests",
                            "source": "dataset:seerr-integration:requests",
                            "metric": { "kind": "count" },
                            "group_by": "requested_by",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Seerr", "Seerr connects palantarr to your Seerr for movies and series."),
                Doc::administering("Seerr", "Search, request forwarding and status widgets from Seerr."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let req = self.http.get(format!("{}/api/v1/status", c.url)).header("X-Api-Key", &c.key);
        match http::probe(req, "Seerr", Some("API key")).await {
            Err(failed) => failed,
            Ok(r) => match r.json::<Status>() {
                Ok(s) if !s.version.is_empty() => CheckOutcome::ok(format!("Seerr v{}", s.version)),
                Ok(_) => CheckOutcome::ok("Connected"),
                Err(e) => CheckOutcome::failed(format!("unexpected status response: {e}")),
            },
        }
    }
}

palantarr_sdk::lacks!(Seerr: Artwork, Assets, Arrivals, Jobs, Brokered);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Seerr>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_seerr_answers() {
        let up = Upstream::start(DIR).await;
        let c =
            Config { url: up.url().into(), key: up.secret().into(), public_url: Some("https://seerr.example".into()) };
        let s = Seerr::default();
        up.hold(async |case| palantarr_corpus::answered(&s, &c, case).await).await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn maps_seerr_search_hit_and_statuses() {
        let hit: SearchHit = serde_json::from_value(json!({
            "id": 603,
            "mediaType": "movie",
            "title": "The Matrix",
            "releaseDate": "1999-03-31",
            "overview": "Simulated reality.",
            "posterPath": "/matrix.jpg",
            "voteAverage": 8.21,
            "mediaInfo": {"status": 5}
        }))
        .unwrap();
        let res = to_search_result(&hit, Some("https://seerr.example")).unwrap();
        assert!(res.in_library && res.item.available);
        assert_eq!(res.item.subtitle.as_deref(), Some("1999"));
        assert_eq!(res.item.link.as_deref(), Some("https://seerr.example/movie/603"));
        assert_eq!(res.item.image, None, "TMDB's poster is TMDB's to give, by its id");
        assert_eq!(map_media_status(5), RequestStatus::Available);
        assert_eq!(map_media_status(3), RequestStatus::Approved);
        assert_eq!(map_media_status(1), RequestStatus::Requested);
        assert_eq!(map_request_status_label(1), "Pending");
        assert_eq!(map_request_status_label(2), "Approved");
        assert_eq!(map_request_status_label(3), "Declined");
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let s = Seerr::default();
        let m = s.manifest();
        assert!(m.problems().is_empty());
        let discover = m.offers.iter().find(|o| o.capability == "discover").unwrap();
        assert_eq!(discover.media_types, vec!["movie", "series"]);
        assert!(s.doc_file("README.md").is_some());
        assert!(s.doc_file("nope.md").is_none());
    }

    /// A Seerr with requests in each state, search results and discover
    /// lists; and the config that reaches it.
    async fn mock_seerr() -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("x-api-key") != Some("sk") {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/status") {
                Answer::json(json!({"version":"2.3.0"}))
            } else if asked.is("GET", "/api/v1/request/count") {
                Answer::json(json!({"pending":2,"approved":4,"available":9}))
            } else if asked.is("POST", "/api/v1/request") {
                if asked.text().contains("999") {
                    Answer::status(409)
                } else {
                    Answer::json(json!({"id":1})).with_status(201)
                }
            } else if asked.is("GET", "/api/v1/request") {
                Answer::json(json!({"results":[
                    {"id":10,"status":2,"type":"movie","media":{"tmdbId":603,"status":5},"requestedBy":{"displayName":"Ada"}},
                    {"id":11,"status":3,"type":"tv","media":{"tmdbId":100,"status":1},"requestedBy":{"email":"bob@example.com"}}
                ]}))
            } else if asked.is("GET", "/api/v1/movie/603") {
                Answer::json(json!({"id":603,"title":"The Matrix","releaseDate":"1999-03-31"}))
            } else if asked.is("GET", "/api/v1/tv/1396") {
                Answer::json(json!({"id":1396,"name":"Breaking Bad","firstAirDate":"2008-01-20"}))
            } else if asked.is("GET", "/api/v1/search") {
                Answer::json(json!({"results":[
                    {"id":603,"mediaType":"movie","title":"The Matrix","releaseDate":"1999-03-31"},
                    {"id":7,"mediaType":"person","name":"Keanu"}
                ]}))
            } else if asked.is("GET", "/api/v1/discover/trending") {
                Answer::json(json!({"results":[
                    {"id":603,"mediaType":"movie","title":"The Matrix","releaseDate":"1999-03-31","posterPath":"/m.jpg","mediaInfo":{"status":5}},
                    {"id":1396,"mediaType":"tv","name":"Breaking Bad","firstAirDate":"2008-01-20","mediaInfo":{"status":2}},
                    {"id":7,"mediaType":"person","name":"Keanu"}
                ]}))
            } else if asked.is("GET", "/api/v1/discover/movies/upcoming") {
                Answer::json(json!({"results":[
                    {"id":999,"title":"Future Film","releaseDate":"2027-06-15","overview":"Coming soon."}
                ]}))
            } else if asked.is("GET", "/api/v1/discover/movies") {
                Answer::json(json!({"results":[
                    {"id":438631,"title":"Dune","releaseDate":"2021-10-22","mediaInfo":{"status":4}}
                ]}))
            } else if asked.is("GET", "/api/v1/discover/tv") {
                Answer::json(json!({"results":[
                    {"id":95396,"name":"Severance","firstAirDate":"2022-02-18"}
                ]}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let cfg =
            Config { url: up.url().to_owned(), key: "sk".into(), public_url: Some("https://seerr.example".into()) };
        (up, cfg)
    }

    #[tokio::test]
    async fn the_check_search_and_requests_answer_as_seerr_does() {
        let (_up, cfg) = mock_seerr().await;
        let plugin = Seerr::default();
        let ok = plugin.check_upstream(&cfg).await;
        assert!(ok.ok && ok.message == "Seerr v2.3.0", "{ok:?}");
        assert!(!plugin.check_upstream(&Config { url: cfg.url.clone(), key: "no".into(), public_url: None }).await.ok);

        let hits = plugin.search(&cfg, SearchQuery::new("matrix")).await.unwrap();
        assert_eq!(hits.len(), 1);

        // What a request of one is checked by is what was shown.
        assert!(plugin.manifest().offers(service::LOOKUP));
        assert_eq!(plugin.item(&cfg, MOVIE, "603").await.unwrap().as_ref(), Some(&hits[0].item));
        assert_eq!(plugin.item(&cfg, SERIES, "1396").await.unwrap().unwrap().title, "Breaking Bad");
        assert_eq!(plugin.item(&cfg, MOVIE, "1").await.unwrap(), None);
        for (media_type, id) in [("book", "603"), (MOVIE, "../status")] {
            assert_eq!(plugin.item(&cfg, media_type, id).await.unwrap(), None);
        }

        let r_ok = plugin.request(&cfg, ItemRef::new("movie", "603")).await.unwrap();
        assert_eq!(r_ok.status, RequestStatus::Requested);
        let r_dup = plugin.request(&cfg, ItemRef::new("series", "999")).await.unwrap();
        assert_eq!(r_dup.status, RequestStatus::Approved);
        assert!(matches!(plugin.request(&cfg, ItemRef::new("book", "1")).await, Err(PluginError::BadRequest(_))));
        assert!(matches!(plugin.request(&cfg, ItemRef::new("movie", "abc")).await, Err(PluginError::BadRequest(_))));

        let statuses = plugin
            .request_status(&cfg, vec![ItemRef::new("movie", "603"), ItemRef::new("series", "100")])
            .await
            .unwrap();
        assert_eq!(statuses.len(), 2);
        assert_eq!(statuses[0].status, RequestStatus::Available);
        assert_eq!(statuses[1].status, RequestStatus::Declined);
    }

    #[tokio::test]
    async fn the_widgets_and_dataset_count_the_requests() {
        let (_up, cfg) = mock_seerr().await;
        let plugin = Seerr::default();
        let FillData::Stat { value, tone, .. } = plugin.fill(&cfg, "counts", Default::default()).await.unwrap() else {
            panic!()
        };
        assert_eq!(value, "2");
        assert_eq!(tone, Some(Tone::Warn));

        let FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap() else { panic!() };
        assert_eq!(items.len(), 2);
        assert!(items[0].subtitle.as_deref().unwrap().contains("Ada"));
        assert!(matches!(plugin.fill(&cfg, "bad", Default::default()).await, Err(PluginError::BadRequest(_))));

        let ds = plugin.dataset(&cfg, "requests").await.unwrap();
        assert_eq!(ds.rows.len(), 2);
        assert_eq!(ds.rows[0]["requested_by"], "Ada");
        assert_eq!(ds.rows[0]["media_status"], "Available");
        assert_eq!(ds.rows[1]["request_status"], "Declined");
        assert!(matches!(plugin.dataset(&cfg, "bad").await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn discover_lists_trending_popular_and_upcoming() {
        let (_up, cfg) = mock_seerr().await;
        let plugin = Seerr::default();
        // Brokered `discover` capability: all lists, filtered by list/media_type/limit, validation.
        let disc_all = plugin.discover(&cfg, json!({})).await.unwrap();
        let lists = disc_all["lists"].as_array().unwrap();
        assert_eq!(lists.len(), 3);
        assert_eq!(lists[0]["id"], "trending");
        assert_eq!(lists[0]["items"].as_array().unwrap().len(), 2);
        assert_eq!(lists[0]["items"][0]["in_library"], true);
        assert_eq!(lists[0]["items"][0]["external_ids"]["tmdb"], "603");
        assert_eq!(lists[0]["items"][1]["in_library"], false);
        assert_eq!(lists[1]["id"], "popular");
        assert_eq!(lists[1]["items"].as_array().unwrap().len(), 2);
        assert_eq!(lists[1]["items"][0]["media_type"], "movie");
        assert_eq!(lists[1]["items"][1]["media_type"], "series");
        assert_eq!(lists[2]["id"], "upcoming");
        assert_eq!(lists[2]["items"][0]["year"], 2027);
    }

    #[tokio::test]
    async fn discover_narrows_to_the_list_and_media_type_asked() {
        let (_up, cfg) = mock_seerr().await;
        let plugin = Seerr::default();
        let only_series =
            plugin.discover(&cfg, json!({"list": "trending", "media_type": "series", "limit": 5})).await.unwrap();
        assert_eq!(only_series["lists"].as_array().unwrap().len(), 1);
        assert_eq!(only_series["lists"][0]["items"].as_array().unwrap().len(), 1);
        assert_eq!(only_series["lists"][0]["items"][0]["title"], "Breaking Bad");

        let unsupported_list = plugin.discover(&cfg, json!({"list": "recent"})).await.unwrap();
        assert!(unsupported_list["lists"].as_array().unwrap().is_empty());

        let unsupported_mt = plugin.discover(&cfg, json!({"media_type": "book"})).await.unwrap();
        assert!(unsupported_mt["lists"].as_array().unwrap().is_empty());

        assert!(matches!(plugin.discover(&cfg, json!({"list": "bogus"})).await, Err(PluginError::BadRequest(_))));
    }

    /// A Seerr whose discover pages under each of `failing` answer 500 and
    /// the rest 503 when `down`, else two titles each; and the config.
    async fn discovering(failing: &'static [&'static str], down: bool) -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(move |asked| {
            let page = asked.path.trim_start_matches("/api/v1/discover/");
            if failing.contains(&page) {
                return Answer::status(500);
            }
            if down {
                return Answer::status(503);
            }
            let (a, b) = match page {
                "trending" => {
                    (json!({"id":1,"mediaType":"movie","title":"T1"}), json!({"id":2,"mediaType":"tv","name":"T2"}))
                }
                "movies" => (json!({"id":3,"title":"M1"}), json!({"id":4,"title":"M2"})),
                "tv" => (json!({"id":5,"name":"S1"}), json!({"id":6,"name":"S2"})),
                "movies/upcoming" => (json!({"id":7,"title":"U1"}), json!({"id":8,"title":"U2"})),
                _ => return Answer::status(404),
            };
            Answer::json(json!({ "results": [a, b] }))
        })
        .await;
        let cfg = Config { url: up.url().to_owned(), key: "sk".into(), public_url: None };
        (up, cfg)
    }

    /// Each list's id and its titles, in order.
    fn titles(discovered: &Value) -> Vec<(String, Vec<String>)> {
        let lists = discovered["lists"].as_array().expect("its lists");
        lists
            .iter()
            .map(|l| {
                let items = l["items"].as_array().expect("its items");
                (
                    l["id"].as_str().expect("its id").to_owned(),
                    items.iter().map(|i| i["title"].as_str().expect("its title").into()).collect(),
                )
            })
            .collect()
    }

    /// The discover pages `up` was asked for, in order.
    fn pages(up: &palantarr_sdk::testing::Upstream) -> Vec<String> {
        up.asked().into_iter().map(|a| a.path.trim_start_matches("/api/v1/discover/").to_owned()).collect()
    }

    fn list(id: &str, titles: &[&str]) -> (String, Vec<String>) {
        (id.into(), titles.iter().map(|&t| t.into()).collect())
    }

    #[tokio::test]
    async fn discover_reads_each_list_to_the_limit_popular_alternating() {
        let (up, cfg) = discovering(&[], false).await;
        let found = Seerr::default().discover(&cfg, json!({"limit": 1})).await.unwrap();
        assert_eq!(titles(&found), [list("trending", &["T1"]), list("popular", &["M1"]), list("upcoming", &["U1"])]);
        let found = Seerr::default().discover(&cfg, json!({"limit": 3})).await.unwrap();
        assert_eq!(
            titles(&found),
            [list("trending", &["T1", "T2"]), list("popular", &["M1", "S1", "M2"]), list("upcoming", &["U1", "U2"])]
        );
        assert_eq!(pages(&up)[..4], ["trending", "movies", "tv", "movies/upcoming"]);
    }

    #[tokio::test]
    async fn discover_reads_only_the_pages_of_the_media_type_asked() {
        let (up, cfg) = discovering(&[], false).await;
        let films = Seerr::default().discover(&cfg, json!({"media_type": "movie"})).await.unwrap();
        assert_eq!(
            titles(&films),
            [list("trending", &["T1"]), list("popular", &["M1", "M2"]), list("upcoming", &["U1", "U2"])]
        );
        assert_eq!(pages(&up), ["trending", "movies", "movies/upcoming"]);

        let (up, cfg) = discovering(&[], false).await;
        let series = Seerr::default().discover(&cfg, json!({"media_type": "series"})).await.unwrap();
        assert_eq!(titles(&series), [list("trending", &["T2"]), list("popular", &["S1", "S2"])], "no upcoming series");
        assert_eq!(pages(&up), ["trending", "tv"]);

        let (up, cfg) = discovering(&[], false).await;
        let none = Seerr::default().discover(&cfg, json!({"list": "upcoming", "media_type": "series"})).await.unwrap();
        assert_eq!(titles(&none), []);
        assert!(pages(&up).is_empty(), "nothing to ask Seerr");
    }

    #[tokio::test]
    async fn discover_answers_with_what_it_read_when_pages_fail() {
        let (_up, cfg) = discovering(&["movies"], false).await;
        let found = Seerr::default().discover(&cfg, json!({})).await.unwrap();
        assert_eq!(
            titles(&found),
            [list("trending", &["T1", "T2"]), list("popular", &["S1", "S2"]), list("upcoming", &["U1", "U2"])],
            "popular is the series alone"
        );

        let (_up, cfg) = discovering(&["trending", "tv"], false).await;
        let found = Seerr::default().discover(&cfg, json!({"media_type": "series"})).await;
        assert!(matches!(found, Err(PluginError::Upstream(_))), "{found:?}");

        let (_up, cfg) = discovering(&["trending", "movies"], false).await;
        let found = Seerr::default().discover(&cfg, json!({"media_type": "movie"})).await.unwrap();
        assert_eq!(titles(&found), [list("upcoming", &["U1", "U2"])]);
    }

    /// The answer's failures, as given.
    fn failures(discovered: &Value) -> Vec<String> {
        serde_json::from_value::<Discovered>(discovered.clone()).expect("a discover answer").failures
    }

    #[tokio::test]
    async fn discover_says_which_list_or_page_it_answers_without() {
        let (_up, cfg) = discovering(&["trending", "movies"], false).await;
        let found = Seerr::default().discover(&cfg, json!({})).await.expect("the lists read");
        assert_eq!(titles(&found), [list("popular", &["S1", "S2"]), list("upcoming", &["U1", "U2"])]);
        let failed = failures(&found);
        assert_eq!(failed.len(), 2, "{failed:?}");
        assert!(failed[0].starts_with("trending: ") && failed[0].contains("500"), "the list: {failed:?}");
        assert!(failed[1].starts_with("popular films: "), "the page: {failed:?}");

        // Nothing failing, no failures; everything failing is the answer's
        // error.
        let (_up, cfg) = discovering(&[], false).await;
        assert_eq!(failures(&Seerr::default().discover(&cfg, json!({})).await.unwrap()), Vec::<String>::new());
        let (_up, cfg) = discovering(&[], true).await;
        assert!(Seerr::default().discover(&cfg, json!({})).await.is_err());
    }

    #[tokio::test]
    async fn discover_fails_with_the_first_error_when_every_page_does() {
        let (_up, cfg) = discovering(&["trending"], true).await;
        match Seerr::default().discover(&cfg, json!({})).await {
            Err(PluginError::Upstream(why)) => assert!(why.contains("500"), "trending's, the first: {why}"),
            other => panic!("{other:?}"),
        }
        let (_up, cfg) = discovering(&["movies/upcoming"], true).await;
        match Seerr::default().discover(&cfg, json!({"list": "popular"})).await {
            Err(PluginError::Upstream(why)) => assert!(why.contains("503"), "the films', the first: {why}"),
            other => panic!("{other:?}"),
        }
    }
}
