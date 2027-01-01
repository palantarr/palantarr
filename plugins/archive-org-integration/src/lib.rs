//! palantarr-plugin-archive-org-integration: zero-config public-domain films,
//! books and audiobooks from the Internet Archive (`https://archive.org`).
//! Search across `movie`, `book` and `audiobook`, request items to save them
//! in plugin storage, and open direct links on archive.org. As an indexer
//! (`indexer.search`) it answers each item's files as direct links and its
//! torrent, for a download client: for those types, and for comics (the
//! Archive's `comics` collection) and games (its software). Its covers are streamed through
//! `/v1/images`, and offered as `artwork` for any item naming an Archive
//! item (`iarchive`).

use std::collections::BTreeMap;

use async_trait::async_trait;
use futures::{StreamExt, stream};
use palantarr_sdk::integration::{Artwork, Configured, Datasets, Integration, Requests, Views};
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind,
    ImageSize, IndexerSearchRequest, IndexerSearchResponse, Item, ItemRef, ItemStatus, LibraryQuery, Manifest,
    MediaType, OfferedCapability, PluginCheck, PluginReport, Release, RequestOutcome, RequestStatus, SearchQuery,
    SearchResult, Setting, SettingKind, http, image_ref, protocol,
    runtime::{self, ImageResponse, Kept, PluginError},
    service,
};
use palantarr_titles::{
    comic::COMIC_EXTENSIONS,
    media_type::{AUDIOBOOK, BOOK, COMIC, GAME, MOVIE, SERIES},
    scheme::IARCHIVE,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const SAVED: Kept<ArchiveDoc> = Kept::new("saved-items");
const DEFAULT_API: &str = "https://archive.org";
/// The `/v1/images` reference of an item's cover: `item/<identifier>`.
const COVER: &str = "item/";
/// The indexer's name on its releases.
const INDEXER: &str = "Internet Archive";
/// The items an `indexer.search` reads the files of (a request each), of
/// the first it's answered.
const SEARCHED_ITEMS: usize = 10;
const SEARCHED_ROWS: usize = 50;
const ITEMS_AT_ONCE: usize = 5;
/// The files a release is made of, by media type (an audiobook's are its
/// chapters: its torrent is the release).
const VIDEO_FILES: &[&str] = &["mp4", "m4v", "mkv", "avi", "mpg", "mpeg", "ogv", "webm", "mov"];
const BOOK_FILES: &[&str] = &["epub", "pdf", "mobi", "azw3"];
/// A game's files: the archives and disc images software is kept in, and
/// cartridge ROMs.
const GAME_FILES: &[&str] =
    &["zip", "7z", "iso", "chd", "exe", "appimage", "nes", "sfc", "smc", "gb", "gbc", "gba", "n64", "z64", "nds"];
/// The media types it indexes: its own, plus series, comics, and games, which it
/// holds as video, texts, and software.
const INDEXED: &[&str] = &[MOVIE, SERIES, BOOK, AUDIOBOOK, COMIC, GAME];

#[derive(Clone, Default)]
pub struct ArchiveOrg {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("apiUrl", "Internet Archive URL", SettingKind::Url)
            .default_value(DEFAULT_API)
            .describe("Internet Archive base URL (defaults to https://archive.org)"),
    ]
}

pub struct Config {
    api_url: String,
}

impl Config {
    fn now() -> Config {
        let s = runtime::settings();
        Config { api_url: s.url("apiUrl").unwrap_or(DEFAULT_API).to_owned() }
    }
}

#[derive(Deserialize)]
struct SearchEnvelope {
    response: SearchBody,
}

#[derive(Deserialize)]
struct SearchBody {
    #[serde(rename = "numFound", default)]
    num_found: i64,
    #[serde(default)]
    docs: Vec<ArchiveDoc>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ArchiveDoc {
    identifier: String,
    #[serde(default)]
    title: Option<Value>,
    #[serde(default)]
    creator: Option<Value>,
    /// What it's about: a list, or one text split by `;`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<Value>,
    #[serde(default)]
    description: Option<Value>,
    #[serde(default)]
    mediatype: Option<String>,
    #[serde(default)]
    year: Option<Value>,
    #[serde(default)]
    downloads: Option<i64>,
    /// When it was published on the Archive (`YYYY-MM-DD HH:MM:SS`, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publicdate: Option<String>,
    /// The licence or public-domain tool its uploader chose (a URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    licenseurl: Option<String>,
    /// Its uploader's rights statement, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rights: Option<Value>,
    /// What the Archive found of a scan's copyright (`NOT_IN_COPYRIGHT`).
    #[serde(default, rename = "possible-copyright-status", skip_serializing_if = "Option::is_none")]
    copyright_status: Option<String>,
    /// Other catalogues' ids (`urn:imdb:tt...`).
    #[serde(default, rename = "external-identifier", skip_serializing_if = "Option::is_none")]
    external_identifier: Option<Value>,
}

#[derive(Deserialize)]
struct MetadataEnvelope {
    metadata: Option<ArchiveDoc>,
    #[serde(default)]
    files: Vec<ArchiveFile>,
    #[serde(default)]
    item_size: Option<i64>,
}

impl ArchiveDoc {
    /// Whether it's public domain or under a Creative Commons licence, as
    /// the Archive records it: a Creative Commons licence or public-domain
    /// tool (mark, CC0) as its licence, rights stating "Public domain...", or a
    /// scan the Archive found not in copyright. What an `indexer.search`
    /// offers.
    fn is_licensed(&self) -> bool {
        self.licenseurl.as_deref().is_some_and(|l| l.contains("creativecommons.org/"))
            || self.copyright_status.as_deref().is_some_and(|s| s.trim() == "NOT_IN_COPYRIGHT")
            || first_str(self.rights.as_ref())
                .is_some_and(|r| r.get(..13).is_some_and(|p| p.eq_ignore_ascii_case("public domain")))
    }
}

/// One of an item's files, as its metadata lists it.
#[derive(Deserialize)]
struct ArchiveFile {
    name: String,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    size: Option<String>,
    /// A video's picture height in pixels, as a number in a string.
    #[serde(default)]
    height: Option<String>,
}

impl ArchiveFile {
    fn extension(&self) -> String {
        self.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
    }
}

fn first_str(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(arr) => {
            arr.iter().find_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
        }
        _ => None,
    }
}

/// Each of its creators, trimmed, blanks left out.
fn authors_of(doc: &ArchiveDoc) -> Vec<String> {
    names_in(doc.creator.as_ref()).into_iter().filter_map(named).collect()
}

/// Each of its subjects, trimmed, blanks left out.
fn subjects_of(doc: &ArchiveDoc) -> Vec<String> {
    names_in(doc.subject.as_ref()).into_iter().flat_map(|s| s.split(';')).filter_map(named).collect()
}

/// The texts of `v`, a list or the one.
fn names_in(v: Option<&Value>) -> Vec<&str> {
    match v {
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(s)) => vec![s.as_str()],
        _ => vec![],
    }
}

/// `text` trimmed, unless it's blank.
fn named(text: &str) -> Option<String> {
    Some(text.trim()).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn map_media_type(mt: Option<&str>) -> Option<&'static str> {
    match mt?.to_ascii_lowercase().as_str() {
        "movies" => Some(MOVIE),
        "texts" => Some(BOOK),
        "audio" => Some(AUDIOBOOK),
        _ => None,
    }
}

fn archive_mediatype_filter(mt: Option<&str>) -> &'static str {
    match mt {
        Some(MOVIE | SERIES) => "mediatype:movies",
        Some(BOOK) => "mediatype:texts",
        Some(AUDIOBOOK) => "mediatype:audio",
        Some(COMIC) => "mediatype:texts AND collection:comics",
        Some(GAME) => "mediatype:software",
        _ => "mediatype:(movies OR texts OR audio)",
    }
}

/// The files a release of `media_type` is made of, by extension. A comic's
/// are its archives: a comic's PDF is the one the Archive makes of every
/// text.
fn release_files(media_type: Option<&str>) -> Vec<&'static str> {
    match media_type {
        Some(MOVIE | SERIES) => VIDEO_FILES.to_vec(),
        Some(BOOK) => BOOK_FILES.to_vec(),
        Some(COMIC) => COMIC_EXTENSIONS.iter().copied().filter(|e| *e != "pdf").collect(),
        Some(GAME) => GAME_FILES.to_vec(),
        _ => vec![],
    }
}

/// The fields its types declare. Its items have no `genre`, only their
/// uploaders' subjects: it's declared as what these types are browsed by,
/// for the copies merged with other plugins'.
fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::genre(),
        Field::subject(),
        Field::year(),
        Field::new("downloads", "Downloads", FieldKind::Number),
    ]
}

fn to_item(doc: &ArchiveDoc, base: &str) -> Option<Item> {
    let mt = map_media_type(doc.mediatype.as_deref())?;
    let title = first_str(doc.title.as_ref()).unwrap_or_else(|| doc.identifier.clone());
    let authors = authors_of(doc);
    let mut f = BTreeMap::new();
    if !authors.is_empty() {
        f.insert("author".into(), json!(authors));
    }
    let subjects = subjects_of(doc);
    if !subjects.is_empty() {
        f.insert("subject".into(), json!(subjects));
    }
    if let Some(y) = first_str(doc.year.as_ref()).and_then(|s| palantarr_sdk::year_of(&s)) {
        f.insert("year".into(), json!(y));
    }
    if let Some(dl) = doc.downloads {
        f.insert("downloads".into(), json!(dl));
    }
    Some(Item {
        id: doc.identifier.clone(),
        media_type: mt.into(),
        title,
        subtitle: (!authors.is_empty()).then(|| authors.join(", ")),
        overview: first_str(doc.description.as_ref()),
        image: cover_ref(&doc.identifier),
        link: Some(format!("{base}/details/{}", doc.identifier)),
        available: true,
        content_rating: None,
        fields: f,
        external_ids: BTreeMap::from([(IARCHIVE.into(), doc.identifier.clone())]),
        ..Default::default()
    })
}

/// Whether `id` can be an Archive identifier: letters, digits, `_`, `-`
/// and `.`, not starting with `.`.
fn is_identifier(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// The `/v1/images` reference of item `id`'s cover, if it's an identifier.
fn cover_ref(id: &str) -> Option<String> {
    is_identifier(id).then(|| image_ref(format!("{COVER}{id}")))
}

/// A link to one of an item's files.
fn file_url(base: &str, id: &str, name: &str) -> String {
    let path: Vec<String> = name.split('/').map(http::encode_component).collect();
    format!("{base}/download/{id}/{}", path.join("/"))
}

/// The ids an item names for itself: `urn:imdb:` identifiers, and a TMDB
/// id its own identifier ends in (`...-tmdb5698`).
fn item_ids(doc: &ArchiveDoc) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    let named: Vec<String> = match &doc.external_identifier {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => vec![],
    };
    if let Some(imdb) = named.iter().find_map(|n| n.strip_prefix("urn:imdb:")) {
        ids.insert(palantarr_titles::scheme::IMDB.into(), imdb.to_owned());
    }
    let tmdb = doc
        .identifier
        .rsplit_once("tmdb")
        .map(|(_, n)| n)
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if let Some(tmdb) = tmdb {
        ids.insert(palantarr_titles::scheme::TMDB.into(), tmdb.to_owned());
    }
    ids
}

/// An item's releases: each of its files of the media type asked (else its
/// own), as a direct link, and its torrent.
fn releases(
    doc: &ArchiveDoc,
    asked: Option<&str>,
    files: &[ArchiveFile],
    item_size: Option<i64>,
    base: &str,
) -> Vec<Release> {
    let kinds = release_files(asked.or_else(|| map_media_type(doc.mediatype.as_deref())));
    let release = |title: String, url: String, size: i64| Release {
        title,
        guid: url.clone(),
        indexer: INDEXER.into(),
        size_bytes: size,
        download_url: Some(url),
        info_url: Some(format!("{base}/details/{}", doc.identifier)),
        publish_date: doc.publicdate.as_deref().map(|d| format!("{}Z", d.trim().replacen(' ', "T", 1))),
        external_ids: item_ids(doc),
        ..Default::default()
    };
    let mut out: Vec<Release> = files
        .iter()
        .filter(|f| kinds.contains(&f.extension().as_str()))
        .map(|f| {
            let name = f.name.rsplit('/').next().unwrap_or(&f.name).to_owned();
            let size = f.size.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
            let video_height = f.height.as_deref().and_then(|h| h.trim().parse().ok()).filter(|h| *h > 0);
            Release { video_height, ..release(name, file_url(base, &doc.identifier, &f.name), size) }
        })
        .collect();
    if let Some(t) = files.iter().find(|f| f.format.as_deref() == Some("Archive BitTorrent")) {
        let title = first_str(doc.title.as_ref()).unwrap_or_else(|| doc.identifier.clone());
        out.push(Release {
            protocol: protocol::TORRENT.into(),
            ..release(title, file_url(base, &doc.identifier, &t.name), item_size.unwrap_or(0))
        });
    }
    out
}

impl ArchiveOrg {
    async fn advanced_search(&self, c: &Config, query: &str, rows: usize) -> Result<SearchBody, PluginError> {
        self.advanced_search_sorted(c, query, rows, None).await
    }

    async fn advanced_search_sorted(
        &self,
        c: &Config,
        query: &str,
        rows: usize,
        sort: Option<&str>,
    ) -> Result<SearchBody, PluginError> {
        let mut pairs = vec![
            ("q", query.to_owned()),
            ("output", "json".into()),
            ("rows", rows.to_string()),
            ("fl[]", "identifier".into()),
            ("fl[]", "title".into()),
            ("fl[]", "creator".into()),
            ("fl[]", "subject".into()),
            ("fl[]", "description".into()),
            ("fl[]", "mediatype".into()),
            ("fl[]", "year".into()),
            ("fl[]", "downloads".into()),
            ("fl[]", "licenseurl".into()),
            ("fl[]", "rights".into()),
            ("fl[]", "possible-copyright-status".into()),
        ];
        if let Some(sort) = sort {
            pairs.push(("sort[]", sort.to_owned()));
        }
        let resp = self
            .http
            .get(format!("{}/advancedsearch.php", c.api_url))
            .query_pairs(&pairs)
            .send()
            .await
            .map_err(PluginError::upstream)?;
        let env: SearchEnvelope = resp
            .error_for_status()
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected archive.org response: {e}")))?;
        Ok(env.response)
    }

    async fn fetch_metadata(&self, c: &Config, id: &str) -> Result<Option<ArchiveDoc>, PluginError> {
        Ok(self.fetch_item(c, id).await?.and_then(|e| e.metadata))
    }

    /// An item's metadata and files.
    async fn fetch_item(&self, c: &Config, id: &str) -> Result<Option<MetadataEnvelope>, PluginError> {
        let resp = self
            .http
            .get(format!("{}/metadata/{}", c.api_url, http::encode_component(id)))
            .send()
            .await
            .map_err(PluginError::upstream)?;
        if resp.status() == 404 {
            return Ok(None);
        }
        let mut env: MetadataEnvelope = resp
            .error_for_status()
            .map_err(PluginError::upstream)?
            .json()
            .map_err(|e| PluginError::Upstream(format!("unexpected archive.org metadata: {e}")))?;
        env.metadata = env.metadata.filter(|m| !m.identifier.is_empty());
        Ok(Some(env))
    }

    /// `indexer.search`: the files of the items whose titles hold the
    /// words asked, or with no query the newest items'. IDs alone match
    /// nothing: the Archive isn't searched by them.
    async fn indexer_search(&self, c: &Config, payload: Value) -> Result<Value, PluginError> {
        let req: IndexerSearchRequest =
            serde_json::from_value(payload).map_err(|e| PluginError::BadRequest(format!("invalid search: {e}")))?;
        let wanted = req.media_type.as_deref();
        let words = req.query.replace(['"', '(', ')', ':'], " ");
        if wanted.is_some_and(|t| !INDEXED.contains(&t)) || (words.trim().is_empty() && !req.is_feed()) {
            return Ok(json!(IndexerSearchResponse::default()));
        }
        let filter = archive_mediatype_filter(wanted);
        let body = if req.is_feed() {
            self.advanced_search_sorted(c, filter, SEARCHED_ROWS, Some("publicdate desc")).await?
        } else {
            self.advanced_search(c, &format!("title:({}) AND {filter}", words.trim()), SEARCHED_ROWS).await?
        };
        let ids: Vec<String> =
            body.docs.iter().filter(|d| d.is_licensed()).take(SEARCHED_ITEMS).map(|d| d.identifier.clone()).collect();
        let read: Vec<_> = stream::iter(ids)
            .map(|id| async move { self.fetch_item(c, &id).await })
            .buffered(ITEMS_AT_ONCE)
            .collect()
            .await;
        // An item that doesn't answer is left out; the search fails only if none do.
        if let Some(Err(e)) = read.iter().find(|r| r.is_err()).filter(|_| read.iter().all(Result::is_err)) {
            return Err(PluginError::Upstream(e.to_string()));
        }
        let mut results = Vec::new();
        for item in read.into_iter().flatten().flatten() {
            if let Some(meta) = &item.metadata {
                results.extend(releases(meta, wanted, &item.files, item.item_size, &c.api_url));
            }
        }
        let results = results.into_iter().skip(req.offset.unwrap_or(0)).take(req.limit.unwrap_or(usize::MAX)).collect();
        Ok(json!(IndexerSearchResponse { results }))
    }
}

#[async_trait]
impl Datasets for ArchiveOrg {
    async fn dataset(&self, _c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "items" {
            return Err(PluginError::Unsupported);
        }
        let saved = SAVED.all().await?;
        let rows = saved
            .iter()
            .filter_map(|d| {
                let mt = map_media_type(d.mediatype.as_deref())?;
                let mut authors = authors_of(d);
                if authors.is_empty() {
                    authors.push("Unknown".into());
                }
                Some(BTreeMap::from([
                    ("title".into(), json!(first_str(d.title.as_ref()).unwrap_or_else(|| d.identifier.clone()))),
                    ("media_type".into(), json!(mt)),
                    ("author".into(), json!(authors)),
                    ("downloads".into(), json!(d.downloads.unwrap_or(0))),
                ]))
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for ArchiveOrg {
    async fn request(&self, c: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        let found = async { Ok(self.fetch_metadata(c, &item.item_id).await?.map(|d| (d.identifier.clone(), d))) };
        if let Err(declined) = SAVED.request(&self.manifest(), &item, found).await? {
            return Ok(declined);
        }
        Ok(RequestOutcome {
            status: RequestStatus::Available,
            message: Some("Saved to Internet Archive library".into()),
        })
    }

    async fn request_status(&self, _c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        SAVED.available(items).await
    }
}

#[async_trait]
impl Views for ArchiveOrg {
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if !matches!(media_type, MOVIE | BOOK | AUDIOBOOK) {
            return Ok(None);
        }
        Ok(self.fetch_metadata(c, id).await?.as_ref().and_then(|d| to_item(d, &c.api_url)))
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let saved = SAVED.all().await?;
        Ok(saved.iter().filter_map(|d| to_item(d, &c.api_url)).filter(|i| q.wants_media(&i.media_type)).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if q.media_type.as_deref().is_some_and(|t| !matches!(t, MOVIE | BOOK | AUDIOBOOK)) {
            return Ok(vec![]);
        }
        let clean = q.q.replace('"', " ");
        let lucene = format!("({clean}) AND {}", archive_mediatype_filter(q.media_type.as_deref()));
        let body = self.advanced_search(c, &lucene, 30).await?;
        let marked = SAVED.marked(&body.docs, |d| d.identifier.as_str()).await?;
        Ok(marked
            .into_iter()
            .filter_map(|(d, in_library)| Some(SearchResult { in_library, item: to_item(d, &c.api_url)? }))
            .collect())
    }

    /// An item's cover, for `item/<identifier>`, as the Archive serves it;
    /// `None` for another reference.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(id) = reference.strip_prefix(COVER).filter(|id| is_identifier(id)) else {
            return Ok(None);
        };
        let url = format!("{}/services/img/{id}", c.api_url);
        let resp = self.http.get(url).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

#[async_trait]
impl Artwork for ArchiveOrg {
    /// A cover for each item naming an Archive item: its `/v1/images`
    /// reference, the Archive not asked until it's shown.
    async fn artwork_resolve(&self, _c: &Config, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        Ok(req.covers(IARCHIVE, cover_ref))
    }
}

impl Configured for ArchiveOrg {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for ArchiveOrg {
    fn manifest(&self) -> Manifest {
        let mk = |id, name, icon| {
            let mut mt = MediaType::new(id, name).icon(icon).browsed_by(Field::genre().id);
            mt.fields = fields();
            palantarr_titles::table::logged(mt)
        };
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Source, palantarr_sdk::uses::Use::Indexer],
            id: "archive-org-integration".into(),
            name: "Internet Archive".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![
                mk(MOVIE, "Movies", palantarr_sdk::icon::FILM),
                mk(BOOK, "Books", palantarr_sdk::icon::BOOK),
                mk(AUDIOBOOK, "Audiobooks", palantarr_sdk::icon::HEADPHONES),
            ],
            offers: OfferedCapability::everyones_library(OfferedCapability::each(&service::SOURCE))
                .into_iter()
                .chain([OfferedCapability::new(service::INDEXER_SEARCH)
                    .media_types(INDEXED)
                    .tag(protocol::HTTP)
                    .tag(protocol::HTTPS)
                    .tag(protocol::TORRENT)])
                .chain([OfferedCapability::new(service::ARTWORK)])
                .collect(),
            artwork_roles: vec![ArtworkRole::Cover],
            artwork_schemes: vec![IARCHIVE.into()],
            // An item's cover is served from one of the Archive's data nodes.
            allowed_hosts: vec!["archive.org".into(), "*.archive.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Internet Archive reachable".into() }],
            datasets: vec![Dataset {
                id: "items".into(),
                label: "Internet Archive saved items".into(),
                description: Some("Saved Internet Archive movies, books and audiobooks.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::author(),
                    Field::new("downloads", "Downloads", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "archive-org-by-type".into(),
                name: "Internet Archive items by type".into(),
                description: Some("Saved Internet Archive items grouped by media type.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Items",
                        "source": "dataset:archive-org-integration:items",
                        "metric": { "kind": "count" },
                        "group_by": "media_type",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(
                    "Internet Archive",
                    "Internet Archive brings public-domain films, books and audiobooks into palantarr.",
                ),
                Doc::administering("Internet Archive", "Public-domain films, books and audio from archive.org."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        CheckOutcome::of(self.advanced_search(c, "mediatype:movies", 1).await, |b| {
            format!("Internet Archive reachable ({} films indexed)", b.num_found)
        })
    }
}

palantarr_sdk::broker_indexer!(ArchiveOrg);

palantarr_sdk::lacks!(ArchiveOrg: Assets, Watching, Arrivals, Jobs);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<ArchiveOrg>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::testing::{FakeServer, everyones_library};

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = ArchiveOrg::default();
        assert!(p.manifest().problems().is_empty());
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn what_it_saved_is_the_same_for_every_user() {
        let p = ArchiveOrg::default();
        let c = Config { api_url: DEFAULT_API.into() };
        FakeServer::serving(async {
            SAVED
                .keep(
                    "7",
                    &serde_json::from_value::<ArchiveDoc>(
                        json!({ "identifier": "7", "title": "Middlemarch", "mediatype": "texts" }),
                    )
                    .unwrap(),
                )
                .await
                .unwrap();
            let held = everyones_library(&p.manifest(), || p.library(&c, LibraryQuery::default())).await;
            assert_eq!(held[0].title, "Middlemarch");
        })
        .await;
    }

    #[test]
    fn it_indexes_comics_and_games_but_holds_none() {
        let m = ArchiveOrg::default().manifest();
        for t in [SERIES, COMIC, GAME] {
            assert!(m.offer(service::INDEXER_SEARCH, Some(t), None).is_some(), "{t}");
            assert_eq!(m.offer(service::LIBRARY, Some(t), None), None, "{t}");
        }
        assert!(m.offer(service::INDEXER_SEARCH, Some(MOVIE), None).is_some());
        assert_eq!(m.offer(service::INDEXER_SEARCH, Some("podcast"), None), None);
    }

    #[test]
    fn its_creators_are_the_shared_authors() {
        assert!(fields().contains(&Field::author()));
        let doc = |creator: Value| {
            let d = json!({"identifier": "a", "mediatype": "texts", "creator": creator});
            to_item(&serde_json::from_value(d).unwrap(), "https://archive.org").unwrap()
        };
        assert_eq!(doc(json!("Ann One")).fields["author"], json!(["Ann One"]));
        let two = doc(json!(["Ann One", " ", "Bo Two"]));
        assert_eq!(
            (&two.fields["author"], two.subtitle.as_deref()),
            (&json!(["Ann One", "Bo Two"]), Some("Ann One, Bo Two"))
        );
        assert!(!doc(json!([])).fields.contains_key("author"));
    }

    #[test]
    fn its_uploaders_subjects_are_subjects_never_genres() {
        for mediatype in ["texts", "audio", "movies"] {
            let d = json!({"identifier": "a", "mediatype": mediatype, "subject": "cats; old films"});
            let of = to_item(&serde_json::from_value(d).unwrap(), "https://archive.org").unwrap().fields;
            assert_eq!((&of["subject"], of.get("genre")), (&json!(["cats", "old films"]), None));
        }
        let types = ArchiveOrg::default().manifest().media_types;
        assert!(types.iter().all(|t| t.browse_by.as_deref() == Some("genre")));
    }

    #[test]
    fn an_item_names_its_identifier_as_its_archive_id() {
        let doc: ArchiveDoc = serde_json::from_value(json!({ "identifier": "a_film", "mediatype": "movies" })).unwrap();
        let item = to_item(&doc, "https://archive.org").unwrap();
        assert_eq!(item.external_ids, BTreeMap::from([(palantarr_titles::scheme::IARCHIVE.into(), "a_film".into())]));
    }

    #[test]
    fn its_items_cover_is_its_own_image_reference() {
        let doc: ArchiveDoc = serde_json::from_value(json!({ "identifier": "a_film", "mediatype": "movies" })).unwrap();
        assert_eq!(to_item(&doc, "https://archive.org").unwrap().image.as_deref(), Some("plugin-image:item/a_film"));
    }

    #[tokio::test]
    async fn artwork_answers_a_cover_for_an_archive_item_and_nothing_for_others() {
        use palantarr_sdk::{ArtworkRole, testing::artwork_lookup};
        let lookup = |ids: &[(&str, &str)], roles| artwork_lookup(AUDIOBOOK, ids, roles);
        let items = vec![
            lookup(&[("iarchive", "a_book_librivox"), ("librivox", "84")], vec![ArtworkRole::Cover]),
            lookup(&[("librivox", "84")], vec![ArtworkRole::Cover]),
            lookup(&[("iarchive", "../escape")], vec![]),
            lookup(&[("iarchive", "a_book_librivox")], vec![ArtworkRole::Backdrop]),
        ];
        let c = Config { api_url: "http://unused.example".into() };
        let covers = palantarr_sdk::testing::resolved_covers(&ArchiveOrg::default(), &c, items).await;
        assert_eq!(covers, [Some("plugin-image:item/a_book_librivox".to_owned()), None, None, None]);
    }

    #[tokio::test]
    async fn an_items_image_is_the_archives_streamed_as_it_comes() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/services/img/a_film") {
                Answer::text("image/png", b"png".to_vec()).with_header("cache-control", "max-age=60")
            } else {
                Answer::status(404)
            }
        })
        .await;
        let c = Config { api_url: up.url().into() };
        let p = ArchiveOrg::default();
        let img = p.image(&c, "item/a_film", ImageSize::Card).await.unwrap().unwrap();
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/png", b"png".as_slice()));
        assert_eq!(img.cache_control.as_deref(), Some("max-age=60"));
        assert_eq!(p.image(&c, "item/gone", ImageSize::Card).await.unwrap(), None);
        for refused in ["item/", "item/../metadata", "other/a_film", "item/a film"] {
            assert_eq!(p.image(&c, refused, ImageSize::Card).await.unwrap(), None, "{refused}");
        }
        assert_eq!(up.asked().len(), 2, "a reference not an item's asks nothing");
    }

    #[test]
    fn a_file_link_is_encoded_a_segment_at_a_time() {
        assert_eq!(
            file_url("https://archive.org", "an_item", "sub dir/The Film (1903).mp4"),
            "https://archive.org/download/an_item/sub%20dir/The%20Film%20%281903%29.mp4"
        );
    }

    #[test]
    fn an_item_names_its_imdb_and_tmdb_ids() {
        let doc: ArchiveDoc = serde_json::from_value(json!({
            "identifier": "the-great-train-robbery-1903-tmdb5698",
            "external-identifier": ["urn:imdb:tt0000439", "urn:oclc:123"]
        }))
        .unwrap();
        assert_eq!(
            item_ids(&doc),
            BTreeMap::from([("imdb".into(), "tt0000439".into()), ("tmdb".into(), "5698".into())])
        );
        let plain: ArchiveDoc = serde_json::from_value(json!({ "identifier": "tmdb-fans-collection" })).unwrap();
        assert!(item_ids(&plain).is_empty(), "a word, not an id");
    }

    #[tokio::test]
    async fn the_feed_is_the_newest_licensed_items_files_and_one_failing_is_left_out() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            if asked.is("GET", "/advancedsearch.php") {
                Answer::json(json!({"response": {"numFound": 2, "docs": [
                    {"identifier": "unstated", "mediatype": "movies"},
                    {"identifier": "failing", "mediatype": "movies", "licenseurl": "https://creativecommons.org/licenses/by/4.0/"},
                    {"identifier": "newest", "mediatype": "movies", "licenseurl": "https://creativecommons.org/publicdomain/mark/1.0/"}
                ]}}))
            } else if asked.is("GET", "/metadata/failing") {
                Answer::status(500)
            } else if asked.is("GET", "/metadata/newest") {
                Answer::json(json!({
                    "metadata": {"identifier": "newest", "title": "A Film", "mediatype": "movies", "publicdate": "2026-12-01 10:00:00"},
                    "files": [{"name": "A Film (1925).mp4", "format": "h.264", "size": "123"}, {"name": "A Film (1925).jpg", "format": "JPEG"}]
                }))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let got = ArchiveOrg::default()
            .indexer_search(&Config { api_url: up.url().into() }, json!({ "media_type": "movie" }))
            .await
            .unwrap();
        let titles: Vec<&str> =
            got["results"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["A Film (1925).mp4"], "{got}");
        assert_eq!(got["results"][0]["publish_date"], "2026-12-01T10:00:00Z");
        let asked = up.asked().into_iter().find(|a| a.path == "/advancedsearch.php").expect("a search");
        assert_eq!(asked.query_value("sort[]").as_deref(), Some("publicdate desc"));
        assert_eq!(asked.query_value("q").as_deref(), Some("mediatype:movies"));
        assert!(!up.asked().iter().any(|a| a.path == "/metadata/unstated"), "an item with no licence isn't read");
    }

    #[test]
    fn public_domain_is_what_the_archive_records_of_it_not_only_creative_commons() {
        let doc = |v: Value| serde_json::from_value::<ArchiveDoc>(v).unwrap().is_licensed();
        assert!(doc(json!({"identifier": "a", "licenseurl": "https://creativecommons.org/licenses/by/4.0/"})));
        assert!(doc(json!({"identifier": "b", "licenseurl": "http://creativecommons.org/publicdomain/mark/1.0/"})));
        assert!(doc(json!({"identifier": "c", "possible-copyright-status": "NOT_IN_COPYRIGHT"})), "a scan");
        assert!(doc(json!({"identifier": "d", "rights": "Public Domain"})), "an uploader's statement");
        assert!(doc(json!({"identifier": "e", "rights": ["Public domain in the USA."]})));
        assert!(!doc(json!({"identifier": "f"})), "nothing stated");
        assert!(!doc(json!({"identifier": "g", "rights": "Not public domain: all rights reserved"})));
        assert!(!doc(json!({"identifier": "h", "possible-copyright-status": "UNKNOWN"})));
    }

    #[tokio::test]
    async fn a_search_asks_for_what_says_an_item_is_public_domain() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|_| Answer::json(json!({"response": {"numFound": 0, "docs": []}}))).await;
        ArchiveOrg::default()
            .indexer_search(&Config { api_url: up.url().into() }, json!({ "query": "a film" }))
            .await
            .unwrap();
        let asked = up.asked().into_iter().find(|a| a.path == "/advancedsearch.php").expect("a search");
        for f in ["licenseurl", "rights", "possible-copyright-status"] {
            assert!(asked.query.split('&').any(|p| p.ends_with(&format!("={f}"))), "{f} in {}", asked.query);
        }
    }

    #[tokio::test]
    async fn archive_org_search_metadata_and_request_work() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| {
            let doc = json!({
                "identifier": "night_of_the_living_dead",
                "title": "Night of the Living Dead",
                "creator": "George A. Romero",
                "mediatype": "movies",
                "year": "1968",
                "downloads": 1500000
            });
            if asked.is("GET", "/metadata/night_of_the_living_dead") {
                Answer::json(json!({"metadata": doc}))
            } else if asked.is("GET", "/advancedsearch.php") {
                Answer::json(json!({"response":{"numFound": 123456, "docs": [doc]}}))
            } else {
                Answer::status(404)
            }
        })
        .await;
        let url = up.url().to_owned();
        let plugin = ArchiveOrg::default();
        let cfg = Config { api_url: url };
        assert!(plugin.check_upstream(&cfg).await.ok);
        let hits = plugin
            .search(&cfg, SearchQuery { q: "living dead".into(), media_type: Some("movie".into()) })
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].item.media_type, "movie");
        assert_eq!(hits[0].item.fields["year"], 1968);
        let req = plugin.request(&cfg, ItemRef::new("movie", "night_of_the_living_dead")).await.unwrap();
        assert_eq!(req.status, RequestStatus::Available);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::Upstream;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    #[tokio::test]
    async fn held_to_what_archive_answers() {
        // Who made, uploaded or edited an item is a person, and nothing indexer.search reads.
        let up = Upstream::start(DIR).await.hiding(&["creator", "uploader", "updater"]);
        let c = Config { api_url: up.url().into() };
        let a = ArchiveOrg::default();
        up.hold(async |case| palantarr_corpus::answered(&a, &c, case).await).await;
    }
}
