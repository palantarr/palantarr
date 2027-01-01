//! palantarr-plugin-komga-integration: connects palantarr to Komga for comics,
//! manga and ebooks — surfacing library items, recently added Calendar entries,
//! Home widget, search, covers, direct Read links and reporting datasets.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_media_server::{
    assets::{checked_id, file, is_id, listed_with_cover},
    watching::{discover_recent, progress_of, some_or_all},
};
use palantarr_media_server::{basic_auth, body, prelude::*};
use palantarr_sdk::{
    AssetRole, AssetsResponse, DiscoverItem, MediaAsset, ProgressItem, ProgressQuery, content_types,
    events::MEDIA_AVAILABLE,
    runtime::{AssetSource, asset_parts},
};
use palantarr_titles::media_type::{BOOK, COMIC, MANGA};
use serde::Deserialize;

/// What it serves, all three from any library.
const SERVES: [&str; 3] = [COMIC, MANGA, BOOK];

#[derive(Clone, Default)]
pub struct Komga {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Komga URL", SettingKind::Url)
            .example("http://komga:25600")
            .required()
            .describe("Komga as the plugin reaches it, e.g. http://komga:25600"),
        Setting::new("apiKey", "API key", SettingKind::Secret)
            .describe("Komga X-API-Key (preferred on Komga 1.19+; alternatively use username + password)"),
        Setting::new("username", "Username", SettingKind::Text).describe("Komga login email for Basic Auth"),
        Setting::new("password", "Password", SettingKind::Secret).describe("Komga password for Basic Auth"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://komga.example")
            .describe("Komga as your browser reaches it, for Read links"),
        media_root_setting("Komga", "/data", "rescans only the library holding it", "every library is rescanned"),
    ]
}

#[derive(Clone)]
enum Auth {
    ApiKey(String),
    Basic(String),
}

#[derive(Clone)]
pub struct Config {
    url: String,
    auth: Auth,
    public_url: Option<String>,
    media_root: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let s = runtime::settings();
        let url = s.need_url("url")?.to_owned();
        let auth = if let Some(key) = s.str("apiKey") {
            Auth::ApiKey(key.to_owned())
        } else if let Some(basic) = basic_auth(&s) {
            Auth::Basic(basic)
        } else {
            return Err(PluginError::Upstream("set apiKey or username + password".into()));
        };
        Ok(Config {
            url,
            auth,
            public_url: s.url("publicUrl").map(str::to_owned),
            media_root: media_root(&s).map(str::to_owned),
        })
    }
}

#[derive(Deserialize)]
pub struct LibraryDto {
    id: String,
    name: String,
    /// Its folder, as Komga sees it.
    #[serde(default)]
    root: String,
}

impl Shelf for LibraryDto {
    fn name(&self) -> &str {
        &self.name
    }

    fn folders(&self) -> Vec<&str> {
        vec![&self.root]
    }
}

/// Komga picks up a title that arrived in the library holding its folder,
/// or without `mediaRoot` in every library.
#[async_trait]
impl Rescans for Komga {
    type Library = LibraryDto;

    async fn scan(&self, c: &Config, library: &LibraryDto, _: Option<&str>) -> Result<(), PluginError> {
        self.send(c, self.http.post(format!("{}/api/v1/libraries/{}/scan", c.url, library.id))).await.map(drop)
    }
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    content: Vec<Kept<T>>,
}

/// Asks a list for all of it, not a page.
fn unpaged() -> (&'static str, String) {
    ("unpaged", "true".into())
}

impl<T> Page<T> {
    /// Those still on its disk.
    fn there(self) -> Vec<T> {
        self.content.into_iter().filter_map(Kept::there).collect()
    }
}

/// A series or a book as Komga keeps it: one gone from its disk too,
/// `deleted`, until its trash is emptied.
#[derive(Deserialize)]
struct Kept<T> {
    #[serde(default)]
    deleted: bool,
    #[serde(flatten)]
    it: T,
}

impl<T> Kept<T> {
    /// It, if it's still on its disk.
    fn there(self) -> Option<T> {
        (!self.deleted).then_some(self.it)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookDto {
    id: String,
    #[serde(default)]
    series_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    size_bytes: Option<u64>,
    #[serde(default)]
    file_last_modified: Option<String>,
    #[serde(default)]
    media: BookMediaDto,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct BookMediaDto {
    #[serde(default)]
    media_type: String,
}

impl BookMediaDto {
    /// Its file's extension, by the type Komga read it as; none for one it
    /// hasn't read.
    fn extension(&self) -> Option<&'static str> {
        let kind = self.media_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        match kind.as_str() {
            "" => None,
            content_types::EPUB => Some("epub"),
            content_types::PDF => Some("pdf"),
            "application/x-rar-compressed" | content_types::CBR => Some("cbr"),
            _ => Some("cbz"),
        }
    }

    /// Its file's content type, as viewers take it.
    fn content_type(&self) -> &'static str {
        self.extension().and_then(palantarr_sdk::content_type_of).unwrap_or("application/octet-stream")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeriesDto {
    id: String,
    library_id: String,
    #[serde(default)]
    name: String,
    created: Option<DateTime<Utc>>,
    #[serde(default)]
    last_modified: Option<DateTime<Utc>>,
    #[serde(default)]
    books_count: i64,
    #[serde(default)]
    books_read_count: i64,
    #[serde(default)]
    books_unread_count: i64,
    #[serde(default)]
    metadata: SeriesMetadata,
    #[serde(default)]
    books_metadata: BooksMetadata,
}

/// What a series' books say together: who made them.
#[derive(Deserialize, Default)]
struct BooksMetadata {
    #[serde(default)]
    authors: Vec<Credit>,
}

/// A name and what they did (`writer`, `penciller`...).
#[derive(Deserialize)]
struct Credit {
    #[serde(default)]
    name: String,
    #[serde(default)]
    role: String,
}

impl BooksMetadata {
    /// The names credited with any of `roles`, each once.
    fn credited(&self, roles: &[&str]) -> Vec<&str> {
        let credited = self.authors.iter().filter(|c| roles.iter().any(|r| c.role.eq_ignore_ascii_case(r)));
        palantarr_sdk::distinct(credited.map(|c| c.name.as_str()))
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SeriesMetadata {
    #[serde(default)]
    title: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    reading_direction: String,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    age_rating: Option<i64>,
    #[serde(default)]
    links: Vec<WebLink>,
}

/// A link a series' metadata keeps (`label`, `url`).
#[derive(Deserialize, Default)]
struct WebLink {
    #[serde(default)]
    url: String,
}

/// The catalogue ids in a series' links: the catalogues' own page URLs.
fn external_ids(links: &[WebLink]) -> BTreeMap<String, String> {
    use palantarr_titles::scheme;
    let mut ids = BTreeMap::new();
    for link in links {
        let Some(rest) = link.url.trim().split_once("://").map(|(_, r)| r.trim_end_matches('/')) else {
            continue;
        };
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = host.trim_start_matches("www.");
        let segments: Vec<&str> = path.split('/').collect();
        let found = match host {
            "comicvine.gamespot.com" => {
                segments.iter().find_map(|s| s.strip_prefix("4050-")).map(|id| (scheme::COMICVINE, id))
            }
            "anilist.co" => segments.get(1).map(|id| (scheme::ANILIST, *id)),
            "myanimelist.net" => segments.get(1).map(|id| (scheme::MYANIMELIST, *id)),
            _ => None,
        };
        if let Some((scheme, id)) = found.filter(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())) {
            ids.insert(scheme.to_owned(), id.to_owned());
        }
    }
    ids
}

#[cfg(test)]
mod catalogue_ids {
    #[test]
    fn a_series_catalogue_ids_come_from_its_links() {
        let links: Vec<super::WebLink> = serde_json::from_value(serde_json::json!([
            {"label": "ComicVine", "url": "https://comicvine.gamespot.com/saga/4050-56025/"},
            {"label": "AniList", "url": "https://anilist.co/manga/30013/One-Piece"},
            {"label": "MAL", "url": "https://myanimelist.net/manga/13/One_Piece"},
            {"label": "Shop", "url": "https://shop.example/saga/4050-1"}
        ]))
        .unwrap();
        let ids = super::external_ids(&links);
        assert_eq!(ids.len(), 3, "{ids:?}");
        assert_eq!(
            (ids["comicvine"].as_str(), ids["anilist"].as_str(), ids["myanimelist"].as_str()),
            ("56025", "30013", "13")
        );
    }
}

/// The credits a series is tagged by: who wrote it (`author`), and who
/// drew it (`artist`), by the roles its books name.
const CREDITS: [(&str, &[&str]); 2] = [("author", &["writer"]), ("artist", &["penciller", "inker"])];

fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::artist(),
        Field::publisher(),
        Field::new("library", "Library", FieldKind::Enum),
        Field::release_status(),
        Field::genre(),
        Field::new("books", "Issues / volumes", FieldKind::Number),
        unread_field(),
    ]
}

fn classify(s: &SeriesDto, library_name: Option<&str>) -> &'static str {
    let lib_lower = library_name.unwrap_or("").to_ascii_lowercase();
    if lib_lower.contains("manga")
        || s.metadata.reading_direction.eq_ignore_ascii_case("RIGHT_TO_LEFT")
        || s.metadata.genres.iter().chain(&s.metadata.tags).any(|g| g.to_ascii_lowercase().contains("manga"))
    {
        return MANGA;
    }
    if lib_lower.contains("book") || lib_lower.contains("novel") || lib_lower.contains("epub") {
        return BOOK;
    }
    COMIC
}

fn title_of(s: &SeriesDto) -> String {
    if !s.metadata.title.trim().is_empty() {
        s.metadata.title.clone()
    } else if !s.name.trim().is_empty() {
        s.name.clone()
    } else {
        "Untitled".into()
    }
}

fn series_link(s: &SeriesDto, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/series/{}", s.id))
}

/// Its cover, streamed through the plugin (`series/<id>`).
fn thumb_ref(s: &SeriesDto) -> Option<String> {
    Some(palantarr_sdk::image_ref(format!("series/{}", s.id)))
}

/// The youngest it's for, as its Komga says.
fn rating_of(s: &SeriesDto) -> Option<palantarr_sdk::ContentRating> {
    let min_age = s.metadata.age_rating.and_then(|a| u32::try_from(a).ok());
    palantarr_sdk::ContentRating::of(min_age.map(|a| format!("{a}+")), min_age)
}

/// `s` as an item, opening in the viewers of its one file ([`Komga::files_of`]).
fn to_item(s: &SeriesDto, libs: &HashMap<String, String>, files: &Files, public_url: Option<&str>) -> Item {
    let lib_name = libs.get(&s.library_id).map(String::as_str);
    let media_type = classify(s, lib_name);
    let mut f = BTreeMap::new();
    if !s.metadata.publisher.trim().is_empty() {
        f.insert("publisher".into(), json!([s.metadata.publisher]));
    }
    for (field, roles) in CREDITS {
        let names = s.books_metadata.credited(roles);
        if !names.is_empty() {
            f.insert(field.into(), json!(names));
        }
    }
    if let Some(l) = lib_name {
        f.insert("library".into(), json!(l));
    }
    if !s.metadata.status.trim().is_empty() {
        f.insert("release_status".into(), json!(s.metadata.status));
    }
    if !s.metadata.genres.is_empty() {
        f.insert("genre".into(), json!(s.metadata.genres));
    }
    f.insert("books".into(), json!(s.books_count));
    f.insert("unread".into(), json!(s.books_unread_count));
    Item {
        id: s.id.clone(),
        media_type: media_type.into(),
        title: title_of(s),
        subtitle: (!s.metadata.publisher.trim().is_empty()).then(|| s.metadata.publisher.clone()),
        overview: (!s.metadata.summary.trim().is_empty()).then(|| s.metadata.summary.clone()),
        image: thumb_ref(s),
        link: series_link(s, public_url),
        available: s.books_count > 0,
        added_at: s.created,
        content_rating: rating_of(s),
        fields: f,
        external_ids: external_ids(&s.metadata.links),
        asset_types: files.get(&s.id).map(|t| (*t).to_owned()).into_iter().collect(),
        ..Default::default()
    }
}

fn to_calendar(
    s: &SeriesDto,
    libs: &HashMap<String, String>,
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Option<CalendarEntry> {
    let at = s.created?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let lib_name = libs.get(&s.library_id).map(String::as_str);
    Some(CalendarEntry {
        id: format!("added:{}", s.id),
        media_type: classify(s, lib_name).into(),
        title: title_of(s),
        subtitle: (!s.metadata.publisher.trim().is_empty()).then(|| s.metadata.publisher.clone()),
        label: "Added to Komga".into(),
        at,
        all_day: true,
        available: s.books_count > 0,
        image: thumb_ref(s),
        link: series_link(s, public_url),
        content_rating: rating_of(s),
        ..Default::default()
    })
}

impl Api for Komga {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: "Komga refused the API key or credentials", http: &self.http, url: &c.url, path: "api/v1/" }
    }

    fn sign(c: &Config, req: http::RequestBuilder) -> http::RequestBuilder {
        match &c.auth {
            Auth::ApiKey(k) => req.header("X-API-Key", k),
            Auth::Basic(b) => req.header("Authorization", b),
        }
    }
}

/// The content type of the one file of each series that has one, by the
/// series' id.
type Files = HashMap<String, &'static str>;

/// How many series are asked about at once, by [`Komga::files_of`].
const ASKED_AT_ONCE: usize = 100;

impl Komga {
    /// What a viewer here opens of `series`: the file of each that's one
    /// book. One of several opens in Komga alone, and so does a CBR, whose
    /// pages aren't listed. A Komga too old to be asked says none.
    async fn files_of(&self, c: &Config, series: &[SeriesDto]) -> Result<Files, PluginError> {
        let of_one: Vec<_> = series.iter().filter(|s| s.books_count == 1).collect();
        let mut files = Files::new();
        for some in of_one.chunks(ASKED_AT_ONCE) {
            let any_of: Vec<_> = some.iter().map(|s| json!({"seriesId": {"operator": "is", "value": s.id}})).collect();
            let url = format!("{}?size={ASKED_AT_ONCE}", self.api_url(c, "books/list"));
            let asked =
                self.http.post(url).json(&json!({"condition": {"anyOf": any_of}})).map_err(PluginError::upstream)?;
            let resp = self.send(c, asked).await?;
            if matches!(resp.status(), 404 | 405) {
                break;
            }
            let page: Page<BookDto> = body(resp, "list of books")?;
            let read = page.there().into_iter().filter(|b| b.media.extension().is_some_and(|e| e != "cbr"));
            files.extend(read.map(|b| (b.series_id, b.media.content_type())));
        }
        Ok(files)
    }

    async fn libraries_map(&self, c: &Config) -> Result<HashMap<String, String>, PluginError> {
        let libs: Vec<LibraryDto> = self.get(c, "libraries", &[]).await?;
        Ok(libs.into_iter().map(|l| (l.id, l.name)).collect())
    }

    /// Every series, or the first `size` found by `search`.
    async fn fetch_series(&self, c: &Config, search: Option<(&str, usize)>) -> Result<Vec<SeriesDto>, PluginError> {
        let q = match search {
            Some((s, size)) => vec![("size", size.to_string()), ("search", s.to_owned())],
            None => vec![unpaged()],
        };
        let page: Page<SeriesDto> = self.get(c, "series", &q).await?;
        Ok(page.there())
    }

    /// The series of which some or all books are read.
    async fn fetch_taken_up(&self, c: &Config) -> Result<Vec<SeriesDto>, PluginError> {
        let read = ["READ", "IN_PROGRESS"].map(|status| ("read_status", status.to_owned()));
        let page: Page<SeriesDto> = self.get(c, "series", &[&[unpaged()][..], &read].concat()).await?;
        Ok(page.there())
    }

    /// The series `ids`, each read alone: none for an id that isn't
    /// Komga's, or that it doesn't have.
    async fn fetch_series_of(&self, c: &Config, ids: &[String]) -> Result<Vec<SeriesDto>, PluginError> {
        let mut found = vec![];
        for id in ids.iter().filter(|id| is_id(id)) {
            let kept = self.find::<Kept<SeriesDto>>(c, &format!("series/{id}"), &[]).await?;
            found.extend(kept.and_then(Kept::there));
        }
        Ok(found)
    }
}

impl Configured for Komga {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Views for Komga {
    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        link_viewer(viewer, &["read"], c.public_url.as_deref(), item, |id| format!("/series/{id}"))
    }
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let libs = self.libraries_map(c).await?;
        let series = self.fetch_series(c, None).await?;
        let files = self.files_of(c, &series).await?;
        Ok(series
            .iter()
            .map(|s| to_item(s, &libs, &files, c.public_url.as_deref()))
            .filter(|i| q.wants_media(&i.media_type))
            .collect())
    }

    async fn item(&self, c: &Config, _media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let Some(series) = self.fetch_series_of(c, &[id.to_owned()]).await?.pop() else { return Ok(None) };
        let libs = self.libraries_map(c).await?;
        let files = self.files_of(c, std::slice::from_ref(&series)).await?;
        Ok(Some(to_item(&series, &libs, &files, c.public_url.as_deref())))
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let libs = self.libraries_map(c).await?;
        let series = self.fetch_series(c, None).await?;
        Ok(series.iter().filter_map(|s| to_calendar(s, &libs, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let libs = self.libraries_map(c).await?;
        let series = self.fetch_series(c, Some((&q.q, 30))).await?;
        let files = self.files_of(c, &series).await?;
        Ok(held(
            series
                .iter()
                .map(|s| to_item(s, &libs, &files, c.public_url.as_deref()))
                .filter(|i| q.wants_media(&i.media_type)),
        ))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let page: Page<SeriesDto> = self.get(c, "series/new", &[("size", n.to_string())]).await?;
        let libs = self.libraries_map(c).await?;
        Ok(page
            .there()
            .iter()
            .map(|s| ListItem {
                title: title_of(s),
                subtitle: Some(format!("{} books", s.books_count)),
                image: thumb_ref(s),
                link: series_link(s, c.public_url.as_deref()),
                at: s.created,
                item: Some(to_item(s, &libs, &Files::new(), c.public_url.as_deref()).into()),
            })
            .collect())
    }

    /// A series' cover, for `series/<id>`: `None` for another ref or one
    /// Komga hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("series/").filter(|id| is_id(id)) else {
            return Ok(None);
        };
        let url = format!("{}/api/v1/series/{id}/thumbnail", c.url);
        let resp = Self::sign(c, self.http.get(url)).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

#[async_trait]
impl Datasets for Komga {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "series" {
            return Err(PluginError::Unsupported);
        }
        let libs = self.libraries_map(c).await?;
        let series = self.fetch_series(c, None).await?;
        let rows = series
            .iter()
            .map(|s| {
                let lib = libs.get(&s.library_id).map(String::as_str).unwrap_or("Default");
                BTreeMap::from([
                    ("title".into(), json!(title_of(s))),
                    ("media_type".into(), json!(classify(s, Some(lib)))),
                    ("library".into(), json!(lib)),
                    (
                        "publisher".into(),
                        json!(if s.metadata.publisher.is_empty() { "Unknown" } else { &s.metadata.publisher }),
                    ),
                    (
                        "release_status".into(),
                        json!(if s.metadata.status.is_empty() { "UNKNOWN" } else { &s.metadata.status }),
                    ),
                    ("books".into(), json!(s.books_count)),
                    ("read".into(), json!(s.books_read_count)),
                    ("unread".into(), json!(s.books_unread_count)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Komga: Artwork, Requests, Brokered, Jobs);

#[async_trait]
impl Watching for Komga {
    async fn progress(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        progress_of(&payload, async |q: ProgressQuery| {
            let series = some_or_all(
                &q,
                async |ids| self.fetch_series_of(c, ids).await,
                async || if q.taken_up { self.fetch_taken_up(c).await } else { self.fetch_series(c, None).await },
            )
            .await?;
            if series.is_empty() {
                return Ok(vec![]);
            }
            let libs = self.libraries_map(c).await?;
            let items: Vec<ProgressItem> = series
                .iter()
                .map(|s| {
                    let lib_name = libs.get(&s.library_id).map(String::as_str);
                    let watched = s.books_count > 0 && s.books_read_count >= s.books_count;
                    let play_count = u64::try_from(s.books_read_count.max(0)).unwrap_or(0);
                    let position = ProgressItem::partly(s.books_read_count as f64, s.books_count as f64);
                    let last_played_at = (s.books_read_count > 0).then(|| s.last_modified.or(s.created)).flatten();
                    ProgressItem {
                        item_id: s.id.clone(),
                        media_type: classify(s, lib_name).into(),
                        title: title_of(s),
                        finished: watched,
                        position,
                        count: play_count,
                        last_at: last_played_at,
                        size_bytes: None,
                        external_ids: BTreeMap::new(),
                        ..Default::default()
                    }
                })
                .collect();
            Ok(items)
        })
        .await
    }

    async fn discover(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recent(payload, &SERVES, |req, limit| async move {
            let libs = self.libraries_map(c).await?;
            let page: Page<SeriesDto> = self.get(c, "series/new", &[("size", limit.to_string())]).await?;
            Ok(page
                .there()
                .iter()
                .filter_map(|s| {
                    let lib_name = libs.get(&s.library_id).map(String::as_str);
                    let mt = classify(s, lib_name);
                    if !req.wants_media(mt) {
                        return None;
                    }
                    Some(DiscoverItem {
                        id: s.id.clone(),
                        media_type: mt.into(),
                        title: title_of(s),
                        subtitle: (!s.metadata.publisher.trim().is_empty()).then(|| s.metadata.publisher.clone()),
                        year: None,
                        overview: (!s.metadata.summary.trim().is_empty()).then(|| s.metadata.summary.clone()),
                        image: thumb_ref(s),
                        external_ids: BTreeMap::new(),
                        in_library: true,
                        content_rating: rating_of(s),
                        link: series_link(s, c.public_url.as_deref()),
                    })
                })
                .collect())
        })
        .await
    }
}

#[async_trait]
impl Assets for Komga {
    async fn assets(&self, c: &Config, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        let item_id = checked_id(item_id, "series id")?;
        let page: Page<BookDto> = self.get(c, &format!("series/{item_id}/books"), &[unpaged()]).await?;
        let mut assets = Vec::new();
        for b in page.there() {
            let ct = b.media.content_type();
            let ext = b.media.extension().unwrap_or("cbz");
            let filename = if b.name.contains('.') { b.name.clone() } else { format!("{}.{ext}", b.name) };
            let book = file(format!("book:{}", b.id), AssetRole::Primary, filename, ct, b.size_bytes);
            assets.push(MediaAsset { part_id: Some(b.id), version: b.file_last_modified, ..book });
        }
        Ok(listed_with_cover(assets, format!("thumb:{item_id}"), item_id))
    }

    /// What an asset id serves: built here, or fetched from the server.
    async fn asset(&self, c: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        let (url, fallback_ct) = match asset_parts(asset_id)?.as_slice() {
            ["book", id] => (format!("{}/api/v1/books/{id}/file", c.url), "application/octet-stream"),
            ["thumb", id] => (format!("{}/api/v1/series/{id}/thumbnail", c.url), "image/jpeg"),
            ["meta", id] => {
                let s: SeriesDto = self.get(c, &format!("series/{id}"), &[]).await?;
                return AssetSource::json(&json!({
                    "id": s.id,
                    "title": title_of(&s),
                    "publisher": s.metadata.publisher,
                    "status": s.metadata.status,
                    "summary": s.metadata.summary,
                    "genres": s.metadata.genres,
                    "books_count": s.books_count,
                }));
            }
            _ => return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}"))),
        };
        Ok(AssetSource::fetch(Self::sign(c, self.http.get(url)), range, fallback_ct))
    }
}

palantarr_media_server::arrivals_by_rescan!(Komga, |c| c.media_root.as_deref());

#[async_trait]
impl Integration for Komga {
    fn manifest(&self) -> Manifest {
        let types = [
            (COMIC, "Comics", palantarr_sdk::icon::SPEECH, Field::publisher()),
            (MANGA, "Manga", palantarr_sdk::icon::PANELS, Field::genre()),
            (BOOK, "Books", palantarr_sdk::icon::BOOK, Field::genre()),
        ];
        Manifest {
            media_types: media_types(&types, &fields()),
            offers: offers(
                &[service::LIBRARY, service::LOOKUP, service::CALENDAR, service::SEARCH, service::ASSETS],
                &SERVES,
            ),
            fills: vec![recent_fill("Recently added (Komga)", 23)],
            viewers: vec![Viewer::link("read", "Read in Komga", ViewerVerb::Read, ["*/*"])],
            settings: settings(),
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("Komga")],
            datasets: vec![Dataset {
                id: "series".into(),
                label: "Komga series".into(),
                description: Some(
                    "All Komga series with library, media type, publisher, status and unread book counts.".into(),
                ),
                fields: title_fields(vec![
                    Field::new("publisher", "Publisher", FieldKind::Text),
                    Field::release_status(),
                    Field::new("books", "Books", FieldKind::Number),
                    Field::new("read", "Read", FieldKind::Number).personal(),
                    unread_field(),
                ]),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "komga-by-library".into(),
                    name: "Komga series by library".into(),
                    description: Some("Number of series across each Komga library.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Series",
                            "source": "dataset:komga-integration:series",
                            "metric": { "kind": "count" },
                            "group_by": "library",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                unread_report(
                    "komga-unread-books",
                    "Unread Komga books by series",
                    "Series with unread issues or volumes in Komga.",
                    "Unread",
                    "dataset:komga-integration:series",
                ),
            ],
            docs: vec![
                Doc::operating("Komga", "Komga adds the comics, manga and books on your Komga server to palantarr."),
                Doc::administering("Komga", "Comics, manga and ebooks from Komga with Read links."),
            ],
            ..manifest("komga-integration", "Komga", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.libraries_map(c).await, |libs| format!("Komga reachable ({} libraries)", libs.len()))
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Komga>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;
    use palantarr_media_server::testing;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_komga_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            auth: Auth::ApiKey(up.secret().into()),
            public_url: Some("https://komga.example".into()),
            media_root: None,
        };
        let k = Komga::default();
        up.hold(async |case| testing::answered(&k, &c, case).await).await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
