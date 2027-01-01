//! palantarr-plugin-gutenberg-integration: zero-config public-domain books
//! from Project Gutenberg's own catalogue, through its OPDS feeds (the route
//! it offers applications; its web pages are for people only). Search any
//! book, request it to save into plugin storage, and open its page there.

use palantarr_sdk::integration::{Assets, Configured, Datasets, Integration, Requests, Views};
use palantarr_titles::media_type::BOOK;
use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{
    AssetRole, AssetsResponse, CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, ImageSize, Item, ItemRef,
    ItemStatus, LibraryQuery, Manifest, MediaAsset, MediaType, OfferedCapability, PluginCheck, PluginReport,
    RequestOutcome, RequestStatus, SearchQuery, SearchResult, Setting, SettingKind, http, image_ref,
    runtime::{self, AssetSource, ImageResponse, Kept, PluginError, asset_parts},
    service,
};
use palantarr_xml::Element;
use serde::{Deserialize, Serialize};
use serde_json::json;

const SAVED: Kept<GutenbergBook> = Kept::new("saved-books");
const DEFAULT_URL: &str = "https://www.gutenberg.org";
/// A book's cover, as its feed links it.
const COVER: &str = "http://opds-spec.org/image";

/// The `/v1/images` reference of a book's cover: `book/<number>`.
const COVER_REF: &str = "book/";
/// The scheme of a subject heading (the Library of Congress's).
const SUBJECTS: &str = "http://purl.org/dc/terms/LCSH";

#[derive(Clone, Default)]
pub struct Gutenberg {
    http: http::Client,
}

fn settings() -> Vec<Setting> {
    vec![
        Setting::new("apiUrl", "Project Gutenberg URL", SettingKind::Url)
            .default_value(DEFAULT_URL)
            .describe("Project Gutenberg, whose OPDS catalogue is read (defaults to https://www.gutenberg.org)"),
        Setting::new("language", "Language filter", SettingKind::Text)
            .describe("Optional language filter for searches, e.g. en"),
    ]
}

pub struct Config {
    api_url: String,
    language: Option<String>,
}

impl Config {
    fn now() -> Config {
        let s = runtime::settings();
        Config {
            api_url: s.url("apiUrl").unwrap_or(DEFAULT_URL).to_owned(),
            language: s.str("language").map(str::to_owned),
        }
    }
}

/// A book, as Gutenberg's catalogue describes it.
#[derive(Clone, Default, Serialize, Deserialize)]
struct GutenbergBook {
    /// Its ebook number.
    id: String,
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    subjects: Vec<String>,
    #[serde(default)]
    downloads: Option<i64>,
    #[serde(default)]
    image: Option<String>,
}

/// One `<entry>` of an Atom feed, as far as the plugin reads it.
#[derive(Default)]
struct Entry {
    id: String,
    title: String,
    /// Its `<content>`'s text, a line per paragraph.
    content: Vec<String>,
    authors: Vec<String>,
    languages: Vec<String>,
    /// `(scheme, term)`.
    categories: Vec<(String, String)>,
    /// `(rel, href)`.
    links: Vec<(String, String)>,
}

/// An Atom feed's entries. An element's text is its own and its children's,
/// so a paragraph holding a link reads whole.
fn parse_feed(xml: &str) -> Result<Vec<Entry>, String> {
    let doc = palantarr_xml::parse(xml).map_err(|e| e.to_string())?;
    Ok(doc.descendants().filter(|e| e.name == "entry").map(read_entry).collect())
}

fn read_entry(e: &Element) -> Entry {
    let text = |e: &Element| e.text().split_whitespace().collect::<Vec<_>>().join(" ");
    let attr = |e: &Element, name: &str| e.attr(name).unwrap_or_default().to_owned();
    let mut entry = Entry::default();
    for c in e.elements() {
        match c.name.as_str() {
            "id" => entry.id = text(c),
            "title" => entry.title = text(c),
            "author" => entry.authors.extend(c.elements().filter(|n| n.name == "name").map(text)),
            "dcterms:language" => entry.languages.push(text(c)),
            "category" => entry.categories.push((attr(c, "scheme"), attr(c, "term"))),
            "link" => entry.links.push((attr(c, "rel"), attr(c, "href"))),
            "content" => {
                entry.content.extend(c.descendants().filter(|p| p.name == "p").map(text));
                let whole = text(c);
                if entry.content.is_empty() && !whole.is_empty() {
                    entry.content.push(whole);
                }
            }
            _ => {}
        }
    }
    entry
}
/// The ebook number a search entry links to (`.../ebooks/1342.opds`).
fn book_number(id: &str) -> Option<&str> {
    let n = id.strip_suffix(".opds")?.rsplit_once("/ebooks/")?.1;
    is_book_number(n).then_some(n)
}

fn is_book_number(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

/// A search entry: a book, its author the content (or, with none named, its
/// downloads). Others (the authors and subjects matched) aren't books.
fn searched_book(e: &Entry) -> Option<GutenbergBook> {
    let id = book_number(&e.id)?;
    let authors = e.content.iter().filter(|c| !c.ends_with(" downloads")).cloned().collect();
    Some(GutenbergBook { id: id.to_owned(), title: e.title.clone(), authors, ..Default::default() })
}

/// A book's own feed: its first entry is the book (`urn:gutenberg:<n>:...`).
fn described_book(id: &str, entries: &[Entry]) -> Option<GutenbergBook> {
    let e = entries.iter().find(|e| e.id.starts_with(&format!("urn:gutenberg:{id}:")))?;
    let downloads = e.content.iter().find_map(|c| c.strip_prefix("Downloads:")?.trim().parse().ok());
    Some(GutenbergBook {
        id: id.to_owned(),
        title: e.title.clone(),
        authors: e.authors.clone(),
        languages: e.languages.clone(),
        subjects: e.categories.iter().filter(|(s, _)| s == SUBJECTS).map(|(_, t)| t.clone()).collect(),
        downloads,
        image: e.links.iter().find(|(rel, _)| rel == COVER).map(|(_, href)| href.clone()),
    })
}

/// Where the catalogue at `base` keeps the cover `reference` names; `None`
/// for another reference.
fn cover_url(base: &str, reference: &str) -> Option<String> {
    let id = reference.strip_prefix(COVER_REF).filter(|id| is_book_number(id))?;
    Some(format!("{base}/cache/epub/{id}/pg{id}.cover.medium.jpg"))
}

/// The fields a book declares. Its items have no `genre`, only the
/// catalogue's subject headings: it's declared as what books are browsed
/// by, for the copies merged with other plugins'.
fn fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::new("language", "Languages", FieldKind::Tags),
        Field::genre(),
        Field::subject(),
        Field::new("downloads", "Downloads", FieldKind::Number),
    ]
}

fn to_item(b: &GutenbergBook, base: &str) -> Item {
    let mut f = BTreeMap::new();
    if !b.authors.is_empty() {
        f.insert("author".into(), json!(b.authors));
    }
    if !b.languages.is_empty() {
        f.insert("language".into(), json!(b.languages));
    }
    if !b.subjects.is_empty() {
        f.insert("subject".into(), json!(b.subjects.iter().take(6).collect::<Vec<_>>()));
    }
    if let Some(dl) = b.downloads {
        f.insert("downloads".into(), json!(dl));
    }
    Item {
        id: b.id.clone(),
        media_type: BOOK.into(),
        title: b.title.clone(),
        subtitle: (!b.authors.is_empty()).then(|| b.authors.join(", ")),
        overview: None,
        // Streamed through `/v1/images`, never linked: the catalogue's own.
        image: b.image.as_ref().map(|_| image_ref(format!("{COVER_REF}{}", b.id))),
        link: Some(format!("{base}/ebooks/{}", b.id)),
        available: true,
        asset_types: vec!["application/epub+zip".into()],
        content_rating: None,
        fields: f,
        ..Default::default()
    }
}

impl Gutenberg {
    /// The entries of one of the catalogue's feeds; `None` if it has no such feed.
    async fn feed(&self, c: &Config, path: &str, query: &[(&str, String)]) -> Result<Option<Vec<Entry>>, PluginError> {
        let resp = self
            .http
            .get(format!("{}{path}", c.api_url))
            .query_pairs(query)
            .send()
            .await
            .map_err(PluginError::upstream)?;
        if resp.status() == 404 {
            return Ok(None);
        }
        let text = resp.error_for_status().map_err(PluginError::upstream)?.text();
        parse_feed(&text)
            .map(Some)
            .map_err(|e| PluginError::Upstream(format!("unexpected Project Gutenberg feed: {e}")))
    }

    async fn fetch_by_id(&self, c: &Config, id: &str) -> Result<Option<GutenbergBook>, PluginError> {
        if !is_book_number(id) {
            return Ok(None);
        }
        Ok(self.feed(c, &format!("/ebooks/{id}.opds"), &[]).await?.and_then(|entries| described_book(id, &entries)))
    }
}

#[async_trait]
impl Datasets for Gutenberg {
    async fn dataset(&self, _c: &Config, id: &str) -> Result<DatasetRows, PluginError> {
        if id != "books" {
            return Err(PluginError::Unsupported);
        }
        let saved = SAVED.all().await?;
        let rows = saved
            .iter()
            .map(|b| {
                let lang = b.languages.first().cloned().unwrap_or_else(|| "unknown".into());
                BTreeMap::from([
                    ("title".into(), json!(b.title)),
                    ("language".into(), json!(lang)),
                    ("downloads".into(), json!(b.downloads.unwrap_or(0))),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for Gutenberg {
    async fn request(&self, c: &Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        let found = async { Ok(self.fetch_by_id(c, &item.item_id).await?.map(|b| (b.id.clone(), b))) };
        if let Err(declined) = SAVED.request(&self.manifest(), &item, found).await? {
            return Ok(declined);
        }
        Ok(RequestOutcome {
            status: RequestStatus::Available,
            message: Some("Saved to Project Gutenberg library".into()),
        })
    }

    async fn request_status(&self, _c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        SAVED.available(items.into_iter().filter(|i| i.media_type == BOOK).collect()).await
    }
}

#[async_trait]
impl Views for Gutenberg {
    async fn item(&self, c: &Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if media_type != BOOK {
            return Ok(None);
        }
        Ok(self.fetch_by_id(c, id).await?.as_ref().map(|b| to_item(b, &c.api_url)))
    }

    async fn library(&self, c: &Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        if !q.wants_media(BOOK) {
            return Ok(vec![]);
        }
        let saved = SAVED.all().await?;
        Ok(saved.iter().map(|b| to_item(b, &c.api_url)).collect())
    }

    async fn search(&self, c: &Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        if !q.wants_media(BOOK) {
            return Ok(vec![]);
        }
        // Gutenberg's own search words: `l.<code>` keeps a language's books.
        let mut query = q.q.trim().to_owned();
        if let Some(lang) = c.language.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            query.push_str(&format!(" l.{lang}"));
        }
        let entries = self.feed(c, "/ebooks/search.opds/", &[("query", query)]).await?.unwrap_or_default();
        let marked = SAVED.marked(entries.iter().filter_map(searched_book), |b| b.id.as_str()).await?;
        Ok(marked
            .into_iter()
            .map(|(b, in_library)| SearchResult { in_library, item: to_item(&b, &c.api_url) })
            .collect())
    }

    /// A book's cover, for `book/<number>`, as the catalogue serves it;
    /// `None` for another reference.
    async fn image(&self, c: &Config, reference: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        let Some(url) = cover_url(&c.api_url, reference) else {
            return Ok(None);
        };
        let resp = self.http.get(url).send().await.map_err(PluginError::upstream)?;
        ImageResponse::passed_on(resp, "image/jpeg")
    }
}

impl Configured for Gutenberg {
    type Config = Config;

    fn config() -> Result<Config, PluginError> {
        Ok(Config::now())
    }
}

#[async_trait]
impl Integration for Gutenberg {
    fn manifest(&self) -> Manifest {
        let mut book = MediaType::new(BOOK, "Books").icon(palantarr_sdk::icon::BOOK).browsed_by(Field::genre().id);
        book.fields = fields();
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Source],
            id: "gutenberg-integration".into(),
            name: "Project Gutenberg".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![palantarr_titles::table::logged(book)],
            offers: OfferedCapability::everyones_library(OfferedCapability::each(&[
                service::LIBRARY,
                service::SEARCH,
                service::LOOKUP,
                service::REQUEST,
                service::ASSETS,
            ])),
            allowed_hosts: vec!["www.gutenberg.org".into()],
            settings: settings(),
            checks: vec![PluginCheck { id: "upstream".into(), label: "Project Gutenberg reachable".into() }],
            datasets: vec![Dataset {
                id: "books".into(),
                label: "Project Gutenberg saved books".into(),
                description: Some("Saved Project Gutenberg books with language and download popularity.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("language", "Language", FieldKind::Enum),
                    Field::new("downloads", "Downloads", FieldKind::Number),
                ],
                ..Default::default()
            }],
            reports: vec![PluginReport {
                id: "gutenberg-by-language".into(),
                name: "Project Gutenberg books by language".into(),
                description: Some("Saved Project Gutenberg books grouped by language.".into()),
                spec: json!({
                    "render": "pie",
                    "series": [{
                        "label": "Books",
                        "source": "dataset:gutenberg-integration:books",
                        "metric": { "kind": "count" },
                        "group_by": "language",
                        "filters": []
                    }]
                }),
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(
                    "Project Gutenberg",
                    "Project Gutenberg adds public-domain books you can find, save and read.",
                ),
                Doc::administering("Project Gutenberg", "Public-domain books from Project Gutenberg."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    /// The catalogue's start feed answers.
    async fn check_upstream(&self, c: &Config) -> CheckOutcome {
        let start = self
            .feed(c, "/ebooks.opds/", &[])
            .await
            .and_then(|f| f.ok_or_else(|| PluginError::Upstream("no Project Gutenberg catalogue at this URL".into())));
        CheckOutcome::of(start, |_| "Project Gutenberg catalog reachable".to_owned())
    }
}

#[async_trait]
impl Assets for Gutenberg {
    async fn assets(&self, c: &Config, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        if media_type != BOOK || !is_book_number(item_id) {
            return Ok(AssetsResponse::default());
        }
        let title = match SAVED.all().await?.into_iter().find(|b| b.id == item_id) {
            Some(b) => b.title,
            None => self.fetch_by_id(c, item_id).await?.map_or_else(|| format!("gutenberg-{item_id}"), |b| b.title),
        };
        Ok(AssetsResponse {
            assets: vec![MediaAsset::new(
                format!("epub:{item_id}"),
                AssetRole::Primary,
                format!("{title}.epub"),
                "application/epub+zip",
            )],
        })
    }

    async fn asset(&self, c: &Config, asset_id: &str, range: Option<&str>) -> Result<AssetSource, PluginError> {
        let parts = asset_parts(asset_id)?;
        let ["epub", id] = parts.as_slice() else {
            return Err(PluginError::BadRequest(format!("unknown asset id {asset_id:?}")));
        };
        if !is_book_number(id) {
            return Err(PluginError::BadRequest(format!("invalid book id {id:?}")));
        }
        let url = format!("{}/ebooks/{id}.epub.noimages", c.api_url.trim_end_matches('/'));
        Ok(AssetSource::fetch(self.http.get(url), range, "application/epub+zip"))
    }
}

palantarr_sdk::lacks!(Gutenberg: Artwork, Watching, Arrivals, Jobs, Brokered);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(
    palantarr_sdk::integration::Integrated<Gutenberg>,
    palantarr_sdk::integration::Integrated::default()
);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::testing::{FakeServer, everyones_library};

    use super::*;

    #[test]
    fn manifest_and_docs_are_valid() {
        let p = Gutenberg::default();
        assert!(p.manifest().problems().is_empty());
        assert_eq!(p.manifest().media_types[0].browse_by.as_deref(), Some("genre"));
        assert!(p.doc_file("README.md").is_some());
    }

    #[tokio::test]
    async fn what_it_saved_is_the_same_for_every_user() {
        let p = Gutenberg::default();
        let c = Config { api_url: DEFAULT_URL.into(), language: None };
        FakeServer::serving(async {
            SAVED
                .keep("7", &GutenbergBook { id: "7".into(), title: "Middlemarch".into(), ..Default::default() })
                .await
                .unwrap();
            let held = everyones_library(&p.manifest(), || p.library(&c, LibraryQuery::default())).await;
            assert_eq!(held[0].title, "Middlemarch");
        })
        .await;
    }

    #[test]
    fn a_paragraph_holding_a_link_reads_whole_and_entities_resolve() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:dcterms="http://purl.org/dc/terms/">
            <entry><id>urn:gutenberg:7:2</id><title>Tom &amp; Jerry&#33;</title>
            <content type="xhtml"><div><p>Note: see <a href="/x">eBook #8</a>.</p><p>Downloads: 12</p></div></content>
            <author><name>Doe, Jane</name></author><dcterms:language>en</dcterms:language>
            <category scheme="http://purl.org/dc/terms/LCSH" term="Cats -- Fiction"/>
            <category scheme="http://purl.org/dc/terms/LCC" term="PZ"/>
            <link rel="http://opds-spec.org/image" href="https://example.org/7.jpg"/></entry></feed>"#;
        let book = described_book("7", &parse_feed(xml).unwrap()).unwrap();
        assert_eq!(book.title, "Tom & Jerry!");
        assert_eq!(book.authors, ["Doe, Jane"]);
        assert_eq!(book.languages, ["en"]);
        assert_eq!(book.subjects, ["Cats -- Fiction"]);
        let of = to_item(&book, "https://example.org").fields;
        assert_eq!((&of["subject"], of.get("genre")), (&json!(["Cats -- Fiction"]), None), "a heading is no genre");
        assert_eq!(book.downloads, Some(12));
        assert_eq!(book.image.as_deref(), Some("https://example.org/7.jpg"));
    }

    #[test]
    fn a_books_cover_is_its_own_image_reference_streamed_from_the_catalogue() {
        let with_cover =
            GutenbergBook { id: "7".into(), image: Some("https://example.org/7.jpg".into()), ..Default::default() };
        assert_eq!(to_item(&with_cover, "https://example.org").image.as_deref(), Some("plugin-image:book/7"));
        let without = GutenbergBook { id: "8".into(), ..Default::default() };
        assert_eq!(to_item(&without, "https://example.org").image, None);
        assert_eq!(
            cover_url("https://example.org", "book/7").as_deref(),
            Some("https://example.org/cache/epub/7/pg7.cover.medium.jpg")
        );
        assert_eq!(cover_url("https://example.org", "book/../7"), None);
        assert_eq!(cover_url("https://example.org", "other/7"), None);
    }

    #[test]
    fn a_malformed_feed_is_an_error() {
        assert!(parse_feed("<feed><entry><id>urn:gutenberg:7:2</id><title>Cut off").is_err());
    }

    #[tokio::test]
    async fn a_books_epub_streams_from_the_catalogue_with_the_range_asked() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let up = Upstream::start(|asked| Answer::text("application/epub+zip", asked.path.clone())).await;
        let c = Config { api_url: format!("{}/", up.url()), language: None };
        let got = Gutenberg::default().asset(&c, "epub:1342", Some("bytes=0-99")).await.unwrap().bytes().await.unwrap();
        assert_eq!(String::from_utf8(got.bytes).unwrap(), "/ebooks/1342.epub.noimages");
        assert_eq!(up.asked()[0].header("range"), Some("bytes=0-99"));
    }

    #[tokio::test]
    async fn an_asset_id_is_a_books_epub_by_number() {
        let c = Config { api_url: "http://catalogue.invalid".into(), language: None };
        for bad in ["epub:pride", "epub:1342:1", "epub", "ch:1342:0", "cover:1342", "epub:../1342"] {
            let err = Gutenberg::default().asset(&c, bad, None).await.err();
            assert!(matches!(err, Some(PluginError::BadRequest(_))), "{bad}: {err:?}");
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upstream_corpus {
    use palantarr_corpus::{self as corpus, Case, Upstream, outcome};
    use palantarr_sdk::integration::{Integration, Views};
    use serde_json::Value;

    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

    async fn call(g: &Gutenberg, url: &str, case: &Case) -> Value {
        let c = Config { api_url: url.into(), language: case.input["language"].as_str().map(str::to_owned) };
        match case.call.as_str() {
            "check.upstream" => json!(g.check_upstream(&c).await),
            "search" => {
                let q = SearchQuery { q: case.input["q"].as_str().unwrap_or_default().into(), media_type: None };
                outcome(g.search(&c, q).await)
            }
            "item" => outcome(g.item(&c, BOOK, case.input["id"].as_str().unwrap_or_default()).await),
            "assets" => {
                let media_type = case.input["media_type"].as_str().unwrap_or(BOOK);
                outcome(g.assets(&c, media_type, case.input["id"].as_str().unwrap_or_default()).await)
            }
            other => panic!("{}: no call {other}", case.case),
        }
    }

    #[tokio::test]
    async fn held_to_what_gutenberg_answers() {
        let up = Upstream::start(DIR).await;
        let g = Gutenberg::default();
        let mut results = vec![];
        for case in corpus::cases(DIR) {
            let got = call(&g, up.url(), &case).await;
            results.push((case, got));
        }
        up.finish();
        corpus::check(&results);
    }
}
