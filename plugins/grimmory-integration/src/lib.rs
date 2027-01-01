//! palantarr-plugin-grimmory-integration: connects palantarr to Grimmory
//! (BookLore) for books, audiobooks and comics, surfacing library items,
//! recently added entries on the Calendar and Home, search, covers and
//! direct Read/Listen links.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, NaiveDate, Utc};
use palantarr_media_server::{Account, prelude::*};
use palantarr_sdk::events::MEDIA_AVAILABLE;
use palantarr_titles::media_type::{AUDIOBOOK, BOOK, COMIC, MANGA};
use serde::Deserialize;

#[derive(Clone, Default)]
pub struct Grimmory {
    http: http::Client,
    token: Arc<Mutex<Option<String>>>,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Grimmory URL", SettingKind::Url)
            .example("http://grimmory:6060")
            .required()
            .describe("Grimmory as the plugin reaches it, e.g. http://grimmory:6060"),
        Setting::new("username", "Username", SettingKind::Text)
            .example("palantarr")
            .required()
            .describe("Grimmory username for JWT login (/api/v1/auth/login)"),
        Setting::new("password", "Password", SettingKind::Secret).required().describe("Password for that login"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://grimmory.example")
            .describe("Grimmory as your browser reaches it, for Read links"),
        media_root_setting("Grimmory", "/books", "rescans only the library holding it", "every library is rescanned"),
    ]
}

/// The settings, as one call uses them.
#[derive(Clone)]
pub struct Config {
    url: String,
    username: String,
    password: String,
    public_url: Option<String>,
    media_root: Option<String>,
}

impl Config {
    fn now() -> Result<Config, PluginError> {
        let Account { url, username, password, public_url } = Account::now()?;
        let media_root = media_root(&runtime::settings()).map(str::to_owned);
        Ok(Config { url, username, password, public_url, media_root })
    }
}

/// One of Grimmory's libraries, and its folders.
#[derive(Deserialize)]
pub struct LibraryDto {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    paths: Vec<LibraryPath>,
}

#[derive(Deserialize)]
pub struct LibraryPath {
    #[serde(default)]
    path: String,
}

impl Shelf for LibraryDto {
    fn name(&self) -> &str {
        &self.name
    }

    fn folders(&self) -> Vec<&str> {
        self.paths.iter().map(|p| p.path.as_str()).collect()
    }
}

/// Grimmory picks up a title that arrived in the library holding its
/// folder, or without `mediaRoot` in every library.
#[async_trait]
impl Rescans for Grimmory {
    type Library = LibraryDto;

    async fn scan(&self, c: &Config, library: &LibraryDto, _: Option<&str>) -> Result<(), PluginError> {
        let path = format!("libraries/{}/refresh", library.id);
        let resp = self.send_as(c, http::Method::Put, &path, &[]).await?;
        resp.error_for_status().map(drop).map_err(PluginError::upstream)
    }
}

palantarr_media_server::arrivals_by_rescan!(Grimmory, |c| c.media_root.as_deref());

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenResponse {
    #[serde(alias = "token")]
    access_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookDto {
    id: i64,
    #[serde(default)]
    title: Option<String>,
    library_name: Option<String>,
    added_on: Option<DateTime<Utc>>,
    read_status: Option<String>,
    primary_file: Option<BookFile>,
    metadata: Option<BookMetadata>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookFile {
    #[serde(default)]
    book_type: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookMetadata {
    title: Option<String>,
    publisher: Option<String>,
    description: Option<String>,
    series_name: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    categories: Vec<String>,
    goodreads_rating: Option<f64>,
    hardcover_rating: Option<f64>,
    amazon_rating: Option<f64>,
    audiobook_metadata: Option<Value>,
    comic_metadata: Option<Value>,
    isbn13: Option<String>,
    isbn10: Option<String>,
    asin: Option<String>,
    audible_id: Option<String>,
    hardcover_book_id: Option<String>,
}

impl BookMetadata {
    /// Its catalogue ids, by scheme, as a `media_type`: an audiobook's ASIN
    /// is its Audible one. Not its Comic Vine id: an issue's, where the
    /// scheme is a series'.
    fn external_ids(&self, media_type: &str) -> BTreeMap<String, String> {
        use palantarr_titles::scheme;
        let asin = if media_type == AUDIOBOOK { &self.audible_id } else { &self.asin };
        [
            (scheme::ISBN, self.isbn13.as_ref().or(self.isbn10.as_ref())),
            (scheme::ASIN, asin.as_ref()),
            (scheme::HARDCOVER, self.hardcover_book_id.as_ref()),
        ]
        .into_iter()
        .filter_map(|(scheme, id)| {
            let id = id.map(|id| id.trim()).filter(|id| !id.is_empty())?;
            Some((scheme.to_owned(), id.to_owned()))
        })
        .collect()
    }
}

/// Whether the account has read it, as Grimmory says.
fn read_status() -> Field {
    Field::new("read_status", "Read status", FieldKind::Enum).personal()
}

fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::collection(),
        Field::publisher(),
        Field::new("library", "Library", FieldKind::Enum),
        read_status(),
        Field::genre(),
        Field::rating(),
    ]
}

fn is_manga(b: &BookDto) -> bool {
    if b.library_name.as_deref().is_some_and(|l| l.to_ascii_lowercase().contains("manga")) {
        return true;
    }
    b.metadata.as_ref().is_some_and(|m| m.categories.iter().any(|c| c.to_ascii_lowercase().contains("manga")))
}

fn media_type_of(b: &BookDto) -> &'static str {
    if let Some(m) = &b.metadata {
        if m.audiobook_metadata.is_some() {
            return AUDIOBOOK;
        }
        if m.comic_metadata.is_some() {
            return if is_manga(b) { MANGA } else { COMIC };
        }
    }
    if is_manga(b) {
        return MANGA;
    }
    if let Some(pf) = &b.primary_file {
        if let Some(bt) = pf.book_type.as_deref() {
            let u = bt.to_ascii_uppercase();
            if u == "CBX" || u == "CBZ" || u == "CBR" {
                return COMIC;
            }
            if u.contains("AUDIO") || u == "M4B" || u == "MP3" {
                return AUDIOBOOK;
            }
        }
        if let Some(name) = pf.file_name.as_deref() {
            let l = name.to_ascii_lowercase();
            if l.ends_with(".cbz") || l.ends_with(".cbr") || l.ends_with(".cb7") {
                return COMIC;
            }
            if l.ends_with(".m4b") || l.ends_with(".mp3") {
                return AUDIOBOOK;
            }
        }
    }
    BOOK
}

fn title_of(b: &BookDto) -> String {
    b.metadata
        .as_ref()
        .and_then(|m| m.title.as_deref())
        .or(b.title.as_deref())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("Untitled")
        .to_owned()
}

fn book_link(b: &BookDto, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/book/{}", b.id))
}

/// Its cover, streamed through the plugin (`book/<id>`).
fn cover_ref(b: &BookDto) -> Option<String> {
    Some(palantarr_sdk::image_ref(format!("book/{}", b.id)))
}

fn external_ids_of(b: &BookDto) -> BTreeMap<String, String> {
    b.metadata.as_ref().map(|m| m.external_ids(media_type_of(b))).unwrap_or_default()
}

fn to_item(b: &BookDto, public_url: Option<&str>) -> Item {
    let mut f = BTreeMap::new();
    let mut subtitle = None;
    let mut overview = None;
    if let Some(m) = &b.metadata {
        if !m.authors.is_empty() {
            subtitle = Some(m.authors.join(", "));
            f.insert("author".into(), json!(m.authors));
        }
        if let Some(s) = m.series_name.as_deref().filter(|s| !s.is_empty()) {
            f.insert("collection".into(), json!([s]));
        }
        if let Some(p) = m.publisher.as_deref().filter(|p| !p.is_empty()) {
            f.insert("publisher".into(), json!([p]));
        }
        if !m.categories.is_empty() {
            f.insert("genre".into(), json!(m.categories));
        }
        if let Some(r) = m.hardcover_rating.or(m.goodreads_rating).or(m.amazon_rating).filter(|r| *r > 0.0) {
            f.insert("rating".into(), json!(palantarr_sdk::rounded(r, 1)));
        }
        overview = m.description.clone().filter(|d| !d.is_empty());
    }
    if let Some(lib) = b.library_name.as_deref().filter(|l| !l.is_empty()) {
        f.insert("library".into(), json!(lib));
    }
    if let Some(rs) = b.read_status.as_deref().filter(|s| !s.is_empty()) {
        f.insert("read_status".into(), json!(rs));
    }
    Item {
        id: b.id.to_string(),
        media_type: media_type_of(b).into(),
        title: title_of(b),
        subtitle,
        overview,
        image: cover_ref(b),
        link: book_link(b, public_url),
        available: true,
        added_at: b.added_on,
        content_rating: None,
        fields: f,
        external_ids: external_ids_of(b),
        ..Default::default()
    }
}

fn to_calendar(b: &BookDto, start: NaiveDate, end: NaiveDate, public_url: Option<&str>) -> Option<CalendarEntry> {
    let at = b.added_on?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    Some(CalendarEntry {
        id: format!("added:{}", b.id),
        media_type: media_type_of(b).into(),
        title: title_of(b),
        subtitle: b.metadata.as_ref().filter(|m| !m.authors.is_empty()).map(|m| m.authors.join(", ")),
        label: "Added to Grimmory".into(),
        at,
        all_day: true,
        available: true,
        image: cover_ref(b),
        link: book_link(b, public_url),
        content_rating: None,
        external_ids: external_ids_of(b),
    })
}

impl Grimmory {
    async fn login(&self, c: &Config) -> Result<String, PluginError> {
        let resp = admitted(
            self.http
                .post(format!("{}/api/v1/auth/login", c.url))
                .json(&json!({ "username": c.username, "password": c.password }))
                .map_err(PluginError::upstream)?
                .send()
                .await
                .map_err(PluginError::upstream)?,
            "Grimmory refused the username or password",
        )?;
        let tok: TokenResponse = body(resp, "login response")?;
        if let Ok(mut guard) = self.token.lock() {
            *guard = Some(tok.access_token.clone());
        }
        Ok(tok.access_token)
    }

    async fn bearer(&self, c: &Config) -> Result<String, PluginError> {
        if let Ok(guard) = self.token.lock()
            && let Some(t) = guard.clone()
        {
            return Ok(t);
        }
        self.login(c).await
    }

    /// `GET /api/v1/{path}` signed in ([`Self::send_as`]).
    async fn send(&self, c: &Config, path: &str, query: &[(&str, String)]) -> Result<http::Response, PluginError> {
        self.send_as(c, http::Method::Get, path, query).await
    }

    /// `/api/v1/{path}`, asked with `method`, signed in, logging in again
    /// once if the token has lapsed.
    async fn send_as(
        &self,
        c: &Config,
        method: http::Method,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<http::Response, PluginError> {
        let tok = self.bearer(c).await?;
        let url = format!("{}/api/v1/{path}", c.url);
        let send = |t: String| self.http.request(method, url.clone()).bearer_auth(t).query_pairs(query).send();
        let mut resp = send(tok).await.map_err(PluginError::upstream)?;
        if matches!(resp.status(), 401 | 403) {
            let fresh = self.login(c).await?;
            resp = send(fresh).await.map_err(PluginError::upstream)?;
        }
        Ok(resp)
    }
}

/// `GET /api/v1/{path}` signed in, read as JSON.
#[async_trait]
impl Gets for Grimmory {
    async fn get<T: DeserializeOwned + Send>(
        &self,
        c: &Config,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, PluginError> {
        body(self.send(c, path, query).await?, "response")
    }
}

impl Configured for Grimmory {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Config::now()
    }
}

#[async_trait]
impl Views for Grimmory {
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let books: Vec<BookDto> = self.get(c, "books", &[]).await?;
        Ok(books.iter().map(|b| to_item(b, c.public_url.as_deref())).filter(|i| q.wants_media(&i.media_type)).collect())
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let books: Vec<BookDto> = self.get(c, "books", &[]).await?;
        Ok(books.iter().filter_map(|b| to_calendar(b, q.start, q.end, c.public_url.as_deref())).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let books: Vec<BookDto> = self.get(c, "books", &[]).await?;
        Ok(held(
            books
                .iter()
                .map(|b| to_item(b, c.public_url.as_deref()))
                .filter(|i| q.wants_media(&i.media_type) && q.matches(&[Some(&i.title), i.subtitle.as_deref()]))
                .take(30),
        ))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let mut books: Vec<BookDto> = self.get(c, "books", &[]).await?;
        books.sort_by_key(|a| std::cmp::Reverse(a.added_on));
        Ok(books
            .iter()
            .take(n)
            .map(|b| ListItem {
                title: title_of(b),
                subtitle: b
                    .metadata
                    .as_ref()
                    .filter(|m| !m.authors.is_empty())
                    .map(|m| m.authors.join(", "))
                    .or_else(|| Some(media_type_of(b).into())),
                image: cover_ref(b),
                link: book_link(b, c.public_url.as_deref()),
                at: b.added_on,
                item: Some(to_item(b, c.public_url.as_deref()).into()),
            })
            .collect())
    }

    /// A book's cover, for `book/<id>`: `None` for another ref or one
    /// Grimmory hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("book/").and_then(|id| id.parse::<u64>().ok()) else {
            return Ok(None);
        };
        let resp = self.send(c, &format!("media/book/{id}/thumbnail"), &[]).await?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

#[async_trait]
impl Datasets for Grimmory {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "books" {
            return Err(PluginError::Unsupported);
        }
        let books: Vec<BookDto> = self.get(c, "books", &[]).await?;
        let rows = books
            .iter()
            .map(|b| {
                let library = b.library_name.as_deref().filter(|s| !s.is_empty()).unwrap_or("Default");
                let read_status = b.read_status.as_deref().filter(|s| !s.is_empty()).unwrap_or("UNREAD");
                let authors: Vec<&str> =
                    b.metadata.as_ref().map(|m| m.authors.iter().map(String::as_str).collect()).unwrap_or_default();
                let rating = b
                    .metadata
                    .as_ref()
                    .and_then(|m| m.hardcover_rating.or(m.goodreads_rating).or(m.amazon_rating))
                    .filter(|r| *r > 0.0)
                    .map(|r| palantarr_sdk::rounded(r, 1));
                let mut row = BTreeMap::from([
                    ("title".into(), json!(title_of(b))),
                    ("media_type".into(), json!(media_type_of(b))),
                    ("library".into(), json!(library)),
                    ("read_status".into(), json!(read_status)),
                    ("author".into(), json!(authors)),
                ]);
                if let Some(r) = rating {
                    row.insert("rating".into(), json!(r));
                }
                row
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Grimmory: Artwork, Watching, Assets, Requests, Brokered, Jobs);

#[async_trait]
impl Integration for Grimmory {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(
                &[
                    (BOOK, "Books", palantarr_sdk::icon::BOOK, Field::genre()),
                    (AUDIOBOOK, "Audiobooks", palantarr_sdk::icon::HEADPHONES, Field::genre()),
                    (COMIC, "Comics", palantarr_sdk::icon::SPEECH, Field::publisher()),
                    (MANGA, "Manga", palantarr_sdk::icon::PANELS, Field::genre()),
                ],
                &fields(),
            ),
            offers: offers(&[service::LIBRARY, service::CALENDAR, service::SEARCH], &[]),
            fills: vec![recent_fill("Recently added (Grimmory)", 22)],
            settings: settings(),
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("Grimmory")],
            datasets: vec![Dataset {
                id: "books".into(),
                label: "Grimmory library".into(),
                description: Some(
                    "Books, audiobooks and comics in Grimmory with shelf library and reading status.".into(),
                ),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::new("library", "Library", FieldKind::Enum),
                    read_status(),
                    Field::author(),
                    Field::rating(),
                ],
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "grimmory-read-status".into(),
                    name: "Grimmory reading progress".into(),
                    description: Some("Breakdown of books by reading status in Grimmory.".into()),
                    spec: json!({
                        "render": "pie",
                        "series": [{
                            "label": "Titles",
                            "source": "dataset:grimmory-integration:books",
                            "metric": { "kind": "count" },
                            "group_by": "read_status",
                            "filters": []
                        }]
                    }),
                    personal: true,
                    ..Default::default()
                },
                PluginReport {
                    id: "grimmory-by-library".into(),
                    name: "Grimmory titles by library".into(),
                    description: Some("Count of titles in each Grimmory library.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Titles",
                            "source": "dataset:grimmory-integration:books",
                            "metric": { "kind": "count" },
                            "group_by": "library",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Grimmory", "Grimmory shows your books, audiobooks, comics and manga in palantarr."),
                Doc::administering("Grimmory", "Books, audiobooks and comics from Grimmory."),
            ],
            ..manifest("grimmory-integration", "Grimmory", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.login(c).await, |_| "Grimmory authenticated")
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Grimmory>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::events::MediaAvailable;

    use super::*;

    /// A Grimmory at `url`, signed in to as `username`.
    fn config(url: &str, username: &str, password: &str) -> Config {
        Config {
            url: url.into(),
            username: username.into(),
            password: password.into(),
            public_url: None,
            media_root: None,
        }
    }

    #[tokio::test]
    async fn a_title_that_arrived_rescans_the_library_holding_it() {
        use palantarr_sdk::{
            EmitEvent,
            testing::{Answer, Upstream},
        };
        let up = Upstream::start(|asked| {
            if asked.is("POST", "/api/v1/auth/login") {
                Answer::json(json!({"accessToken": "tok"}))
            } else if asked.header("authorization") != Some("Bearer tok") {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/libraries") {
                Answer::json(json!([
                    {"id": 1, "name": "Books", "paths": [{"id": 1, "path": "/books/ebooks"}]},
                    {"id": 2, "name": "Comics", "paths": [{"id": 2, "path": "/books/comics"}, {"id": 3, "path": "/more"}]}
                ]))
            } else if asked.method == "PUT" && asked.path.ends_with("/refresh") {
                Answer::status(204)
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Grimmory::default();
        assert_eq!(plugin.manifest().subscriptions, [MEDIA_AVAILABLE]);
        let arrived = MediaAvailable { title: "Saga".into(), dir: Some("comics/Saga".into()), ..Default::default() };
        let event = |media_type| EmitEvent::of(MEDIA_AVAILABLE, media_type, "1", &arrived).stamped("1".into(), "a");
        assert!(event("music").arrived(&plugin.manifest()).is_none(), "not a book");
        let (comic, _) = event(COMIC).arrived(&plugin.manifest()).unwrap();
        let refreshed = |up: &Upstream| -> Vec<String> {
            up.asked().into_iter().filter(|a| a.method == "PUT").map(|a| a.path).collect()
        };

        // With the media root, the library holding its folder.
        let rooted = Config { media_root: Some("/books".into()), ..config(up.url(), "u", "p") };
        plugin.arrived(&rooted, &comic, COMIC).await.unwrap();
        assert_eq!(refreshed(&up), ["/api/v1/libraries/2/refresh"]);

        // Without one, every library.
        plugin.arrived(&config(up.url(), "u", "p"), &comic, COMIC).await.unwrap();
        assert_eq!(refreshed(&up)[1..], ["/api/v1/libraries/1/refresh", "/api/v1/libraries/2/refresh"]);
    }

    #[test]
    fn distinguishes_books_comics_and_audiobooks() {
        let ebook: BookDto = serde_json::from_value(json!({
            "id": 1,
            "libraryName": "Books",
            "readStatus": "READING",
            "primaryFile": {"bookType": "EPUB", "fileName": "dune.epub"},
            "metadata": {"title": "Dune", "authors": ["Frank Herbert"], "seriesName": "Dune", "hardcoverRating": 4.64,
                         "isbn13": "9780441172719", "isbn10": "0441172717", "asin": "B00B7NPRY8",
                         "hardcoverBookId": "312460", "goodreadsId": "44767458", "audibleId": "B002V1OF70"}
        }))
        .unwrap();
        let comic: BookDto = serde_json::from_value(json!({
            "id": 2,
            "primaryFile": {"bookType": "CBX", "fileName": "saga-01.cbz"},
            "metadata": {"title": "Saga Vol. 1", "isbn10": "1607066017", "comicvineId": "4000-123456"}
        }))
        .unwrap();
        let audio: BookDto = serde_json::from_value(json!({
            "id": 3,
            "primaryFile": {"fileName": "hobbit.m4b"},
            "metadata": {"title": "The Hobbit", "audiobookMetadata": {}, "asin": "B007978NPG", "audibleId": "B0099RKRTY"}
        }))
        .unwrap();
        let manga: BookDto = serde_json::from_value(json!({
            "id": 4,
            "libraryName": "Manga",
            "primaryFile": {"bookType": "CBX", "fileName": "berserk-01.cbz"},
            "metadata": {"title": "Berserk Vol. 1"}
        }))
        .unwrap();
        let i1 = to_item(&ebook, Some("https://grimmory.example"));
        assert_eq!(i1.media_type, "book");
        assert_eq!(i1.fields["rating"], 4.6);
        assert_eq!(i1.link.as_deref(), Some("https://grimmory.example/book/1"));
        let ids = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        assert_eq!(
            i1.external_ids,
            ids(&[("isbn", "9780441172719"), ("asin", "B00B7NPRY8"), ("hardcover", "312460")]),
            "an ISBN-13 before an ISBN-10"
        );
        assert_eq!(to_item(&comic, None).external_ids, ids(&[("isbn", "1607066017")]));
        assert_eq!(to_item(&audio, None).external_ids, ids(&[("asin", "B0099RKRTY")]), "an audiobook's is Audible's");
        assert_eq!(media_type_of(&comic), "comic");
        assert_eq!(media_type_of(&audio), "audiobook");
        assert_eq!(media_type_of(&manga), "manga");
    }

    #[test]
    fn a_books_authors_series_publisher_and_categories_are_its_tags() {
        let book: BookDto = serde_json::from_value(json!({
            "id": 5,
            "metadata": {"title": "The Lantern Road", "authors": ["Ann One", "Bo Two"], "seriesName": "Lanterns",
                         "publisher": "Hollow Press", "categories": ["Fantasy"]}
        }))
        .unwrap();
        let f = to_item(&book, None).fields;
        assert_eq!(f["author"], json!(["Ann One", "Bo Two"]));
        assert_eq!(f["collection"], json!(["Lanterns"]));
        assert_eq!(f["publisher"], json!(["Hollow Press"]));
        assert_eq!(f["genre"], json!(["Fantasy"]));
        let declared = fields();
        assert!(f.keys().all(|k| declared.iter().any(|d| d.id == *k)), "{f:?}");
        for tag in [Field::author(), Field::collection(), Field::publisher(), Field::genre()] {
            assert!(declared.contains(&tag), "{tag:?}");
        }
    }

    #[test]
    fn manifest_and_docs_are_valid() {
        let g = Grimmory::default();
        assert!(g.manifest().problems().is_empty());
        assert!(g.doc_file("README.md").is_some());
        assert!(g.doc_file("nope.md").is_none());
    }

    #[tokio::test]
    async fn jwt_login_retry_and_endpoints_work_end_to_end() {
        use palantarr_sdk::testing::{Answer, Upstream};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let logins = Arc::new(AtomicUsize::new(0));
        let logins_srv = logins.clone();
        let up = Upstream::start(move |asked| {
            let auth = asked.header("authorization").unwrap_or_default().to_ascii_lowercase();
            if asked.is("POST", "/api/v1/auth/login") {
                if asked.text().contains(r#""password":"secret""#) {
                    let count = logins_srv.fetch_add(1, Ordering::SeqCst) + 1;
                    Answer::json(json!({"accessToken": format!("tok-{count}")}))
                } else {
                    Answer::status(401)
                }
            } else if auth == "bearer tok-2" || auth == "bearer tok-1" {
                Answer::json(json!([
                    {"id":1,"addedOn":"2026-11-20T00:00:00Z","primaryFile":{"bookType":"EPUB"},"metadata":{"title":"Dune","authors":["Frank Herbert"]}},
                    {"id":2,"addedOn":"2026-10-01T00:00:00Z","primaryFile":{"bookType":"CBX"},"metadata":{"title":"Saga","authors":["Brian K. Vaughan"]}}
                ]))
            } else {
                Answer::status(401)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = Grimmory::default();
        let cfg = Config { public_url: Some("https://grimmory.example".into()), ..config(&url, "admin", "secret") };

        // Pre-seed a stale token to verify automatic re-login on 401.
        *plugin.token.lock().unwrap() = Some("stale".into());
        let lib = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(lib.len(), 2);
        assert_eq!(logins.load(Ordering::SeqCst), 1);

        let comics = plugin.library(&cfg, LibraryQuery::of("comic")).await.unwrap();
        assert_eq!(comics.len(), 1);
        assert_eq!(comics[0].title, "Saga");

        let entry = palantarr_sdk::testing::one_dated(&plugin, &cfg, CalendarQuery::month(2026, 11).unwrap()).await;
        assert_eq!(entry.title, "Dune");

        let hits = plugin.search(&cfg, SearchQuery::new("herbert")).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].item.title, "Dune");

        let FillData::List { items } = plugin.fill(&cfg, "recent", Default::default()).await.unwrap() else {
            panic!("expected list")
        };
        assert_eq!(items[0].title, "Dune");
        assert!(matches!(plugin.fill(&cfg, "nope", Default::default()).await, Err(PluginError::BadRequest(_))));

        let ds = plugin.dataset(&cfg, "books").await.unwrap();
        assert_eq!(ds.rows.len(), 2);
        assert_eq!(ds.rows[0]["media_type"], "book");
        assert_eq!(ds.rows[1]["media_type"], "comic");
        assert!(matches!(plugin.dataset(&cfg, "nope").await, Err(PluginError::Unsupported)));

        assert!(plugin.check_upstream(&cfg).await.ok);
        let bad_cfg = config(&url, "admin", "wrong");
        assert!(!plugin.check_upstream(&bad_cfg).await.ok);
    }

    #[tokio::test]
    async fn a_books_cover_is_streamed_through_the_plugin_signed_in() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            let signed_in = asked.header("authorization") == Some("Bearer tok");
            if asked.is("POST", "/api/v1/auth/login") {
                Answer::json(json!({"accessToken": "tok"}))
            } else if !signed_in {
                Answer::status(401)
            } else if asked.is("GET", "/api/v1/media/book/1/thumbnail") {
                Answer::text("image/jpeg", "COVER").with_header("etag", "\"c1\"")
            } else if asked.path == "/api/v1/books" {
                Answer::json(json!([{"id":1,"addedOn":"2026-03-01T12:00:00Z","metadata":{"title":"Dune"}}]))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let plugin = Grimmory::default();
        let cfg = config(up.url(), "u", "p");
        let items = plugin.library(&cfg, LibraryQuery::default()).await.unwrap();
        assert_eq!(items[0].image.as_deref(), Some("plugin-image:book/1"));
        assert!(items[0].added_at.is_some(), "when it came in");

        let img = plugin.image(&cfg, "book/1", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"COVER".as_slice()));
        assert_eq!(img.etag.as_deref(), Some("\"c1\""));
        assert!(plugin.image(&cfg, "book/2", ImageSize::Card).await.unwrap().is_none(), "none upstream");
        assert!(plugin.image(&cfg, "book/../1", ImageSize::Card).await.unwrap().is_none());
        assert!(plugin.image(&cfg, "series/1", ImageSize::Card).await.unwrap().is_none());
    }
}
