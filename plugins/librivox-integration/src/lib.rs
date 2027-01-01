//! palantarr-plugin-librivox-integration: zero-config public-domain audiobooks
//! via the official LibriVox API (`https://librivox.org/api/feed/audiobooks/`).
//!
//! Declares the `audiobook` media type, supports `library`, `search`, `lookup`,
//! `request` (handing off `url_zip_file` to brokered `download.submit` tag
//! `"http"`), and the brokered `discover` capability (the `recent`
//! list for `plugins/activity`; LibriVox ranks nothing, so no `popular`).

use palantarr_sdk::integration::{Assets, Configured, Integration, Requests, Views, Watching};
use palantarr_titles::media_type::AUDIOBOOK;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, CheckOutcome, DiscoverItem, DiscoverList, DiscoverRequest, Discovered, DispatchMode,
    Doc, DownloadSubmitRequest, Field, FieldKind, Item, ItemRef, ItemStatus, LibraryQuery, Manifest, MediaAsset,
    MediaType, NeededCapability, OfferedCapability, PluginCheck, RequestOutcome, RequestStatus, SearchQuery,
    SearchResult, Setting, SettingKind, TtlCache, downloads, http,
    runtime::{self, AssetSource, Kept, PluginError, asset_parts},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ID: &str = "librivox-integration";
/// The `external_ids` scheme of a recording's id: only this plugin names it.
const LIBRIVOX: &str = "librivox";
const SAVED: Kept<LibriVoxBook> = Kept::new("saved-audiobooks");
const DEFAULT_URL: &str = "https://librivox.org";
const DEFAULT_USER_AGENT: &str = "palantarr-librivox-integration/0.1";
/// How long a book's chapters are kept: a player asks for each chapter
/// again with every Range it reads.
const CHAPTERS_TTL: Duration = Duration::from_secs(600);
/// How many books' chapters: a long one has hundreds.
const BOOKS_KEPT: usize = 100;
/// How long a book's feed is waited for. Natively the read is its own task,
/// so it outlasts a caller that gives up sooner and still fills the cache.
#[cfg(not(target_arch = "wasm32"))]
const FEED_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(target_arch = "wasm32")]
const FEED_TIMEOUT: Duration = http::UPSTREAM_TIMEOUT;

/// A book's feed being read: every call for that book waits on the one read.
#[cfg(not(target_arch = "wasm32"))]
type Reading = tokio::sync::watch::Receiver<Option<Result<Arc<Vec<Chapter>>, String>>>;

/// Public-domain audiobooks plugin backed by the official LibriVox JSON API.
#[derive(Clone)]
pub struct LibriVox {
    http: http::Client,
    /// A book's chapters, by its feed's URL.
    chapters: TtlCache<String, Arc<Vec<Chapter>>>,
    /// The feeds being read now, by URL.
    #[cfg(not(target_arch = "wasm32"))]
    reading: Arc<std::sync::Mutex<std::collections::HashMap<String, Reading>>>,
}

impl Default for LibriVox {
    fn default() -> Self {
        Self {
            http: http::Client::default(),
            chapters: TtlCache::new(CHAPTERS_TTL, BOOKS_KEPT),
            #[cfg(not(target_arch = "wasm32"))]
            reading: Arc::default(),
        }
    }
}

/// One chapter of a recording: an item of its RSS feed.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Chapter {
    title: String,
    url: String,
    size: Option<u64>,
}

/// Resolved runtime configuration for LibriVox.
#[derive(Clone, Debug)]
pub struct Config {
    /// Where LibriVox is: its API and its books' feeds are under it.
    pub url: String,
    pub language: Option<String>,
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { url: DEFAULT_URL.into(), language: None, user_agent: DEFAULT_USER_AGENT.into() }
    }
}

impl Config {
    pub fn now() -> Self {
        let s = runtime::settings();
        Self {
            url: s.text("url").unwrap_or(DEFAULT_URL).trim_end_matches('/').to_owned(),
            language: s.text("language").map(str::to_owned),
            user_agent: s.text("userAgent").unwrap_or(DEFAULT_USER_AGENT).to_owned(),
        }
    }
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "LibriVox URL", SettingKind::Url)
            .default_value(DEFAULT_URL)
            .describe("LibriVox, or a mirror of it: its API and its books' feeds are under it"),
        Setting::new("language", "Language filter", SettingKind::Text)
            .example("English")
            .describe("Optional language filter, e.g. English, French, German"),
        Setting::new("userAgent", "User-Agent", SettingKind::Text)
            .default_value(DEFAULT_USER_AGENT)
            .describe("Generic User-Agent sent with LibriVox API requests"),
    ]
}

#[derive(Debug, Deserialize)]
struct BooksEnvelope {
    #[serde(default)]
    books: Vec<LibriVoxBook>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibriVoxBook {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub url_librivox: Option<String>,
    #[serde(default)]
    pub url_zip_file: Option<String>,
    #[serde(default)]
    pub url_iarchive: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub copyright_year: Option<String>,
    #[serde(default)]
    pub num_sections: Option<Value>,
    #[serde(default)]
    pub totaltime: Option<String>,
    #[serde(default)]
    pub totaltimesecs: Option<u64>,
    #[serde(default)]
    pub authors: Vec<LibriVoxAuthor>,
    #[serde(default)]
    pub genres: Vec<LibriVoxGenre>,
    /// Its sections, for who reads each (`extended=1`).
    #[serde(default)]
    pub sections: Vec<LibriVoxSection>,
}

/// A section of a recording: only who reads it is kept.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibriVoxSection {
    #[serde(default)]
    pub readers: Vec<LibriVoxReader>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibriVoxReader {
    #[serde(default)]
    pub display_name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibriVoxAuthor {
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibriVoxGenre {
    #[serde(default)]
    pub name: String,
}

fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::new("language", "Language", FieldKind::Enum),
        Field::runtime(),
        Field::new("sections", "Sections", FieldKind::Number),
        Field::new("licence", "Licence", FieldKind::Text),
        Field::genre(),
        Field::narrator(),
    ]
}

/// Who reads its sections, each once, in the order they first read.
fn reader_names(sections: &[LibriVoxSection]) -> Vec<&str> {
    palantarr_sdk::distinct(sections.iter().flat_map(|s| &s.readers).map(|r| r.display_name.as_str()))
}

/// Each author's name, first then last.
fn author_names(authors: &[LibriVoxAuthor]) -> Vec<String> {
    authors
        .iter()
        .map(|a| format!("{} {}", a.first_name.trim(), a.last_name.trim()).trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_sections(v: Option<&Value>) -> Option<u64> {
    match v {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn parse_year(raw: Option<&str>) -> Option<i32> {
    raw.map(str::trim).and_then(|s| s.parse::<i32>().ok()).filter(|&y| y > 0 && y < 3000)
}

/// A description's text, its whitespace one space.
fn strip_html(raw: &str) -> String {
    palantarr_sdk::collapse_whitespace(&palantarr_xml::html_text(raw))
}

fn non_empty(opt: Option<&str>) -> Option<String> {
    opt.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// The book's ZIP as a URL: LibriVox gives some unescaped (an Archive
/// bundle's `formats=64KBPS MP3`), which no downloader takes as they are.
fn zip_of(b: &LibriVoxBook) -> Option<String> {
    url::Url::parse(&non_empty(b.url_zip_file.as_deref())?).ok().map(String::from)
}

/// An available answer saying `what`, naming the ZIP where there is one.
fn available(what: &str, zip: Option<&str>) -> RequestOutcome {
    RequestOutcome {
        status: RequestStatus::Available,
        message: Some(match zip {
            Some(zip) => format!("{what} (ZIP: {zip})"),
            None => what.into(),
        }),
    }
}

/// The Archive item an `archive.org/details/<identifier>` link names.
fn archive_identifier(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("archive.org/details/")?;
    let id = rest.split(['/', '?', '#']).next().unwrap_or_default().trim();
    (!id.is_empty()).then(|| id.to_owned())
}

/// The ids a recording names: its own, and its Archive item's.
fn ids_of(b: &LibriVoxBook) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    if !b.id.is_empty() {
        ids.insert(LIBRIVOX.into(), b.id.clone());
    }
    if let Some(id) = b.url_iarchive.as_deref().and_then(archive_identifier) {
        ids.insert(palantarr_titles::scheme::IARCHIVE.into(), id);
    }
    ids
}

fn to_item(b: &LibriVoxBook) -> Item {
    let authors = author_names(&b.authors);
    let author = authors.join(", ");
    let language = non_empty(b.language.as_deref());
    let runtime = non_empty(b.totaltime.as_deref());
    let sections = parse_sections(b.num_sections.as_ref());
    let genres: Vec<String> = b.genres.iter().map(|g| g.name.trim().to_owned()).filter(|s| !s.is_empty()).collect();

    let mut f = BTreeMap::new();
    if !authors.is_empty() {
        f.insert("author".into(), json!(authors));
    }
    if let Some(lang) = &language {
        f.insert("language".into(), json!(lang));
    }
    if let Some(secs) = b.totaltimesecs.filter(|s| *s > 0) {
        f.insert("runtime".into(), json!((secs + 30) / 60));
    }
    if let Some(sec) = sections {
        f.insert("sections".into(), json!(sec));
    }
    f.insert("licence".into(), json!("Public Domain"));
    if !genres.is_empty() {
        f.insert("genre".into(), json!(genres));
    }
    let narrators = reader_names(&b.sections);
    if !narrators.is_empty() {
        f.insert("narrator".into(), json!(narrators));
    }
    if let Some(zip) = zip_of(b) {
        f.insert("download_url".into(), json!(zip));
    }

    let overview = b.description.as_deref().map(strip_html).filter(|s| !s.is_empty());

    let mut sub_parts = Vec::new();
    if !author.is_empty() {
        sub_parts.push(author);
    }
    if let Some(rt) = runtime {
        sub_parts.push(rt);
    }

    Item {
        id: b.id.clone(),
        media_type: AUDIOBOOK.into(),
        title: if b.title.trim().is_empty() { format!("LibriVox #{}", b.id) } else { b.title.trim().to_owned() },
        subtitle: (!sub_parts.is_empty()).then(|| sub_parts.join(" · ")),
        overview,
        image: None,
        link: non_empty(b.url_librivox.as_deref()).or_else(|| non_empty(b.url_iarchive.as_deref())),
        available: true,
        asset_types: vec!["audio/mpeg".into()],
        content_rating: None,
        external_ids: ids_of(b),
        fields: f,
        ..Default::default()
    }
}

fn to_discover_item(b: &LibriVoxBook, in_library: bool) -> DiscoverItem {
    let authors = author_names(&b.authors);
    let author = authors.join(", ");
    DiscoverItem {
        id: b.id.clone(),
        media_type: AUDIOBOOK.into(),
        title: b.title.trim().to_owned(),
        external_ids: ids_of(b),
        in_library,
        subtitle: (!author.is_empty()).then_some(author),
        year: parse_year(b.copyright_year.as_deref()),
        overview: b.description.as_deref().map(strip_html).filter(|s| !s.is_empty()),
        link: non_empty(b.url_librivox.as_deref()),
        ..Default::default()
    }
}

fn matches_language(book: &LibriVoxBook, filter: Option<&str>) -> bool {
    let Some(want) = filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    book.language.as_deref().is_some_and(|l| {
        l.trim().eq_ignore_ascii_case(want) || l.to_ascii_lowercase().starts_with(&want.to_ascii_lowercase())
    })
}

impl LibriVox {
    async fn fetch_books(&self, cfg: &Config, params: &[(&str, String)]) -> Result<Vec<LibriVoxBook>, PluginError> {
        let mut query = vec![("format", "json".to_owned()), ("extended", "1".to_owned())];
        for (k, v) in params {
            query.push((*k, v.clone()));
        }
        let resp = self
            .http
            .get(format!("{}/api/feed/audiobooks", cfg.url))
            .query_pairs(&query)
            .header("user-agent", &cfg.user_agent)
            .send()
            .await
            .map_err(PluginError::upstream)?;
        // LibriVox returns 404 when no audiobooks match a filter.
        if resp.status() == 404 {
            return Ok(vec![]);
        }
        let resp = resp.error_for_status().map_err(PluginError::upstream)?;
        let env: BooksEnvelope =
            resp.json().map_err(|e| PluginError::Upstream(format!("unexpected LibriVox JSON response: {e}")))?;
        if env.books.is_empty() && env.error.is_some() {
            return Ok(vec![]);
        }
        Ok(env.books.into_iter().filter(|b| !b.id.is_empty() && matches_language(b, cfg.language.as_deref())).collect())
    }

    async fn fetch_by_id(&self, cfg: &Config, id: &str) -> Result<Option<LibriVoxBook>, PluginError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let books = self.fetch_books(cfg, &[("id", trimmed.to_owned())]).await?;
        Ok(books.into_iter().next())
    }
}

#[async_trait]
impl Watching for LibriVox {
    async fn discover(&self, cfg: &Config, payload: Value) -> Result<Value, PluginError> {
        let req = DiscoverRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
        if !req.wants_media(AUDIOBOOK) {
            return Ok(json!(Discovered::default()));
        }
        let limit = req.limit_or(12, 50);
        let mut lists = Vec::new();
        if req.wants_list("recent") {
            let books = self.fetch_books(cfg, &[("limit", limit.to_string())]).await?;
            let marked = SAVED.marked(books, |b| b.id.as_str()).await?;
            let items = marked.iter().map(|(b, saved)| to_discover_item(b, *saved)).collect();
            lists.push(DiscoverList { id: "recent".into(), label: "Recent audiobooks (LibriVox)".into(), items });
        }
        Ok(json!(Discovered { lists, ..Default::default() }))
    }
}

#[async_trait]
impl Requests for LibriVox {
    async fn request_status(&self, _c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        SAVED.available(items.into_iter().filter(|i| i.media_type == AUDIOBOOK).collect()).await
    }

    async fn request(&self, cfg: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        let found = async { Ok(self.fetch_by_id(cfg, &item.item_id).await?.map(|b| (b.id.clone(), b))) };
        let book = match SAVED.request(&self.manifest(), &item, found).await? {
            Ok(book) => book,
            Err(declined) => return Ok(declined),
        };
        let zip = zip_of(&book);
        // Without a server nothing is kept: the ZIP's link is the answer.
        let Some(h) = runtime::host() else {
            return Ok(available("Not saved: no palantarr server to keep it", zip.as_deref()));
        };
        if let Some(zip_url) = zip.clone() {
            let asked = DownloadSubmitRequest {
                url: zip_url,
                name: Some(format!("{}.zip", book.title.trim())),
                media_type: Some(AUDIOBOOK.into()),
                category: Some("audiobooks".into()),
                ..Default::default()
            };
            match downloads::submit(&h, Some(palantarr_sdk::protocol::HTTP), &asked).await {
                Ok(Some(ans)) => {
                    let dl_id = ans.get("id").and_then(Value::as_str).unwrap_or("queued");
                    return Ok(RequestOutcome {
                        status: RequestStatus::Requested,
                        message: Some(format!("Saved to LibriVox library and submitted to HTTP downloader ({dl_id})")),
                    });
                }
                Ok(None) => {}
                Err(why) => {
                    let what = format!("Saved to LibriVox library; not handed to a downloader: {why}");
                    return Ok(available(&what, zip.as_deref()));
                }
            }
        }
        Ok(available("Saved to LibriVox library", zip.as_deref()))
    }
}

#[async_trait]
impl Views for LibriVox {
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != AUDIOBOOK {
            return Ok(None);
        }
        Ok(self.fetch_by_id(c, id).await?.as_ref().map(to_item))
    }

    async fn library(&self, cfg: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(AUDIOBOOK) {
            return Ok(vec![]);
        }
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for b in SAVED.all().await? {
            if seen.insert(b.id.clone()) {
                items.push(to_item(&b));
            }
        }
        if items.is_empty() {
            let recent = self.fetch_books(cfg, &[("limit", "25".into())]).await?;
            for b in recent {
                if seen.insert(b.id.clone()) {
                    items.push(to_item(&b));
                }
            }
        }
        Ok(items)
    }

    async fn search(&self, cfg: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(AUDIOBOOK) {
            return Ok(vec![]);
        }
        let needle = q.q.trim();
        if needle.is_empty() {
            return Ok(vec![]);
        }
        let by_title = self.fetch_books(cfg, &[("title", format!("^{needle}")), ("limit", "25".into())]).await?;
        let by_author = self.fetch_books(cfg, &[("author", needle.to_owned()), ("limit", "15".into())]).await?;

        let mut seen = HashSet::new();
        let found = by_title.into_iter().chain(by_author).filter(|b| seen.insert(b.id.clone()));
        let marked = SAVED.marked(found, |b| b.id.as_str()).await?;
        Ok(marked.into_iter().map(|(b, in_library)| SearchResult { item: to_item(&b), in_library }).collect())
    }
}

impl Configured for LibriVox {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for LibriVox {
    fn manifest(&self) -> Manifest {
        let mut mt =
            MediaType::new(AUDIOBOOK, "Audiobooks").icon(palantarr_sdk::icon::HEADPHONES).browsed_by(Field::genre().id);
        mt.fields = fields();
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Source],
            id: ID.into(),
            name: "LibriVox".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![palantarr_titles::table::logged(mt)],
            offers: vec![
                OfferedCapability::new(service::LIBRARY).everyones(),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::LOOKUP),
                OfferedCapability::new(service::REQUEST),
                OfferedCapability::new(service::ASSETS),
                OfferedCapability::new(service::DISCOVER).media_type(AUDIOBOOK),
            ],
            needs: vec![
                NeededCapability::new(service::DOWNLOAD_SUBMIT)
                    .required()
                    .mode(DispatchMode::One)
                    .media_type(AUDIOBOOK)
                    .reason("Download requested LibriVox public-domain audiobook ZIP files"),
            ],
            allowed_hosts: vec!["librivox.org".into(), "www.archive.org".into(), "archive.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "LibriVox API reachable".into() }],
            docs: vec![
                Doc::operating("LibriVox", "LibriVox adds free public-domain audiobooks."),
                Doc::administering("LibriVox", "Public-domain audiobooks via the official LibriVox API."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, cfg: &Config) -> CheckOutcome {
        match self.fetch_books(cfg, &[("limit", "1".into())]).await {
            Ok(books) => {
                if let Some(first) = books.first() {
                    CheckOutcome::ok(format!("LibriVox API reachable (sample: \"{}\")", first.title))
                } else {
                    CheckOutcome::ok("LibriVox API reachable")
                }
            }
            Err(e) => CheckOutcome::failed(format!("LibriVox API unreachable: {e}")),
        }
    }
}

/// A recording's chapters, from its RSS feed: each item with an enclosure
/// on the web, in order. A feed that doesn't parse, or has no channel, is
/// an error.
fn parse_rss_chapters(xml: &str) -> Result<Vec<Chapter>, String> {
    let doc = palantarr_xml::parse(xml).map_err(|e| format!("unreadable LibriVox feed: {e}"))?;
    let channel = doc.find("channel").ok_or("a LibriVox feed without a channel")?;
    Ok(channel
        .elements()
        .filter(|e| e.name == "item")
        .filter_map(|item| {
            let enc = item.child("enclosure")?;
            let url =
                enc.attr("url").map(str::trim).filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
            let title = item
                .child("title")
                .map(|t| t.text().trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Chapter".into());
            let size = enc.attr("length").and_then(|s| s.trim().parse::<u64>().ok()).filter(|&n| n > 0);
            Some(Chapter { title, url: url.to_owned(), size })
        })
        .collect())
}

impl LibriVox {
    /// Book `book_id`'s chapters, read again once `CHAPTERS_TTL` has passed.
    async fn fetch_chapters(&self, cfg: &Config, book_id: &str) -> Result<Arc<Vec<Chapter>>, PluginError> {
        if book_id.is_empty() || !book_id.chars().all(|c| c.is_ascii_digit()) {
            return Err(PluginError::BadRequest(format!("invalid LibriVox book id {book_id:?}")));
        }
        let url = format!("{}/rss/{book_id}", cfg.url);
        if let Some(chapters) = self.chapters.get(&url) {
            return Ok(chapters);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let read = {
            let mut reading = self.reading_feed(cfg, book_id, url);
            let answered = reading.wait_for(Option::is_some).await;
            answered
                .map_err(|_| "the read of the book's feed ended without an answer".to_owned())
                .and_then(|r| (*r).clone().expect("waited for an answer"))
        };
        #[cfg(target_arch = "wasm32")]
        let read = self.read_feed(&cfg.user_agent, book_id, &url).await;
        read.map_err(PluginError::Upstream)
    }

    /// The read of `url` under way, or a new one started as its own task:
    /// the caller giving up doesn't stop it, and every caller shares it.
    #[cfg(not(target_arch = "wasm32"))]
    fn reading_feed(&self, cfg: &Config, book_id: &str, url: String) -> Reading {
        use palantarr_sdk::{sync::Locked, under_way::to_its_end};
        let mut reading = self.reading.locked();
        if let Some(chapters) = self.chapters.get(&url) {
            return tokio::sync::watch::channel(Some(Ok(chapters))).1;
        }
        if let Some(under_way) = reading.get(&url) {
            return under_way.clone();
        }
        let (tx, rx) = tokio::sync::watch::channel(None);
        reading.insert(url.clone(), rx.clone());
        let (me, user_agent, book_id) = (self.clone(), cfg.user_agent.clone(), book_id.to_owned());
        runtime::spawn(async move {
            let started = std::time::Instant::now();
            let read = to_its_end(me.read_feed(&user_agent, &book_id, &url)).await.unwrap_or_else(Err);
            me.reading.locked().remove(&url);
            if tx.send(Some(read.clone())).is_err() && read.is_ok() {
                palantarr_sdk::log::warn!(
                    book = book_id, host = host_of(&url), after = format!("{} ms", started.elapsed().as_millis());
                    "a LibriVox book's feed answered after its caller gave up: kept for the next"
                );
            }
        });
        rx
    }

    /// Reads book `book_id`'s feed at `url` and keeps its chapters; a
    /// failure is logged and not kept, so the next call asks again.
    async fn read_feed(&self, user_agent: &str, book_id: &str, url: &str) -> Result<Arc<Vec<Chapter>>, String> {
        let read = async {
            let resp = self
                .http
                .get(url)
                .header("User-Agent", user_agent)
                .timeout(FEED_TIMEOUT)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if resp.status() == 404 {
                return Ok(None);
            }
            let text = resp.error_for_status().map_err(|e| e.to_string())?.text();
            parse_rss_chapters(&text).map(|c| Some(Arc::new(c)))
        };
        match read.await {
            Ok(Some(chapters)) => {
                self.chapters.insert(url.to_owned(), chapters.clone());
                Ok(chapters)
            }
            Ok(None) => Ok(Arc::default()),
            Err(error) => {
                palantarr_sdk::log::warn!(book = book_id, host = host_of(url), error = error; "couldn't read a LibriVox book's feed");
                Err(error)
            }
        }
    }
}

/// `url`'s host, for a log line: never its path or query.
fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

#[async_trait]
impl Assets for LibriVox {
    async fn assets(&self, cfg: &Config, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        if media_type != AUDIOBOOK {
            return Ok(AssetsResponse::default());
        }
        let chapters = self.fetch_chapters(cfg, item_id).await?;
        let assets = chapters
            .iter()
            .enumerate()
            .map(|(idx, ch)| MediaAsset {
                size_bytes: ch.size,
                ..MediaAsset::new(
                    format!("ch:{item_id}:{idx}"),
                    AssetRole::Primary,
                    format!("{:02} - {}.mp3", idx + 1, ch.title),
                    "audio/mpeg",
                )
            })
            .collect();
        Ok(AssetsResponse { assets })
    }

    async fn asset(&self, cfg: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        let parts = asset_parts(asset_id)?;
        let ["ch", book_id, idx_s] = parts.as_slice() else {
            return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}")));
        };
        let idx: usize = idx_s.parse().map_err(|_| PluginError::BadRequest("bad chapter index".into()))?;
        let chapters = self.fetch_chapters(cfg, book_id).await?;
        let Some(chapter) = chapters.get(idx) else {
            return Err(PluginError::BadRequest("chapter not found".into()));
        };
        Ok(AssetSource::fetch(self.http.get(&chapter.url).header("User-Agent", &cfg.user_agent), range, "audio/mpeg"))
    }
}

palantarr_sdk::lacks!(LibriVox: Datasets, Artwork, Arrivals, Jobs, Brokered);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<LibriVox>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use axum::{Router, extract::Query, http::StatusCode, routing::get};

    use super::*;
    use palantarr_sdk::testing::everyones_library;

    async fn start_mock_librivox() -> String {
        let app = Router::new().route(
            "/api/feed/audiobooks",
            get(|Query(params): Query<BTreeMap<String, String>>| async move {
                let frankenstein = json!({
                    "id": "84",
                    "title": "Frankenstein",
                    "description": "<p>Mary Shelley's classic <em>gothic</em> novel.</p>",
                    "url_librivox": "https://librivox.org/frankenstein-by-mary-shelley/",
                    "url_zip_file": "https://www.archive.org/download/frankenstein_librivox/frankenstein_64kb_mp3.zip",
                    "url_iarchive": "http://archive.org/details/frankenstein_librivox",
                    "language": "English",
                    "copyright_year": "1818",
                    "num_sections": "28",
                    "totaltime": "08:25:12",
                    "totaltimesecs": 30312,
                    "authors": [{ "first_name": "Mary", "last_name": "Shelley" }],
                    "genres": [{ "name": "Horror & Supernatural Fiction" }],
                    "sections": [
                        { "section_number": "1", "readers": [{ "reader_id": "7", "display_name": "Ann One" }] },
                        { "section_number": "2", "readers": [{ "reader_id": "8", "display_name": " Bo Two " }] },
                        { "section_number": "3", "readers": [{ "reader_id": "7", "display_name": "Ann One" }] }
                    ]
                });
                let french_book = json!({
                    "id": "99",
                    "title": "Les Miserables",
                    "language": "French",
                    "num_sections": "40",
                    "totaltime": "14:00:00",
                    "authors": [{ "first_name": "Victor", "last_name": "Hugo" }]
                });

                if params.get("id").map(String::as_str) == Some("84") {
                    return (StatusCode::OK, json!({ "books": [frankenstein] }).to_string());
                }
                if params.contains_key("id") {
                    return (StatusCode::NOT_FOUND, json!({ "error": "Audiobooks could not be found" }).to_string());
                }
                if let Some(t) = params.get("title") {
                    if t.to_ascii_lowercase().contains("frankenstein") {
                        return (StatusCode::OK, json!({ "books": [frankenstein] }).to_string());
                    }
                    return (StatusCode::NOT_FOUND, json!({ "error": "Audiobooks could not be found" }).to_string());
                }
                if let Some(a) = params.get("author") {
                    if a.to_ascii_lowercase().contains("shelley") {
                        return (StatusCode::OK, json!({ "books": [frankenstein] }).to_string());
                    }
                    return (StatusCode::OK, json!({ "error": "Audiobooks could not be found" }).to_string());
                }
                (StatusCode::OK, json!({ "books": [frankenstein, french_book] }).to_string())
            }),
        );
        palantarr_sdk::testing::serve(app).await
    }

    #[test]
    fn manifest_validates_and_declares_discover_and_download() {
        let p = LibriVox::default();
        let m = p.manifest();
        assert_eq!(m.id, "librivox-integration");
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        assert!(m.offers.iter().any(|o| o.capability == "discover"));
        assert!(m.needs.iter().any(|n| n.capability == "download.submit"));
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn library_search_lookup_discover_request_and_health_work() {
        let url = start_mock_librivox().await;
        let cfg = Config { url, language: Some("English".into()), user_agent: DEFAULT_USER_AGENT.into() };
        let plugin = LibriVox::default();

        assert!(plugin.check_upstream(&cfg).await.ok);

        // Library filters by configured language and maps fields cleanly.
        let lib = everyones_library(&plugin.manifest(), || plugin.library(&cfg, LibraryQuery::default())).await;
        assert_eq!(lib.len(), 1);
        assert_eq!(lib[0].title, "Frankenstein");
        assert_eq!(lib[0].media_type, "audiobook");
        assert_eq!(lib[0].fields["author"], json!(["Mary Shelley"]));
        assert_eq!(lib[0].fields["runtime"], json!(505), "08:25:12, in whole minutes");
        assert_eq!(lib[0].fields["licence"], json!("Public Domain"));
        assert_eq!(lib[0].fields["sections"], json!(28));
        assert_eq!(lib[0].fields["narrator"], json!(["Ann One", "Bo Two"]), "each section's readers, once");
        assert_eq!(lib[0].fields["genre"], json!(["Horror & Supernatural Fiction"]));
        assert!(fields().contains(&Field::narrator()) && fields().contains(&Field::genre()));
        assert_eq!(lib[0].overview.as_deref(), Some("Mary Shelley's classic gothic novel."));

        // Search by title and author; zero matches return empty without error.
        let hits = plugin.search(&cfg, SearchQuery::new("Frankenstein")).await.unwrap();
        assert_eq!(hits.len(), 1);
        let author_hits = plugin.search(&cfg, SearchQuery::new("Shelley")).await.unwrap();
        assert_eq!(author_hits.len(), 1);
        let empty = plugin.search(&cfg, SearchQuery::new("nonexistent")).await.unwrap();
        assert!(empty.is_empty());

        // Discover returns the recent list, its only one.
        let disc = plugin.discover(&cfg, json!({ "limit": 5 })).await.unwrap();
        assert_eq!(disc["lists"].as_array().unwrap().len(), 1);
        assert_eq!(disc["lists"][0]["id"], json!("recent"));
        assert_eq!(disc["lists"][0]["items"][0]["year"], json!(1818));

        // Request finds the audiobook and surfaces its ZIP download URL.
        let req = plugin
            .request(&cfg, ItemRef { media_type: "audiobook".into(), item_id: "84".into(), ..Default::default() })
            .await
            .unwrap();
        assert_eq!(req.status, RequestStatus::Available);
        assert!(req.message.unwrap().contains("frankenstein_64kb_mp3.zip"));
    }

    #[tokio::test]
    async fn an_item_names_its_archive_item_in_its_library_search_and_lookup() {
        let url = start_mock_librivox().await;
        let cfg = Config { url, language: Some("English".into()), user_agent: DEFAULT_USER_AGENT.into() };
        let plugin = LibriVox::default();
        let iarchive = |i: &Item| i.external_ids.get(palantarr_titles::scheme::IARCHIVE).cloned();
        let want = Some("frankenstein_librivox".to_owned());
        assert_eq!(iarchive(&plugin.library(&cfg, LibraryQuery::default()).await.unwrap()[0]), want);
        assert_eq!(iarchive(&plugin.search(&cfg, SearchQuery::new("Frankenstein")).await.unwrap()[0].item), want);
        assert_eq!(iarchive(&plugin.item(&cfg, AUDIOBOOK, "84").await.unwrap().unwrap()), want);
        let disc = plugin.discover(&cfg, json!({ "limit": 5 })).await.unwrap();
        assert_eq!(disc["lists"][0]["items"][0]["external_ids"]["iarchive"], json!("frankenstein_librivox"));
    }

    // --- Chapters ---

    const RSS_CASES: &str = include_str!("../tests/rss/cases.json");

    #[test]
    fn held_to_the_rss_corpus() {
        let cases: Vec<Value> = serde_json::from_str(RSS_CASES).expect("the corpus is JSON");
        for case in cases {
            let name = case["case"].as_str().unwrap();
            let got = match parse_rss_chapters(case["feed"].as_str().unwrap()) {
                Ok(chapters) => json!(chapters),
                Err(_) => json!("error"),
            };
            assert_eq!(got, case["expect"], "{name}");
        }
    }

    /// A LibriVox whose book 84 has two chapters (served by it too) and
    /// whose book 85's feed is cut off.
    async fn chaptered() -> (palantarr_sdk::testing::Upstream, Config) {
        chaptered_after(Duration::ZERO).await
    }

    /// [`chaptered`], each feed answered only after `delay`.
    async fn chaptered_after(delay: Duration) -> (palantarr_sdk::testing::Upstream, Config) {
        use palantarr_sdk::testing::{Answer, Upstream};
        let base = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
        let at = base.clone();
        let up = Upstream::serving(move |asked| {
            let base = at.get().expect("the upstream's url").clone();
            async move {
                let feed = |body: String| async move {
                    tokio::time::sleep(delay).await;
                    Answer::text("application/rss+xml", body)
                };
                match asked.path.as_str() {
                    "/rss/84" => feed(format!(
                        "<rss><channel><item><title>01 - Dawn</title><enclosure url=\"{base}/a/01.mp3\" length=\"1000\"/></item>\
                         <item><title>02 - Dusk</title><enclosure url=\"{base}/a/02.mp3\" length=\"2000\"/></item></channel></rss>"
                    ))
                    .await,
                    "/rss/85" => feed("<rss><channel><item><title>01".into()).await,
                    path if path.starts_with("/a/") => Answer::text("audio/mpeg", format!("audio of {path}")),
                    _ => Answer::status(404),
                }
            }
        })
        .await;
        base.set(up.url().to_owned()).expect("set once");
        let cfg = Config { url: up.url().into(), ..Config::default() };
        (up, cfg)
    }

    fn feeds_asked(up: &palantarr_sdk::testing::Upstream, book: &str) -> usize {
        up.asked().iter().filter(|a| a.path == format!("/rss/{book}")).count()
    }

    #[tokio::test]
    async fn a_feed_slower_than_its_caller_still_fills_the_cache() {
        let logs = palantarr_sdk::testing::Logs::capture();
        let (up, cfg) = chaptered_after(Duration::from_millis(300)).await;
        let plugin = LibriVox::default();
        let abandoned = tokio::time::timeout(Duration::from_millis(50), plugin.assets(&cfg, AUDIOBOOK, "84")).await;
        assert!(abandoned.is_err(), "the caller gave up first");
        tokio::time::sleep(Duration::from_millis(600)).await;
        let assets = plugin.assets(&cfg, AUDIOBOOK, "84").await.unwrap().assets;
        assert_eq!(assets.len(), 2);
        assert_eq!(feeds_asked(&up, "84"), 1, "the retry answered from the cache");
        let said = logs.text();
        assert!(said.contains("WARN") && said.contains("book=84") && said.contains("host=127.0.0.1"), "{said}");
    }

    #[tokio::test]
    async fn calls_for_the_same_book_share_one_fetch() {
        let (up, cfg) = chaptered_after(Duration::from_millis(200)).await;
        let plugin = LibriVox::default();
        let (a, b, c) = tokio::join!(
            plugin.assets(&cfg, AUDIOBOOK, "84"),
            plugin.assets(&cfg, AUDIOBOOK, "84"),
            plugin.asset(&cfg, "ch:84:0", None),
        );
        assert_eq!(a.unwrap().assets.len(), 2);
        assert_eq!(b.unwrap().assets.len(), 2);
        assert!(c.is_ok());
        assert_eq!(feeds_asked(&up, "84"), 1);
    }

    #[tokio::test]
    async fn a_failed_feed_is_logged_and_asked_again_next_time() {
        let logs = palantarr_sdk::testing::Logs::capture();
        let (up, cfg) = chaptered().await;
        let plugin = LibriVox::default();
        assert!(plugin.assets(&cfg, AUDIOBOOK, "85").await.is_err());
        assert!(plugin.assets(&cfg, AUDIOBOOK, "85").await.is_err());
        assert_eq!(feeds_asked(&up, "85"), 2, "a failure isn't kept");
        let said = logs.text();
        assert!(
            said.contains("WARN") && said.contains("book=85") && said.contains("host=127.0.0.1"),
            "the failure is said: {said}"
        );
    }

    /// Else the book would be read for as long as the plugin runs, and never
    /// asked for again.
    #[tokio::test]
    async fn a_feed_whose_read_panics_is_a_failure_and_asked_again_next_time() {
        let (up, cfg) = chaptered().await;
        let plugin = LibriVox { http: palantarr_sdk::testing::faulty_client(), ..LibriVox::default() };
        let read = async || {
            let asked = plugin.assets(&cfg, AUDIOBOOK, "84");
            palantarr_sdk::testing::comes("an answer", asked).await
        };
        let failed = read().await.expect_err("it panicked").to_string();
        assert!(failed.contains(palantarr_sdk::under_way::FAULT), "{failed}");
        assert_eq!(feeds_asked(&up, "84"), 0);
        assert_eq!(read().await.unwrap().assets.len(), 2);
    }

    #[tokio::test]
    async fn a_books_chapters_are_its_assets_in_order() {
        let (_up, cfg) = chaptered().await;
        let assets = LibriVox::default().assets(&cfg, AUDIOBOOK, "84").await.unwrap().assets;
        let got: Vec<_> = assets.iter().map(|a| (a.id.as_str(), a.filename.as_str(), a.size_bytes)).collect();
        assert_eq!(got, [("ch:84:0", "01 - 01 - Dawn.mp3", Some(1000)), ("ch:84:1", "02 - 02 - Dusk.mp3", Some(2000))]);
        assert!(assets.iter().all(|a| a.content_type == "audio/mpeg"));
    }

    #[tokio::test]
    async fn a_chapter_asset_streams_its_own_file_with_the_range_asked() {
        let (up, cfg) = chaptered().await;
        let plugin = LibriVox::default();
        let got = plugin.asset(&cfg, "ch:84:1", Some("bytes=0-3")).await.unwrap().bytes().await.unwrap();
        assert_eq!(String::from_utf8(got.bytes).unwrap(), "audio of /a/02.mp3");
        let asked = up.asked().into_iter().find(|a| a.path == "/a/02.mp3").unwrap();
        assert_eq!(asked.header("range"), Some("bytes=0-3"));
    }

    #[tokio::test]
    async fn an_asset_id_names_a_chapter_of_a_book_by_number() {
        let (_up, cfg) = chaptered().await;
        let plugin = LibriVox::default();
        for bad in ["ch:84:2", "ch:84:x", "ch:abc:0", "epub:84", "ch:84", "ch:84:0:1", "ch:../84:0"] {
            let err = plugin.asset(&cfg, bad, None).await.err();
            assert!(matches!(err, Some(PluginError::BadRequest(_))), "{bad}: {err:?}");
        }
    }

    #[tokio::test]
    async fn a_players_range_requests_reuse_the_books_feed() {
        let (up, cfg) = chaptered().await;
        let plugin = LibriVox::default();
        plugin.assets(&cfg, AUDIOBOOK, "84").await.unwrap();
        for range in ["bytes=0-", "bytes=500-", "bytes=900-"] {
            plugin.asset(&cfg, "ch:84:0", Some(range)).await.unwrap();
        }
        assert_eq!(up.asked().iter().filter(|a| a.path == "/rss/84").count(), 1);
    }

    #[tokio::test]
    async fn a_feed_cut_off_is_an_upstream_error_not_an_empty_book() {
        let (_up, cfg) = chaptered().await;
        let err = LibriVox::default().assets(&cfg, AUDIOBOOK, "85").await.err();
        assert!(matches!(err, Some(PluginError::Upstream(_))), "{err:?}");
    }

    #[test]
    fn an_archive_identifier_is_the_details_links_segment() {
        let id = |url: &str| archive_identifier(url);
        assert_eq!(id("https://archive.org/details/a_book_librivox"), Some("a_book_librivox".into()));
        assert_eq!(id("http://www.archive.org/details/a_book_librivox/"), Some("a_book_librivox".into()));
        assert_eq!(id("https://archive.org/details/a_book_librivox?tab=about#top"), Some("a_book_librivox".into()));
        assert_eq!(id("https://archive.org/details/"), None);
        assert_eq!(id("https://librivox.org/a-book/"), None);
        assert_eq!(id(""), None);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::{Upstream, answered, outcome};

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_librivox_answers() {
        // Who reads a book is a person: neither kept nor compared.
        let up = Upstream::start(DIR).await.hiding(&["books.sections.readers"]);
        let c = Config { url: up.url().into(), ..Config::default() };
        let p = LibriVox::default();
        up.hold(async |case| {
            if case.call == "assets" {
                return outcome(p.assets(&c, AUDIOBOOK, &case.args::<String>()).await);
            }
            let mut got = answered(&p, &c, case).await;
            if let Some(fields) = got["fields"].as_object_mut() {
                fields.remove("narrator");
            }
            got
        })
        .await;
    }
}
