//! palantarr-plugin-audiobookshelf-integration: connects palantarr to
//! Audiobookshelf for audiobooks, ebooks and podcasts — library, recently added
//! Calendar & Home widget, search, covers, direct Listen links and datasets.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use palantarr_media_server::prelude::*;
use palantarr_media_server::{
    assets::{checked_id, file, listed_with_cover},
    watching::{discover_recent, progress_of, some_or_all},
};
use palantarr_sdk::{
    AssetRole, AssetsResponse, DiscoverItem, MediaAsset, ProgressItem, ProgressQuery,
    events::MEDIA_AVAILABLE,
    runtime::{AssetSource, asset_parts},
};
use palantarr_titles::media_type::{AUDIOBOOK, BOOK};
use serde::Deserialize;

const PODCAST: &str = "podcast";
const SERVES: [&str; 3] = [AUDIOBOOK, BOOK, PODCAST];

const PODCAST_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z'/%3E%3Cpath d='M19 10v2a7 7 0 0 1-14 0v-2'/%3E%3Cline x1='12' y1='19' x2='12' y2='23'/%3E%3Cline x1='8' y1='23' x2='16' y2='23'/%3E%3C/svg%3E";

#[derive(Clone, Default)]
pub struct Audiobookshelf {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("url", "Audiobookshelf URL", SettingKind::Url)
            .example("http://audiobookshelf:80")
            .required()
            .describe("Audiobookshelf as the plugin reaches it, e.g. http://audiobookshelf:80"),
        Setting::new("token", "API token", SettingKind::Secret)
            .required()
            .describe("Audiobookshelf API token (Settings, Users, API Token)"),
        Setting::new("publicUrl", "Public URL", SettingKind::Url)
            .example("https://abs.example")
            .describe("Audiobookshelf as your browser reaches it, for Listen links"),
        media_root_setting(
            "Audiobookshelf",
            "/audiobooks",
            "rescans only the library holding it",
            "every library of its type is rescanned",
        ),
    ]
}

/// The settings, as one call uses them.
type Config = runtime::Upstream;

fn config() -> Result<Config, PluginError> {
    runtime::settings().upstream("token")
}

#[derive(Deserialize)]
struct LibrariesResp {
    #[serde(default)]
    libraries: Vec<LibraryDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDto {
    id: String,
    name: String,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    folders: Vec<FolderDto>,
}

impl Shelf for LibraryDto {
    fn name(&self) -> &str {
        &self.name
    }

    fn folders(&self) -> Vec<&str> {
        self.folders.iter().map(|f| f.full_path.as_str()).collect()
    }

    /// A podcast library holds podcasts, a book library audiobooks and
    /// books.
    fn serves(&self, media_type: &str) -> bool {
        self.media_type.eq_ignore_ascii_case(PODCAST) == (media_type == PODCAST)
    }
}

#[async_trait]
impl Rescans for Audiobookshelf {
    type Library = LibraryDto;

    async fn libraries(&self, c: &Config) -> Result<Vec<LibraryDto>, PluginError> {
        Ok(self.get::<LibrariesResp>(c, Self::LIBRARIES, &[]).await?.libraries)
    }

    async fn scan(&self, c: &Config, library: &LibraryDto, _: Option<&str>) -> Result<(), PluginError> {
        self.send(c, self.http.post(format!("{}/api/libraries/{}/scan", c.url, library.id))).await.map(drop)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FolderDto {
    /// As Audiobookshelf sees it.
    full_path: String,
}

#[derive(Deserialize)]
struct ItemsResp {
    #[serde(default)]
    results: Vec<LibraryItemDto>,
    #[serde(default)]
    total: usize,
}

/// Items asked for at a time.
const PAGE: usize = 500;
/// Items read together, by their ids: each comes with its files.
const TOGETHER: usize = 100;
/// The most a search answers, and asks each library for.
const SEARCH_LIMIT: usize = 30;

/// A library's own search: the items it matched (by title, subtitle,
/// ISBN...), and the series and authors it matched, apart.
#[derive(Deserialize, Default)]
struct SearchResp {
    #[serde(default)]
    book: Vec<SearchHit>,
    #[serde(default)]
    podcast: Vec<SearchHit>,
    #[serde(default)]
    series: Vec<SeriesHit>,
    #[serde(default)]
    authors: Vec<AuthorHit>,
}

/// A series matched, with its books.
#[derive(Deserialize)]
struct SeriesHit {
    #[serde(default)]
    books: Vec<LibraryItemDto>,
}

/// An author matched: their books are asked for apart.
#[derive(Deserialize)]
struct AuthorHit {
    id: String,
}

/// An author, with their books (`?include=items`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthorResp {
    #[serde(default)]
    library_items: Vec<LibraryItemDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchHit {
    library_item: LibraryItemDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryItemDto {
    id: String,
    #[serde(default)]
    library_id: String,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    added_at: i64,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    media: ItemMedia,
    #[serde(default)]
    library_files: Vec<LibraryFileDto>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LibraryFileDto {
    #[serde(default)]
    ino: String,
    #[serde(default)]
    file_type: String,
    #[serde(default)]
    metadata: FileMetadataDto,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct FileMetadataDto {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    size: Option<u64>,
    /// When it was last written, in milliseconds.
    #[serde(default)]
    mtime_ms: Option<serde_json::Number>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ItemMedia {
    #[serde(default)]
    metadata: ItemMeta,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    num_episodes: Option<i64>,
    #[serde(default)]
    num_tracks: Option<i64>,
    #[serde(default)]
    num_audio_files: Option<i64>,
    #[serde(default)]
    ebook_format: Option<String>,
}

impl ItemMedia {
    /// What it holds, as its viewers take it: `audio/*` for any recording
    /// (a list names no audio file's format), its ebook's type by format.
    fn asset_types(&self) -> Vec<String> {
        let some = |n: Option<i64>| n.is_some_and(|n| n > 0);
        let audio = (some(self.num_audio_files) || some(self.num_tracks) || some(self.num_episodes))
            .then(|| "audio/*".to_owned());
        let ebook = self
            .ebook_format
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .and_then(|f| palantarr_sdk::content_type_of(&format!("book.{f}")))
            .map(str::to_owned);
        audio.into_iter().chain(ebook).collect()
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ItemMeta {
    #[serde(default)]
    title: String,
    author_name: Option<String>,
    author: Option<String>,
    narrator_name: Option<String>,
    series_name: Option<String>,
    publisher: Option<String>,
    published_year: Option<String>,
    description: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    isbn: Option<String>,
    #[serde(default)]
    asin: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MeResp {
    #[serde(default)]
    media_progress: Vec<MediaProgressDto>,
}

/// The items `items/batch/get` was asked for that it has.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchResp {
    #[serde(default)]
    library_items: Vec<LibraryItemDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaProgressDto {
    library_item_id: String,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    is_finished: bool,
    #[serde(default)]
    last_update: Option<i64>,
    #[serde(default)]
    finished_at: Option<i64>,
}

fn external_ids_of(m: &ItemMeta) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    if let Some(isbn) = m.isbn.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ids.insert(palantarr_titles::scheme::ISBN.into(), isbn.to_owned());
    }
    if let Some(asin) = m.asin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ids.insert(palantarr_titles::scheme::ASIN.into(), asin.to_owned());
    }
    ids
}

fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::narrator(),
        Field::collection(),
        Field::publisher(),
        Field::new("library", "Library", FieldKind::Enum),
        Field::genre(),
        Field::year(),
        Field::runtime(),
        Field::new("episodes", "Episodes", FieldKind::Number),
    ]
}

/// What an item is: a podcast, an ebook with no recording, or an audiobook.
fn media_type_of(lib: &LibraryDto, it: &LibraryItemDto) -> &'static str {
    if it.media_type.eq_ignore_ascii_case("podcast") || lib.media_type.eq_ignore_ascii_case("podcast") {
        PODCAST
    } else if it.media.ebook_format.is_some() && it.media.num_tracks.unwrap_or(0) == 0 {
        BOOK
    } else {
        AUDIOBOOK
    }
}

fn epoch_ms(ms: i64) -> Option<DateTime<Utc>> {
    (ms > 0).then(|| Utc.timestamp_millis_opt(ms).single()).flatten()
}

fn item_link(id: &str, public_url: Option<&str>) -> Option<String> {
    public_url.map(|base| format!("{base}/item/{id}"))
}

/// Its cover, streamed through the plugin (`item/<id>`).
fn cover_ref(id: &str) -> Option<String> {
    Some(palantarr_sdk::image_ref(format!("item/{id}")))
}

/// An Audiobookshelf id: letters, digits, `-` and `_`.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

fn author_of(m: &ItemMeta) -> Option<&str> {
    m.author_name.as_deref().or(m.author.as_deref()).map(str::trim).filter(|s| !s.is_empty())
}

/// A comma-separated list's names: Audiobookshelf joins its narrators so.
fn listed_of(joined: Option<&str>) -> Vec<&str> {
    joined.map(palantarr_sdk::listed).unwrap_or_default()
}

/// Each series it's in, without its place there: Audiobookshelf joins them
/// as `Name #2, Other`.
fn series_of(joined: Option<&str>) -> Vec<&str> {
    listed_of(joined)
        .into_iter()
        .map(|s| s.rsplit_once(" #").map_or(s, |(name, _)| name).trim())
        .filter(|s| !s.is_empty())
        .collect()
}

/// How long it plays, in whole minutes.
fn runtime_of(it: &LibraryItemDto) -> u64 {
    (it.media.duration / 60.0).round() as u64
}

/// One marked explicit is for adults.
fn rating_of(m: &ItemMeta) -> Option<palantarr_sdk::ContentRating> {
    palantarr_sdk::ContentRating::of(m.explicit.then(|| "Explicit".into()), m.explicit.then_some(18))
}

fn to_item(it: &LibraryItemDto, lib: &LibraryDto, public_url: Option<&str>) -> Item {
    let m = &it.media.metadata;
    let mt = media_type_of(lib, it);
    let mut f = BTreeMap::new();
    let author = author_of(m);
    if let Some(a) = author {
        f.insert("author".into(), json!(palantarr_sdk::listed(a)));
    }
    let tags = [
        ("narrator", listed_of(m.narrator_name.as_deref())),
        ("collection", series_of(m.series_name.as_deref())),
        ("publisher", listed_of(m.publisher.as_deref())),
    ];
    for (id, values) in tags.into_iter().filter(|(_, v)| !v.is_empty()) {
        f.insert(id.into(), json!(values));
    }
    f.insert("library".into(), json!(lib.name));
    if !m.genres.is_empty() {
        f.insert("genre".into(), json!(m.genres));
    }
    if let Some(y) = m.published_year.as_deref().and_then(|s| s.parse::<i64>().ok()) {
        f.insert("year".into(), json!(y));
    }
    if it.media.duration > 0.0 {
        f.insert("runtime".into(), json!(runtime_of(it)));
    }
    if let Some(ep) = it.media.num_episodes {
        f.insert("episodes".into(), json!(ep));
    }
    Item {
        id: it.id.clone(),
        media_type: mt.into(),
        title: if m.title.trim().is_empty() { "Untitled".into() } else { m.title.clone() },
        subtitle: author.map(str::to_owned),
        overview: m.description.clone().filter(|d| !d.trim().is_empty()),
        image: cover_ref(&it.id),
        link: item_link(&it.id, public_url),
        available: true,
        added_at: epoch_ms(it.added_at),
        content_rating: rating_of(m),
        fields: f,
        asset_types: it.media.asset_types(),
        ..Default::default()
    }
}

fn to_calendar(
    it: &LibraryItemDto,
    lib: &LibraryDto,
    start: NaiveDate,
    end: NaiveDate,
    public_url: Option<&str>,
) -> Option<CalendarEntry> {
    let at = epoch_ms(it.added_at)?;
    if !(start..=end).contains(&at.date_naive()) {
        return None;
    }
    let mt = media_type_of(lib, it);
    Some(CalendarEntry {
        id: format!("added:{}", it.id),
        media_type: mt.into(),
        title: if it.media.metadata.title.trim().is_empty() {
            "Untitled".into()
        } else {
            it.media.metadata.title.clone()
        },
        subtitle: author_of(&it.media.metadata).map(str::to_owned),
        label: "Added to Audiobookshelf".into(),
        at,
        all_day: true,
        available: true,
        image: cover_ref(&it.id),
        link: item_link(&it.id, public_url),
        content_rating: rating_of(&it.media.metadata),
        ..Default::default()
    })
}

impl Api for Audiobookshelf {
    fn api<'a>(&'a self, c: &'a Config) -> Endpoint<'a> {
        Endpoint { refused: "Audiobookshelf refused the API token", http: &self.http, url: &c.url, path: "api/" }
    }

    fn sign(c: &Config, req: http::RequestBuilder) -> http::RequestBuilder {
        req.bearer_auth(&c.key)
    }
}

/// Every library's items, each with its library, the newest first.
fn newest_first(all: &[(LibraryDto, Vec<LibraryItemDto>)]) -> Vec<(&LibraryDto, &LibraryItemDto)> {
    let mut flat: Vec<_> = all.iter().flat_map(|(l, items)| items.iter().map(move |i| (l, i))).collect();
    flat.sort_by_key(|(_, i)| std::cmp::Reverse(i.added_at));
    flat
}

impl Audiobookshelf {
    async fn fetch_all(&self, c: &Config) -> Result<Vec<(LibraryDto, Vec<LibraryItemDto>)>, PluginError> {
        let libs: LibrariesResp = self.get(c, "libraries", &[]).await?;
        let mut out = Vec::with_capacity(libs.libraries.len());
        for lib in libs.libraries {
            let mut items = vec![];
            for page in 0.. {
                let query = [("limit", PAGE.to_string()), ("page", page.to_string())];
                let got: ItemsResp = self.get(c, &format!("libraries/{}/items", lib.id), &query).await?;
                let last = got.results.len() < PAGE || items.len() + got.results.len() >= got.total;
                items.extend(got.results);
                if last {
                    break;
                }
            }
            out.push((lib, items));
        }
        Ok(out)
    }

    /// The items `ids`, each read alone, with their libraries: none for an
    /// id that isn't Audiobookshelf's, or that it doesn't have.
    async fn fetch_items(
        &self,
        c: &Config,
        ids: &[String],
    ) -> Result<Vec<(LibraryDto, Vec<LibraryItemDto>)>, PluginError> {
        let mut found = vec![];
        for id in ids.iter().filter(|id| is_id(id)) {
            found.extend(self.find::<LibraryItemDto>(c, &format!("items/{id}"), &[]).await?);
        }
        self.by_library(c, found).await
    }

    /// The items `ids`, read together: none for one it doesn't have.
    async fn fetch_together(
        &self,
        c: &Config,
        ids: &[&String],
    ) -> Result<Vec<(LibraryDto, Vec<LibraryItemDto>)>, PluginError> {
        let mut found = vec![];
        for ids in ids.chunks(TOGETHER) {
            let asked = self.http.post(self.api_url(c, "items/batch/get")).json(&json!({ "libraryItemIds": ids }));
            let got: BatchResp = body(self.send(c, asked.map_err(PluginError::upstream)?).await?, "items")?;
            found.extend(got.library_items);
        }
        self.by_library(c, found).await
    }

    /// `found`, by library.
    async fn by_library(
        &self,
        c: &Config,
        mut found: Vec<LibraryItemDto>,
    ) -> Result<Vec<(LibraryDto, Vec<LibraryItemDto>)>, PluginError> {
        if found.is_empty() {
            return Ok(vec![]);
        }
        let libs: LibrariesResp = self.get(c, "libraries", &[]).await?;
        let mut out = Vec::with_capacity(libs.libraries.len());
        for lib in libs.libraries {
            let (its, rest) = found.into_iter().partition(|it| it.library_id == lib.id);
            found = rest;
            out.push((lib, its));
        }
        Ok(out)
    }

    /// The `n` items each library added last, each with its library:
    /// enough for the newest `n` of them all ([`newest_first`]).
    async fn fetch_newest(&self, c: &Config, n: usize) -> Result<Vec<(LibraryDto, Vec<LibraryItemDto>)>, PluginError> {
        // Asked for none, Audiobookshelf would answer every one.
        if n == 0 {
            return Ok(vec![]);
        }
        let libs: LibrariesResp = self.get(c, "libraries", &[]).await?;
        let query = [("limit", n.to_string()), ("page", "0".into()), ("sort", "addedAt".into()), ("desc", "1".into())];
        let mut out = Vec::with_capacity(libs.libraries.len());
        for lib in libs.libraries {
            let got: ItemsResp = self.get(c, &format!("libraries/{}/items", lib.id), &query).await?;
            out.push((lib, got.results));
        }
        Ok(out)
    }
}

impl Configured for Audiobookshelf {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        config()
    }
}

#[async_trait]
impl Views for Audiobookshelf {
    async fn open_viewer(&self, c: &Config, viewer: &str, item: &str) -> Result<ViewerOpenResponse, PluginError> {
        link_viewer(viewer, &["play", "read"], c.public_url.as_deref(), item, |id| format!("/item/{id}"))
    }
    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let all = self.fetch_all(c).await?;
        let mut out = vec![];
        for (lib, items) in &all {
            for it in items {
                let item = to_item(it, lib, c.public_url.as_deref());
                if q.wants_media(&item.media_type) {
                    out.push(item);
                }
            }
        }
        Ok(out)
    }

    async fn item(&self, c: &Config, _media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        let found = self.fetch_items(c, &[id.to_owned()]).await?;
        Ok(newest_first(&found).first().map(|(lib, it)| to_item(it, lib, c.public_url.as_deref())))
    }

    async fn calendar(&self, c: &Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let all = self.fetch_all(c).await?;
        let mut out = vec![];
        for (lib, items) in &all {
            for it in items {
                if let Some(entry) = to_calendar(it, lib, q.start, q.end, c.public_url.as_deref()) {
                    out.push(entry);
                }
            }
        }
        Ok(out)
    }

    /// Each library's own search, of the libraries holding what's asked
    /// for: the items it matched, then the books of the series and authors
    /// it matched, each once.
    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let libs: LibrariesResp = self.get(c, "libraries", &[]).await?;
        let mut out: Vec<Item> = vec![];
        for lib in libs.libraries.iter().filter(|l| q.media_type.as_deref().is_none_or(|t| l.serves(t))) {
            let query = [("q", q.q.clone()), ("limit", SEARCH_LIMIT.to_string())];
            let found: SearchResp = self.get(c, &format!("libraries/{}/search", lib.id), &query).await?;
            let mut items: Vec<LibraryItemDto> =
                found.book.into_iter().chain(found.podcast).map(|h| h.library_item).collect();
            items.extend(found.series.into_iter().flat_map(|s| s.books));
            // The authors' books, asked at once.
            let theirs = futures::future::try_join_all(found.authors.iter().map(|author| {
                let path = format!("authors/{}", author.id);
                async move { self.get::<AuthorResp>(c, &path, &[("include", "items".into())]).await }
            }))
            .await?;
            items.extend(theirs.into_iter().flat_map(|a| a.library_items));
            for it in &items {
                let item = to_item(it, lib, c.public_url.as_deref());
                if q.wants_media(&item.media_type) && !out.iter().any(|i| i.id == item.id) {
                    out.push(item);
                }
            }
        }
        out.truncate(SEARCH_LIMIT);
        Ok(held(out))
    }

    async fn recent(&self, c: &Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        let all = self.fetch_newest(c, n).await?;
        Ok(newest_first(&all)
            .into_iter()
            .take(n)
            .map(|(lib, it)| ListItem {
                title: if it.media.metadata.title.trim().is_empty() {
                    "Untitled".into()
                } else {
                    it.media.metadata.title.clone()
                },
                subtitle: author_of(&it.media.metadata).map(str::to_owned).or_else(|| Some(lib.name.clone())),
                image: cover_ref(&it.id),
                link: item_link(&it.id, c.public_url.as_deref()),
                at: epoch_ms(it.added_at),
                item: Some(to_item(it, lib, c.public_url.as_deref()).into()),
            })
            .collect())
    }

    /// An item's cover, for `item/<id>`: `None` for another ref or one
    /// Audiobookshelf hasn't.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix("item/").filter(|id| is_id(id)) else {
            return Ok(None);
        };
        let url = format!("{}/api/items/{id}/cover", c.url);
        let resp = self.http.get(url).bearer_auth(&c.key).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

#[async_trait]
impl Datasets for Audiobookshelf {
    async fn dataset(&self, c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "items" {
            return Err(PluginError::Unsupported);
        }
        let all = self.fetch_all(c).await?;
        let mut rows = vec![];
        for (lib, items) in &all {
            for it in items {
                rows.push(BTreeMap::from([
                    ("title".into(), json!(it.media.metadata.title)),
                    ("media_type".into(), json!(media_type_of(lib, it))),
                    ("library".into(), json!(lib.name)),
                    ("author".into(), json!(palantarr_sdk::listed(author_of(&it.media.metadata).unwrap_or("Unknown")))),
                    ("runtime".into(), json!(runtime_of(it))),
                    ("size_bytes".into(), json!(it.size)),
                    ("episodes".into(), json!(it.media.num_episodes.unwrap_or(0))),
                ]));
            }
        }
        Ok(DatasetRows { rows })
    }
}

palantarr_sdk::lacks!(Audiobookshelf: Artwork, Requests, Brokered, Jobs);

palantarr_media_server::arrivals_by_rescan!(Audiobookshelf, |_c| media_root(&runtime::settings()));
#[async_trait]
impl Watching for Audiobookshelf {
    async fn discover(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        discover_recent(payload, &SERVES, |req, limit| async move {
            let all = self.fetch_newest(c, limit).await?;
            Ok(newest_first(&all)
                .into_iter()
                .filter_map(|(lib, it)| {
                    let mt = media_type_of(lib, it);
                    if !req.wants_media(mt) {
                        return None;
                    }
                    let m = &it.media.metadata;
                    let year =
                        m.published_year.as_deref().and_then(|s| s.trim().parse::<i32>().ok()).filter(|y| *y > 0);
                    Some(DiscoverItem {
                        id: it.id.clone(),
                        media_type: mt.into(),
                        title: if m.title.trim().is_empty() { "Untitled".into() } else { m.title.clone() },
                        subtitle: author_of(m).map(str::to_owned),
                        year,
                        overview: m.description.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
                        image: cover_ref(&it.id),
                        external_ids: external_ids_of(m),
                        in_library: true,
                        content_rating: rating_of(m),
                        link: item_link(&it.id, c.public_url.as_deref()),
                    })
                })
                .collect())
        })
        .await
    }

    async fn progress(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        progress_of(&payload, async |q: ProgressQuery| {
            // Its account's places; what it never opened has none.
            let me: MeResp = self.get(c, "me", &[]).await?;
            let progress_map: BTreeMap<String, MediaProgressDto> =
                me.media_progress.into_iter().map(|p| (p.library_item_id.clone(), p)).collect();
            let opened: Vec<&String> = progress_map.keys().collect();
            let all = some_or_all(
                &q,
                async |ids| self.fetch_items(c, ids).await,
                async || {
                    if q.taken_up { self.fetch_together(c, &opened).await } else { self.fetch_all(c).await }
                },
            )
            .await?;
            let mut items = Vec::new();
            for (lib, lib_items) in &all {
                for it in lib_items {
                    let mt = media_type_of(lib, it);
                    let prog = progress_map.get(&it.id);
                    let watched = prog.is_some_and(|p| p.is_finished || p.progress >= 0.99);
                    let play_count = u64::from(watched);
                    let position = prog.filter(|_| !watched).and_then(|p| ProgressItem::partly(p.progress, 1.0));
                    let last_played_at = prog.and_then(|p| p.finished_at.or(p.last_update)).and_then(epoch_ms);
                    items.push(ProgressItem {
                        item_id: it.id.clone(),
                        media_type: mt.into(),
                        title: if it.media.metadata.title.trim().is_empty() {
                            "Untitled".into()
                        } else {
                            it.media.metadata.title.clone()
                        },
                        finished: watched,
                        position,
                        count: play_count,
                        last_at: last_played_at,
                        size_bytes: (it.size > 0).then_some(it.size),
                        external_ids: external_ids_of(&it.media.metadata),
                        ..Default::default()
                    });
                }
            }
            Ok(items)
        })
        .await
    }
}

#[async_trait]
impl Assets for Audiobookshelf {
    async fn assets(&self, c: &Config, _media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        checked_id(item_id, "item id")?;
        let item: LibraryItemDto = self.get(c, &format!("items/{item_id}"), &[]).await?;
        let mut assets = Vec::new();
        for f in &item.library_files {
            if f.ino.trim().is_empty() {
                continue;
            }
            let role = match f.file_type.to_ascii_lowercase().as_str() {
                "audio" | "ebook" | "video" | "" => AssetRole::Primary,
                "image" => AssetRole::Artwork,
                "metadata" | "info" => AssetRole::Metadata,
                _ => AssetRole::Other,
            };
            let name = if f.metadata.filename.trim().is_empty() {
                format!("{}.m4b", f.ino)
            } else {
                f.metadata.filename.clone()
            };
            let ct = palantarr_sdk::content_type_of(&name).unwrap_or("application/octet-stream");
            let listed = file(format!("file:{item_id}:{}", f.ino), role, name, ct, f.metadata.size);
            assets.push(MediaAsset { version: f.metadata.mtime_ms.as_ref().map(|ms| ms.to_string()), ..listed });
        }
        Ok(listed_with_cover(assets, format!("cover:{item_id}"), item_id))
    }

    /// What an asset id serves: built here, or fetched from the server.
    async fn asset(&self, c: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        let (url, fallback_ct) = match asset_parts(asset_id)?.as_slice() {
            ["file", id, ino] => (format!("{}/api/items/{id}/file/{ino}/download", c.url), "application/octet-stream"),
            ["cover", id] => (format!("{}/api/items/{id}/cover", c.url), "image/jpeg"),
            ["meta", id] => {
                let item: LibraryItemDto = self.get(c, &format!("items/{id}"), &[]).await?;
                return AssetSource::json(&json!({
                    "id": item.id,
                    "title": item.media.metadata.title,
                    "author": author_of(&item.media.metadata),
                    "narrator": item.media.metadata.narrator_name,
                    "series": item.media.metadata.series_name,
                    "year": item.media.metadata.published_year,
                    "external_ids": external_ids_of(&item.media.metadata),
                }));
            }
            _ => return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}"))),
        };
        Ok(AssetSource::fetch(self.http.get(url).bearer_auth(&c.key), range, fallback_ct))
    }
}

#[async_trait]
impl Integration for Audiobookshelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: media_types(
                &[
                    (AUDIOBOOK, "Audiobooks", palantarr_sdk::icon::HEADPHONES, Field::genre()),
                    (BOOK, "Books", palantarr_sdk::icon::BOOK, Field::genre()),
                    (PODCAST, "Podcasts", PODCAST_ICON, Field::genre()),
                ],
                &fields(),
            ),
            offers: offers(
                &[service::LIBRARY, service::LOOKUP, service::CALENDAR, service::SEARCH, service::ASSETS],
                &SERVES,
            ),
            fills: vec![recent_fill("Recently added (Audiobookshelf)", 25)],
            viewers: vec![
                Viewer::link("play", "Listen in Audiobookshelf", ViewerVerb::Play, ["audio/*"]),
                Viewer::link(
                    "read",
                    "Read in Audiobookshelf",
                    ViewerVerb::Read,
                    ["application/epub+zip", "application/pdf"],
                ),
            ],
            settings: settings(),
            subscriptions: vec![MEDIA_AVAILABLE.into()],
            checks: vec![upstream_check("Audiobookshelf")],
            datasets: vec![Dataset {
                id: "items".into(),
                label: "Audiobookshelf items".into(),
                description: Some("Audiobooks and podcasts with library, authors, runtime and disk usage.".into()),
                fields: title_fields(vec![
                    Field::author(),
                    Field::runtime(),
                    Field::size(),
                    Field::new("episodes", "Episodes", FieldKind::Number),
                ]),
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "abs-by-library".into(),
                    name: "Audiobookshelf items by library".into(),
                    description: Some("Count of audiobooks and podcasts per library in Audiobookshelf.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Items",
                            "source": "dataset:audiobookshelf-integration:items",
                            "metric": { "kind": "count" },
                            "group_by": "library",
                            "filters": []
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "abs-runtime-by-author".into(),
                    name: "Listening time by author".into(),
                    description: Some("Total audiobook runtime in minutes grouped by author.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Minutes",
                            "source": "dataset:audiobookshelf-integration:items",
                            "metric": { "kind": "sum", "field": "runtime" },
                            "group_by": "author",
                            "filters": [{ "field": "media_type", "op": "eq", "value": AUDIOBOOK }]
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Audiobookshelf", "Audiobookshelf shows your audiobooks and podcasts in palantarr."),
                Doc::administering("Audiobookshelf", "Audiobooks and podcasts from Audiobookshelf."),
            ],
            ..manifest("audiobookshelf-integration", "Audiobookshelf", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.get::<LibrariesResp>(c, Self::LIBRARIES, &[]).await, |r| {
            format!("Audiobookshelf reachable ({} libraries)", r.libraries.len())
        })
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Audiobookshelf>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;
    use palantarr_media_server::testing;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_audiobookshelf_answers() {
        let up = Upstream::start(DIR).await;
        let c = Config {
            url: up.url().into(),
            key: up.secret().into(),
            public_url: Some("https://audiobookshelf.example".into()),
        };
        let a = Audiobookshelf::default();
        up.hold(async |case| testing::answered(&a, &c, case).await).await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
