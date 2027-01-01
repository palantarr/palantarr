//! palantarr-plugin-suwayomi-integration: connects palantarr to Suwayomi-Server
//! (Tachidesk) over `/api/graphql` for manga library, recent chapters on
//! Calendar and Home, extension/library search, requests (add to library),
//! Doctor health checks, and reporting datasets.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use palantarr_media_server::{basic_auth, prelude::*};
use palantarr_sdk::{ItemRef, ItemStatus, ListedItem, RequestOutcome, RequestStatus};
use palantarr_titles::media_type::MANGA;
use serde::Deserialize;

/// Suwayomi's ids of the trackers whose ids are catalogue ids palantarr
/// shares, and their schemes.
const TRACKERS: [(i64, &str); 2] = [(1, palantarr_titles::scheme::MYANIMELIST), (2, palantarr_titles::scheme::ANILIST)];

#[derive(Clone, Default)]
pub struct Suwayomi {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Suwayomi URL", SettingKind::Url)
            .example("http://suwayomi:4567")
            .required()
            .describe("Suwayomi as the plugin reaches it, e.g. http://suwayomi:4567"),
        Setting::new("username", "Username", SettingKind::Text)
            .describe("Optional Basic Auth username (leave blank if auth is off)"),
        Setting::new("password", "Password", SettingKind::Secret).describe("Optional Basic Auth password"),
        Setting::new("sourceId", "Search source ID", SettingKind::Text)
            .describe("Optional Suwayomi source id to search external extensions in addition to your library"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://suwayomi.example")
            .describe("Suwayomi as your browser reaches it, for Read links"),
    ]
}

pub struct Config {
    url: String,
    auth: Option<String>,
    source_id: Option<String>,
    public_url: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let url = s
            .str("url")
            .map(|u| u.trim_end_matches('/').to_owned())
            .ok_or_else(|| PluginError::Upstream("url isn't set".into()))?;
        let auth = basic_auth(&s);
        Ok(Config {
            url,
            auth,
            source_id: s.str("sourceId").map(str::to_owned),
            public_url: s.url("publicUrl").map(str::to_owned),
        })
    }
}

#[derive(Deserialize)]
struct GraphQlResponse {
    data: Option<Value>,
    #[serde(default)]
    errors: Vec<GraphQlError>,
}

#[derive(Deserialize)]
struct GraphQlError {
    message: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MangaNode {
    id: i64,
    #[serde(default)]
    title: String,
    author: Option<String>,
    artist: Option<String>,
    description: Option<String>,
    #[serde(default)]
    genre: Vec<String>,
    status: Option<String>,
    thumbnail_url: Option<String>,
    #[serde(default)]
    in_library: bool,
    #[serde(default)]
    unread_count: i64,
    #[serde(default)]
    download_count: i64,
    chapters: Option<ChapterCount>,
    track_records: Option<TrackRecords>,
}

impl MangaNode {
    /// Its ids in the catalogues it's tracked on, by scheme.
    fn external_ids(&self) -> BTreeMap<String, String> {
        let records = self.track_records.as_ref().map_or(&[][..], |t| &t.nodes);
        records
            .iter()
            .filter_map(|r| {
                let (_, scheme) = TRACKERS.iter().find(|(id, _)| *id == r.tracker_id)?;
                Some(((*scheme).to_owned(), r.remote_id()?.to_string()))
            })
            .collect()
    }
}

#[derive(Deserialize, Default)]
struct TrackRecords {
    #[serde(default)]
    nodes: Vec<TrackRecord>,
}

/// A tracker's record of a manga: its id there.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackRecord {
    tracker_id: i64,
    /// A `LongString`: a number, as a string.
    remote_id: Value,
}

impl TrackRecord {
    fn remote_id(&self) -> Option<i64> {
        let id = match &self.remote_id {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        id.filter(|id| *id > 0)
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ChapterCount {
    #[serde(default)]
    total_count: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterNode {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    chapter_number: f64,
    #[serde(default)]
    upload_date: Value,
    #[serde(default)]
    is_downloaded: bool,
    manga: Option<ChapterManga>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterManga {
    id: i64,
    #[serde(default)]
    title: String,
    thumbnail_url: Option<String>,
    #[serde(default)]
    genre: Vec<String>,
}

impl ChapterManga {
    /// It as the policies are asked of it.
    fn listed(&self) -> ListedItem {
        let genre = (!self.genre.is_empty()).then(|| ("genre".to_owned(), json!(self.genre)));
        ListedItem {
            id: self.id.to_string(),
            media_type: MANGA.into(),
            fields: genre.into_iter().collect(),
            ..Default::default()
        }
    }
}

fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::artist(),
        Field::release_status(),
        Field::genre(),
        Field::new("chapters", "Chapters", FieldKind::Number),
        unread_field(),
        Field::new("downloaded", "Downloaded", FieldKind::Number),
    ]
}

fn parse_epoch(v: &Value) -> Option<DateTime<Utc>> {
    let raw = match v {
        Value::Number(n) => n.as_i64()?,
        Value::String(s) => s.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    if raw <= 0 {
        return None;
    }
    if raw > 1_000_000_000_000 { Utc.timestamp_millis_opt(raw).single() } else { Utc.timestamp_opt(raw, 0).single() }
}

/// Its cover, if it has one: Suwayomi's (a source's fetched by
/// Suwayomi), streamed through the plugin (`manga/<id>`).
fn cover_of(id: i64, thumbnail_url: Option<&str>) -> Option<String> {
    thumbnail_url.filter(|t| !t.trim().is_empty())?;
    Some(palantarr_sdk::image_ref(format!("manga/{id}")))
}

fn manga_link(id: i64, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/manga/{id}"))
}

fn to_item(m: &MangaNode, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    let author = m.author.as_deref().or(m.artist.as_deref()).map(str::trim).filter(|s| !s.is_empty());
    for (field, names) in [("author", &m.author), ("artist", &m.artist)] {
        let names = palantarr_sdk::listed(names.as_deref().unwrap_or_default());
        if !names.is_empty() {
            f.insert(field.into(), json!(names));
        }
    }
    if let Some(st) = m.status.as_deref().filter(|s| !s.is_empty()) {
        f.insert("release_status".into(), json!(st));
    }
    if !m.genre.is_empty() {
        f.insert("genre".into(), json!(m.genre));
    }
    if let Some(ch) = &m.chapters {
        f.insert("chapters".into(), json!(ch.total_count));
    }
    f.insert("unread".into(), json!(m.unread_count));
    f.insert("downloaded".into(), json!(m.download_count));
    Item {
        id: m.id.to_string(),
        media_type: MANGA.into(),
        title: if m.title.trim().is_empty() { "Untitled".into() } else { m.title.clone() },
        subtitle: author.map(str::to_owned),
        overview: m.description.clone().filter(|d| !d.trim().is_empty()),
        image: cover_of(m.id, m.thumbnail_url.as_deref()),
        link: manga_link(m.id, public_url),
        available: m.in_library,
        content_rating: None,
        fields: f,
        external_ids: m.external_ids(),
        ..Default::default()
    }
}

fn to_calendar(ch: &ChapterNode, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = parse_epoch(&ch.upload_date)?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let m = ch.manga.as_ref()?;
    let label = if !ch.name.trim().is_empty() {
        ch.name.clone()
    } else if ch.chapter_number > 0.0 {
        format!("Chapter {}", ch.chapter_number)
    } else {
        "Chapter".into()
    };
    Some(CalendarEntry {
        id: format!("chapter:{}", ch.id),
        media_type: MANGA.into(),
        title: m.title.clone(),
        subtitle: Some(label),
        label: "Chapter uploaded".into(),
        at,
        all_day: false,
        available: ch.is_downloaded,
        image: cover_of(m.id, m.thumbnail_url.as_deref()),
        link: manga_link(m.id, public_url),
        content_rating: None,
        ..Default::default()
    })
}

const LIBRARY_QUERY: &str = r#"
query LibraryMangas {
  mangas(condition: { inLibrary: true }) {
    nodes {
      id title author artist description genre status thumbnailUrl inLibrary unreadCount downloadCount
      chapters { totalCount }
      trackRecords { nodes { trackerId remoteId } }
    }
  }
}
"#;

const CHAPTERS_QUERY: &str = r#"
query RecentChapters {
  chapters(orderBy: UPLOAD_DATE, orderByType: DESC, first: 60) {
    nodes {
      id name chapterNumber uploadDate isDownloaded
      manga { id title thumbnailUrl genre }
    }
  }
}
"#;

const MANGA_BY_ID_QUERY: &str = r#"
query MangaById($id: Int!) {
  manga(id: $id) {
    id title author artist description genre status thumbnailUrl inLibrary unreadCount downloadCount
    chapters { totalCount }
    trackRecords { nodes { trackerId remoteId } }
  }
}
"#;

const SEARCH_SOURCE_MUTATION: &str = r#"
mutation SearchSource($source: LongString!, $query: String!) {
  fetchSourceManga(input: { source: $source, type: SEARCH, query: $query, page: 1 }) {
    mangas {
      id title author artist description genre status thumbnailUrl inLibrary unreadCount downloadCount
      chapters { totalCount }
      trackRecords { nodes { trackerId remoteId } }
    }
  }
}
"#;

const ADD_TO_LIBRARY_MUTATION: &str = r#"
mutation AddToLibrary($id: Int!) {
  updateManga(input: { id: $id, patch: { inLibrary: true } }) {
    manga { id inLibrary }
  }
}
"#;

impl Suwayomi {
    async fn graphql(&self, c: &Config, query: &str, variables: Value) -> Result<Value, PluginError> {
        let mut req = self
            .http
            .post(format!("{}/api/graphql", c.url))
            .json(&json!({ "query": query, "variables": variables }))
            .map_err(PluginError::upstream)?;
        if let Some(auth) = &c.auth {
            req = req.header("Authorization", auth);
        }
        let resp = admitted(req.send().await.map_err(PluginError::upstream)?, "Suwayomi refused the credentials")?;
        let answer: GraphQlResponse = body(resp, "GraphQL response")?;
        if let Some(err) = answer.errors.first() {
            return Err(PluginError::Upstream(format!("Suwayomi GraphQL error: {}", err.message)));
        }
        answer.data.ok_or_else(|| PluginError::Upstream("empty GraphQL data".into()))
    }

    async fn fetch_library(&self, c: &Config) -> Result<Vec<MangaNode>, PluginError> {
        let data = self.graphql(c, LIBRARY_QUERY, json!({})).await?;
        let nodes = data.get("mangas").and_then(|m| m.get("nodes")).cloned().unwrap_or_else(|| json!([]));
        serde_json::from_value(nodes).map_err(|e| PluginError::Upstream(format!("invalid manga nodes: {e}")))
    }

    async fn fetch_chapters(&self, c: &Config) -> Result<Vec<ChapterNode>, PluginError> {
        let data = self.graphql(c, CHAPTERS_QUERY, json!({})).await?;
        let nodes = data.get("chapters").and_then(|m| m.get("nodes")).cloned().unwrap_or_else(|| json!([]));
        serde_json::from_value(nodes).map_err(|e| PluginError::Upstream(format!("invalid chapter nodes: {e}")))
    }
}

impl Configured for Suwayomi {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Views for Suwayomi {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(MANGA) {
            return Ok(vec![]);
        }
        let nodes = self.fetch_library(c).await?;
        Ok(nodes.iter().map(|m| to_item(m, c.public_url.as_deref())).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let chapters = self.fetch_chapters(c).await?;
        Ok(chapters.iter().filter_map(|ch| to_calendar(ch, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(MANGA) {
            return Ok(vec![]);
        }
        if let Some(source_id) = &c.source_id {
            let data = self.graphql(c, SEARCH_SOURCE_MUTATION, json!({ "source": source_id, "query": q.q })).await?;
            let list = data.get("fetchSourceManga").and_then(|f| f.get("mangas")).cloned().unwrap_or_else(|| json!([]));
            let nodes: Vec<MangaNode> =
                serde_json::from_value(list).map_err(|e| PluginError::Upstream(format!("invalid search: {e}")))?;
            return Ok(nodes
                .iter()
                .take(30)
                .map(|m| SearchResult { item: to_item(m, c.public_url.as_deref()), in_library: m.in_library })
                .collect());
        }
        let nodes = self.fetch_library(c).await?;
        Ok(nodes
            .iter()
            .filter(|m| q.matches(&[Some(&m.title), m.author.as_deref()]))
            .take(30)
            .map(|m| SearchResult { item: to_item(m, c.public_url.as_deref()), in_library: m.in_library })
            .collect())
    }

    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != MANGA {
            return Ok(None);
        }
        let Ok(num) = id.parse::<i64>() else { return Ok(None) };
        let data = self.graphql(c, MANGA_BY_ID_QUERY, json!({ "id": num })).await?;
        let Some(val) = data.get("manga").filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let node: MangaNode =
            serde_json::from_value(val.clone()).map_err(|e| PluginError::Upstream(format!("invalid manga: {e}")))?;
        Ok(Some(to_item(&node, c.public_url.as_deref())))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let chapters = self.fetch_chapters(c).await?;
        Ok(chapters
            .iter()
            .take(n)
            .filter_map(|ch| {
                let m = ch.manga.as_ref()?;
                Some(ListItem {
                    title: m.title.clone(),
                    subtitle: Some(if ch.name.trim().is_empty() {
                        format!("Chapter {}", ch.chapter_number)
                    } else {
                        ch.name.clone()
                    }),
                    image: cover_of(m.id, m.thumbnail_url.as_deref()),
                    link: manga_link(m.id, c.public_url.as_deref()),
                    at: parse_epoch(&ch.upload_date),
                    item: Some(m.listed()),
                })
            })
            .collect())
    }

    /// A manga's cover, for `manga/<id>`: `None` for another ref or one
    /// Suwayomi hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("manga/").and_then(|id| id.parse::<u64>().ok()) else {
            return Ok(None);
        };
        let mut req = self.http.get(format!("{}/api/v1/manga/{id}/thumbnail", c.url));
        if let Some(auth) = &c.auth {
            req = req.header("Authorization", auth);
        }
        let resp = req.send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

#[async_trait]
impl Datasets for Suwayomi {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "manga" {
            return Err(PluginError::Unsupported);
        }
        let nodes = self.fetch_library(c).await?;
        let rows = nodes
            .iter()
            .map(|m| {
                let total = m.chapters.as_ref().map_or(0, |c| c.total_count);
                BTreeMap::from([
                    ("title".into(), json!(m.title)),
                    ("author".into(), json!(m.author.as_deref().unwrap_or("Unknown"))),
                    ("release_status".into(), json!(m.status.as_deref().unwrap_or("UNKNOWN"))),
                    ("genre".into(), json!(m.genre)),
                    ("chapters".into(), json!(total)),
                    ("unread".into(), json!(m.unread_count)),
                    ("downloaded".into(), json!(m.download_count)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Suwayomi: Artwork, Watching, Assets, Arrivals, Brokered, Jobs);
#[async_trait]
impl Requests for Suwayomi {
    async fn request(&self, c: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        if item.media_type != MANGA {
            return Ok(RequestOutcome {
                status: RequestStatus::Declined,
                message: Some("Suwayomi only handles manga".into()),
            });
        }
        let Ok(num) = item.item_id.parse::<i64>() else {
            return Ok(RequestOutcome {
                status: RequestStatus::Declined,
                message: Some("invalid Suwayomi manga id".into()),
            });
        };
        self.graphql(c, ADD_TO_LIBRARY_MUTATION, json!({ "id": num })).await?;
        Ok(RequestOutcome { status: RequestStatus::Available, message: Some("Added to Suwayomi library".into()) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let library = self.fetch_library(c).await?;
        let ids: std::collections::HashSet<String> = library.into_iter().map(|m| m.id.to_string()).collect();
        Ok(items
            .into_iter()
            .filter(|i| i.media_type == MANGA && ids.contains(&i.item_id))
            .map(|item| ItemStatus { item, status: RequestStatus::Available, ..Default::default() })
            .collect())
    }
}

#[async_trait]
impl Integration for Suwayomi {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Manager],
            media_types: media_types(&[(MANGA, "Manga", palantarr_sdk::icon::PANELS, Field::genre())], &fields()),
            offers: offers(
                &[service::LIBRARY, service::CALENDAR, service::SEARCH, service::LOOKUP, service::REQUEST],
                &[],
            ),
            fills: vec![recent_fill("Recent chapters (Suwayomi)", 24)],
            settings: settings(),
            checks: vec![upstream_check("Suwayomi")],
            datasets: vec![Dataset {
                id: "manga".into(),
                label: "Suwayomi manga".into(),
                description: Some("Library manga with publication status, chapter counts and unread totals.".into()),
                fields: [vec![Field::new("title", "Title", FieldKind::Text)], fields()].concat(),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "suwayomi-by-status".into(),
                    name: "Manga by status".into(),
                    description: Some("Breakdown of Suwayomi library manga by publication status.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Manga",
                            "source": "dataset:suwayomi-integration:manga",
                            "metric": { "kind": "count" },
                            "group_by": "release_status",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                unread_report(
                    "suwayomi-unread-chapters",
                    "Unread manga chapters by title",
                    "Unread chapters per series in Suwayomi.",
                    "Unread chapters",
                    "dataset:suwayomi-integration:manga",
                ),
            ],
            docs: vec![
                Doc::operating("Suwayomi", "Suwayomi adds your Suwayomi manga library to palantarr as Manga."),
                Doc::administering("Suwayomi", "Manga library, chapters, search and requests from Suwayomi."),
            ],
            ..manifest("suwayomi-integration", "Suwayomi", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.graphql(c, "query { aboutServer { name version } }", json!({})).await, |data| {
            let name =
                data.get("aboutServer").and_then(|a| a.get("name")).and_then(Value::as_str).unwrap_or("Suwayomi");
            let ver = data.get("aboutServer").and_then(|a| a.get("version")).and_then(Value::as_str).unwrap_or("");
            if ver.is_empty() { format!("{name} reachable") } else { format!("{name} {ver}") }
        })
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Suwayomi>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Suwayomi::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
        assert!(p.doc_file("nope.md").is_none());
    }

    #[tokio::test]
    async fn graphql_library_chapters_search_request_and_dataset_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            let req = asked.text();
            Answer::json(if req.contains("aboutServer") {
                json!({"data":{"aboutServer":{"name":"Suwayomi-Server","version":"v2.0.0"}}})
            } else if req.contains("LibraryMangas") {
                json!({"data":{"mangas":{"nodes":[{
                    "id": 42, "title": "Vinland Saga", "author": "Makoto Yukimura",
                    "description": "Vikings", "genre": ["Action","Historical"],
                    "status": "ONGOING", "thumbnailUrl": "/api/v1/manga/42/thumbnail",
                    "inLibrary": true, "unreadCount": 5, "downloadCount": 10,
                    "chapters": {"totalCount": 200},
                    "trackRecords": {"nodes": [
                        {"trackerId": 1, "remoteId": "2"},
                        {"trackerId": 2, "remoteId": 30002},
                        {"trackerId": 1, "remoteId": "0"},
                        {"trackerId": 7, "remoteId": 15}
                    ]}
                }]}}})
            } else if req.contains("RecentChapters") {
                json!({"data":{"chapters":{"nodes":[{
                    "id": 99, "name": "Ch. 200", "chapterNumber": 200.0,
                    "uploadDate": "1794700800000", "isDownloaded": true,
                    "manga": {"id": 42, "title": "Vinland Saga", "thumbnailUrl": "/api/v1/manga/42/thumbnail"}
                }]}}})
            } else if req.contains("SearchSource") {
                json!({"data":{"fetchSourceManga":{"mangas":[{
                    "id": 77, "title": "Vagabond", "author": "Takehiko Inoue",
                    "genre": ["Seinen"], "status": "ON_HIATUS", "inLibrary": false,
                    "unreadCount": 0, "downloadCount": 0
                }]}}})
            } else if req.contains("MangaById") {
                json!({"data":{"manga":{
                    "id": 77, "title": "Vagabond", "author": "Ann One", "artist": "Bo Two, Cy Three",
                    "genre": ["Seinen"], "status": "ON_HIATUS", "inLibrary": false,
                    "unreadCount": 0, "downloadCount": 0
                }}})
            } else if req.contains("AddToLibrary") {
                json!({"data":{"updateManga":{"manga":{"id":77,"inLibrary":true}}}})
            } else {
                json!({"errors":[{"message":"unknown query"}]})
            })
        })
        .await;
        let url = up.url().to_owned();

        let plugin = Suwayomi::default();
        let cfg = Config {
            url,
            auth: None,
            source_id: Some("12345".into()),
            public_url: Some("https://suwayomi.example".into()),
        };

        let check = plugin.check_upstream(&cfg).await;
        assert!(check.ok && check.message.contains("v2.0.0"), "{check:?}");

        let (item, entry) =
            palantarr_sdk::testing::one_of_each(&plugin, &cfg, "manga", CalendarQuery::month(2026, 11).unwrap()).await;
        assert_eq!(item.link.as_deref(), Some("https://suwayomi.example/manga/42"));
        let tracked = BTreeMap::from([("anilist".into(), "30002".into()), ("myanimelist".into(), "2".into())]);
        assert_eq!(item.external_ids, tracked, "its trackers' ids, of those palantarr shares");
        assert!(LIBRARY_QUERY.contains("trackRecords") && MANGA_BY_ID_QUERY.contains("trackRecords"));
        assert_eq!(entry.title, "Vinland Saga");

        let hits = plugin.search(&cfg, SearchQuery::new("vagabond")).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].in_library);

        let item = plugin.item(&cfg, "manga", "77").await.unwrap().unwrap();
        assert_eq!(item.title, "Vagabond");
        assert_eq!(
            (&item.fields["author"], &item.fields["artist"]),
            (&json!(["Ann One"]), &json!(["Bo Two", "Cy Three"]))
        );
        assert_eq!(item.fields["genre"], json!(["Seinen"]));
        assert_eq!(item.fields["release_status"], "ON_HIATUS", "not a manager's status");
        assert!([Field::author(), Field::artist(), Field::genre()].iter().all(|f| fields().contains(f)));
        assert!(item.fields.keys().all(|k| fields().iter().any(|f| f.id == *k)), "{:?}", item.fields);

        let req = plugin.request(&cfg, ItemRef::new("manga", "77")).await.unwrap();
        assert_eq!(req.status, RequestStatus::Available);

        let st = plugin.request_status(&cfg, vec![ItemRef::new("manga", "42")]).await.unwrap();
        assert_eq!(st.len(), 1);

        let FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap() else { panic!() };
        assert_eq!(items.len(), 1);

        let ds = plugin.dataset(&cfg, "manga").await.unwrap();
        assert_eq!(ds.rows.len(), 1);
        assert_eq!(ds.rows[0]["unread"], 5);
    }

    #[tokio::test]
    async fn suwayomis_cover_is_streamed_through_the_plugin_signed_in() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.header("authorization") != Some("Basic dTpw") {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/manga/42/thumbnail") {
                Answer::text("image/webp", "COVER").with_header("cache-control", "max-age=60")
            } else if asked.is("POST", "/api/graphql") {
                Answer::json(json!({"data":{"mangas":{"nodes":[
                    {"id": 42, "title": "Vinland Saga", "thumbnailUrl": "/api/v1/manga/42/thumbnail", "inLibrary": true},
                    {"id": 43, "title": "Elsewhere", "thumbnailUrl": "https://img.example/43.jpg", "inLibrary": true}
                ]}}}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Suwayomi::default();
        let cfg = Config { url: up.url().into(), auth: Some("Basic dTpw".into()), source_id: None, public_url: None };
        let lib = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(lib[0].image.as_deref(), Some("plugin-image:manga/42"));
        assert_eq!(lib[1].image.as_deref(), Some("plugin-image:manga/43"), "a source's cover, through Suwayomi");

        let img = plugin.image(&cfg, "manga/42", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/webp", b"COVER".as_slice()));
        assert_eq!(img.cache_control.as_deref(), Some("max-age=60"));
        assert!(plugin.image(&cfg, "manga/7", ImageSize::Card).await.unwrap().is_none(), "none upstream");
        assert!(plugin.image(&cfg, "manga/../42", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "chapter/42", ImageSize::Card).await.unwrap().is_none());
    }
}
