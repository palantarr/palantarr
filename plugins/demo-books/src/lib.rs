//! palantarr-plugin-demo-books: public-domain books from Project Gutenberg,
//! and LibriVox's public-domain readings of some of them.
//!
//! One of the demo plugins (with `demo-manga-comics`, `demo-games` and
//! `demo-films-music`): together they give a local stack something to show
//! without a real app behind it, as separate providers, the way real plugins
//! arrive. This one offers books and audiobooks; a book and its reading share
//! their `author`, `genre` and `collection`, as a film or comic of the same
//! work does in the other demos.
//!
//! Catalogue metadata and demo calendar events live in `data/catalogue.json`
//! (the static demo's fixtures are what it answers over them). Calendar dates
//! are shifted relative to today and labelled as demo editions rather than
//! real release dates.
//!
//! It gives `palantarr.sh verify` fixed numbers to assert: in the server's
//! default calendar window (a week back, four weeks on) it always returns
//! [`IN_DEFAULT_WINDOW`] entries, its library holds [`OWNED`] books, and
//! searching for `austen` finds [`AUSTEN`].
//!
//! Requests are kept in memory: a restart forgets them (and the server then
//! shows them as just requested).
//!
//! Environment: only the SDK's (`PORT`, `PALANTARR_SERVER_URL`,
//! `PALANTARR_PLUGIN_URL`, `PALANTARR_PLUGIN_TOKEN`).

use std::{collections::BTreeMap, sync::LazyLock};

use async_trait::async_trait;
use palantarr_demo_catalogue::{Arrival, Cover, Demo, Event, Showcase, Shown, Title};
use palantarr_sdk::integration::{Configured, Datasets, Integrated, Integration, Requests, Views};
use palantarr_sdk::{
    AppRequest, CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, Fill, FillContent, FillContext, FillData,
    FrontendViewRef, Item, ItemRef, KeepRules, ListItem, Manifest, MediaType, PluginReport, PremadeFrontend,
    RequestOutcome, Section, Setting, SettingKind, Ui, View,
    runtime::{self, Expect, PluginError, UiFile},
    service,
};
use palantarr_titles::media_type::{AUDIOBOOK, BOOK};
use serde::Deserialize;
use serde_json::{Value, json};

/// The `external_ids` scheme of its books' source's ids: only this plugin
/// names it.
const GUTENBERG: &str = "gutenberg";
/// The `external_ids` scheme of its readings' source's ids, as LibriVox's
/// integration names them.
const LIBRIVOX: &str = "librivox";

#[derive(Deserialize)]
struct Catalogue {
    books: Vec<Book>,
    events: Vec<Event>,
}

/// A book, or (`media_type` `audiobook`) a reading of one.
#[derive(Deserialize)]
pub struct Book {
    id: String,
    #[serde(default = "book")]
    media_type: String,
    title: String,
    author: String,
    year: i64,
    genres: Vec<String>,
    /// The series or work it belongs to, shared with its other forms.
    #[serde(default)]
    collection: Vec<String>,
    /// A reading's readers.
    #[serde(default)]
    narrators: Vec<String>,
    rating: f64,
    format: String,
    owned: bool,
    /// When it came into the library.
    #[serde(default)]
    added: Option<Arrival>,
    #[serde(default)]
    gutenberg_id: Option<String>,
    #[serde(default)]
    librivox_id: Option<String>,
    license: String,
    link: String,
    overview: String,
    #[serde(default)]
    cover: Option<Cover>,
}

fn book() -> String {
    BOOK.into()
}

static DATA: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/catalogue.json")).expect("valid demo-books catalogue.json")
});

/// How many events fall in the server's default calendar window.
pub const IN_DEFAULT_WINDOW: usize = 3;
/// How many books the catalogue has in the library.
pub const OWNED: usize = 6;
/// How many books searching for `austen` finds.
pub const AUSTEN: usize = 3;

/// An open book, as a `data:` URL, in a grey that reads on light and dark.
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M4 19.5A2.5 2.5 0 0 1 6.5 17H20V3H6.5A2.5 2.5 0 0 0 4 5.5z'/%3E%3Cpath d='M4 19.5A2.5 2.5 0 0 0 6.5 22H20v-5'/%3E%3C/svg%3E";
/// Headphones, likewise.
const AUDIOBOOK_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M3 18v-6a9 9 0 0 1 18 0v6'/%3E%3Cpath d='M21 19a2 2 0 0 1-2 2h-1v-6h3zM3 19a2 2 0 0 0 2 2h1v-6H3z'/%3E%3C/svg%3E";

/// A type's fields: a written work's, and a reading's readers.
fn fields(media_type: &str) -> Vec<Field> {
    let mut f = palantarr_demo_catalogue::written_fields();
    if media_type == AUDIOBOOK {
        f.insert(1, Field::narrator());
    }
    f
}

impl Title for Book {
    palantarr_demo_catalogue::entry!();

    fn searched_by(&self) -> Vec<&str> {
        vec![&self.title, &self.author]
    }
    fn item(&self) -> Item {
        item(self)
    }
}

fn item(b: &Book) -> Item {
    let mut fields: std::collections::BTreeMap<String, serde_json::Value> = [
        ("author".to_owned(), json!([b.author])),
        ("year".to_owned(), json!(b.year)),
        ("genre".to_owned(), json!(b.genres)),
        ("format".to_owned(), json!(b.format)),
        ("licence".to_owned(), json!(b.license)),
    ]
    .into_iter()
    .collect();
    if b.rating > 0.0 {
        fields.insert("rating".into(), json!(b.rating));
    }
    for (prefix, values) in [("collection", &b.collection), ("narrator", &b.narrators)] {
        if !values.is_empty() {
            fields.insert(prefix.into(), json!(values));
        }
    }
    let external_ids = [(GUTENBERG, &b.gutenberg_id), (LIBRIVOX, &b.librivox_id)]
        .into_iter()
        .filter_map(|(scheme, id)| Some((scheme.to_owned(), id.clone()?)))
        .collect();
    // A book comes as an ebook or a reading; a reading is one.
    let variants = if b.media_type == BOOK { vec!["ebook".into(), "audiobook".into()] } else { vec![] };
    Item {
        content_rating: None,
        id: b.id.clone(),
        media_type: b.media_type.clone(),
        title: b.title.clone(),
        subtitle: Some(format!("{} · {}", b.author, b.year)),
        overview: Some(b.overview.clone()),
        image: palantarr_demo_catalogue::cover_image(b),
        link: Some(b.link.clone()),
        available: b.owned,
        fields,
        external_ids,
        variants,
        ..Default::default()
    }
}

/// Of `books`, those the user this call is for may see
/// ([`runtime::visible`]): the fills read the catalogue directly, not
/// through the merged views, so they ask.
async fn visible(books: Vec<&'static Book>) -> Vec<&'static Book> {
    runtime::visible(books, |b| {
        let i = item(b);
        palantarr_sdk::PolicyItem {
            plugin: "demo-books".into(),
            media_type: i.media_type,
            item_id: i.id,
            content_rating: i.content_rating,
            fields: i.fields,
        }
    })
    .await
}

fn wanted_caption() -> Option<String> {
    let s = runtime::settings();
    let parts: Vec<&str> =
        [s.str("wantedCaption"), s.str("catalogueKey").map(|_| "key set")].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

async fn same_author(context: &FillContext) -> Vec<ListItem> {
    let ours = context.plugin.as_deref() == Some("demo-books") && context.media_type.as_deref() == Some(BOOK);
    let Some(book) =
        ours.then(|| DATA.books.iter().find(|b| Some(b.id.as_str()) == context.item_id.as_deref())).flatten()
    else {
        return vec![];
    };
    let same =
        DATA.books.iter().filter(|b| b.media_type == BOOK && b.author == book.author && b.id != book.id).collect();
    visible(same)
        .await
        .into_iter()
        .map(|b| ListItem {
            title: b.title.clone(),
            subtitle: Some(format!("{} · {}", b.year, if b.owned { "in the library" } else { "wanted" })),
            image: None,
            link: Some(b.link.clone()),
            at: None,
            item: None,
        })
        .collect()
}

/// The plugin: [`Books`] shown.
pub type DemoBooks = Integrated<Shown<Books>>;

/// The demo's catalogue, fills and app.
pub struct Books {
    demo: Demo<Book>,
}

impl Default for Books {
    fn default() -> Self {
        let covers = palantarr_demo_catalogue::covers![
            "book/b1",
            "book/b2",
            "book/b3",
            "book/b4",
            "book/b8",
            "book/b9",
            "audiobook/a1",
            "audiobook/a2",
            "audiobook/a3",
        ];
        Books { demo: Demo::new(&DATA.books, &DATA.events).with_covers(covers) }
    }
}

/// The home widget and the item panel.
fn fills() -> Vec<Fill> {
    vec![
        Fill { needs: None, ..Fill::stat("wanted", "Books wanted (demo)", 50) },
        Fill {
            id: "same-author".into(),
            slot: "item.panel".into(),
            label: "By the same author (demo)".into(),
            order: 50,
            content: FillContent::List,
            needs: None,
            ..Default::default()
        },
    ]
}

/// Reports over the catalogue dataset.
fn reports() -> Vec<PluginReport> {
    vec![
        PluginReport {
            id: "demo-books-by-format".into(),
            name: "Books by format".into(),
            description: Some("Breakdown of sample books by edition format.".into()),
            spec: json!({
                "render": "donut",
                "series": [{
                    "label": "Books",
                    "source": "dataset:demo-books:books",
                    "metric": { "kind": "count" },
                    "group_by": "format",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "demo-books-top-rated".into(),
            name: "Top-rated books".into(),
            description: Some("Sample books ordered from highest to lowest rating.".into()),
            spec: json!({
                "render": "list",
                "series": [{
                    "label": "Top rated",
                    "source": "dataset:demo-books:books",
                    "metric": { "kind": "rows" },
                    "filters": [{ "field": "rating", "op": "gt", "value": "0" }],
                    "sort_by": "rating",
                    "sort": "desc",
                    "columns": ["title", "author", "format", "rating"]
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "demo-books-wanted".into(),
            name: "Wanted books".into(),
            description: Some("Books in the sample catalogue that are not yet in the library.".into()),
            spec: json!({
                "render": "table",
                "series": [{
                    "label": "Wanted",
                    "source": "dataset:demo-books:books",
                    "metric": { "kind": "rows" },
                    "filters": [{ "field": "owned", "op": "eq", "value": "false" }],
                    "sort_by": "year",
                    "sort": "asc",
                    "columns": ["title", "author", "year", "format"]
                }]
            }),
            ..Default::default()
        },
        PluginReport {
            id: "demo-books-by-genre".into(),
            name: "Books by genre".into(),
            description: Some("Count of sample books per genre.".into()),
            spec: json!({
                "render": "bar",
                "series": [{
                    "label": "Books",
                    "source": "dataset:demo-books:books",
                    "metric": { "kind": "count" },
                    "group_by": "genre",
                    "filters": []
                }]
            }),
            ..Default::default()
        },
    ]
}

/// The ready-made frontend of its books and audiobooks alone.
fn reading() -> PremadeFrontend {
    PremadeFrontend {
        id: "reading-demo".into(),
        name: "Reading (demo)".into(),
        description: Some(
            "Books and audiobooks and nothing else. A device that keeps a copy starts by keeping what its user asked \
             for."
                .into(),
        ),
        default_slug: "reading-demo".into(),
        views: vec![FrontendViewRef { plugin: "library".into(), view: "library".into() }],
        allow_search: true,
        hide_sidebar: true,
        media_types: vec![BOOK.into(), AUDIOBOOK.into()],
        keep: Some(KeepRules { requested: true, unmetered_only: true, ..Default::default() }),
        ..Default::default()
    }
}

impl Configured for Books {
    type Config = ();

    fn config() -> Result<(), PluginError> {
        Ok(())
    }
}

#[async_trait]
impl Integration for Books {
    fn manifest(&self) -> Manifest {
        let mut books = MediaType::new(BOOK, "Books")
            .icon(ICON)
            .variant(palantarr_sdk::Variant::new("ebook", "Ebook"))
            .variant(palantarr_sdk::Variant::new("audiobook", "Audiobook"))
            .browsed_by(Field::genre().id);
        books.fields = fields(BOOK);
        let mut readings = MediaType::new(AUDIOBOOK, "Audiobooks").icon(AUDIOBOOK_ICON).browsed_by(Field::genre().id);
        readings.fields = fields(AUDIOBOOK);
        Manifest {
            views: vec![View {
                id: "shelf".into(),
                label: "Book notes (demo)".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: 50,
                ui: Ui { module: "shelf.js".into(), element: "palantarr-demo-shelf".into() },
                needs: None,
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec![],
            }],
            checks: vec![palantarr_demo_catalogue::catalogue_check()],
            settings: vec![
                Setting::new("wantedCaption", "Wanted caption", SettingKind::Text)
                    .describe("Shown under the Books wanted count"),
                Setting::new("catalogueKey", "Catalogue key", SettingKind::Secret)
                    .describe("A made-up key: the Books wanted count says when one is set"),
            ],
            fills: fills(),
            datasets: vec![Dataset {
                id: "books".into(),
                label: "Demo books catalogue".into(),
                description: Some("All sample books (owned and wanted) with author, format, rating and genres.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::author(),
                    Field::year(),
                    Field::new("format", "Format", FieldKind::Enum),
                    Field::rating(),
                    Field::new("owned", "Owned", FieldKind::Enum),
                    Field::genre(),
                ],
                ..Default::default()
            }],
            reports: reports(),
            docs: vec![
                Doc::operating("Demo books", "Explore sample books and the Book notes (demo) screen."),
                Doc::administering("Demo books", "Sample books with calendar, library, search, requests and notes."),
            ],
            // For an assistant, if one is installed.
            prompts: vec![palantarr_sdk::SuggestedPrompt {
                id: "novel-like".into(),
                label: "A novel like … (demo)".into(),
                prompt: "A novel like ".into(),
                media_type: Some(BOOK.into()),
                needs: None,
            }],
            media_types: [books, readings].map(palantarr_titles::table::logged).to_vec(),
            frontends: vec![reading()],
            offers: palantarr_sdk::OfferedCapability::each(&palantarr_sdk::service::TITLES),
            uses: vec![palantarr_sdk::uses::Use::Manager],
            ..Manifest::new("demo-books", "Demo books", env!("CARGO_PKG_VERSION"))
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "shelf.js").then(|| UiFile::module(include_str!("../ui/shelf.js")))
    }

    palantarr_sdk::guides!();

    /// Its catalogue, read.
    async fn check_upstream(&self, _c: &()) -> CheckOutcome {
        self.demo.counted(Self::TITLES)
    }
}

impl Showcase for Books {
    type Title = Book;

    const TITLES: &'static str = "titles";

    fn demo(&self) -> &Demo<Book> {
        &self.demo
    }
}

#[async_trait]
impl Datasets for Books {
    async fn dataset(&self, _c: &(), id: &str) -> Result<DatasetRows, PluginError> {
        if id != "books" {
            return Err(PluginError::Unsupported);
        }
        let rows = visible(DATA.books.iter().collect())
            .await
            .into_iter()
            .map(|b| {
                BTreeMap::from([
                    ("title".into(), json!(b.title)),
                    ("author".into(), json!([b.author])),
                    ("year".into(), json!(b.year)),
                    ("format".into(), json!(b.format)),
                    ("rating".into(), json!(b.rating)),
                    ("owned".into(), json!(b.owned)),
                    ("genre".into(), json!(b.genres)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Views for Books {
    async fn fill(&self, _c: &(), id: &str, context: FillContext) -> Result<FillData, PluginError> {
        match id {
            "wanted" => Ok(FillData::Stat {
                value: visible(DATA.books.iter().filter(|b| !b.owned).collect()).await.len().to_string(),
                caption: wanted_caption(),
                tone: None,
                link: Some(View::link_reading(service::LIBRARY, BOOK)),
            }),
            "same-author" => Ok(FillData::List { items: same_author(&context).await }),
            _ => Err(PluginError::BadRequest(format!("no fill {id}"))),
        }
    }

    /// The Shelf's notes: one per book, kept for the user.
    async fn app(&self, _c: &(), r: AppRequest) -> Result<Value, PluginError> {
        let host = runtime::host().ok_or_else(|| PluginError::Upstream("not registered".into()))?;
        let notes = host.user_store();
        match (r.method.as_str(), r.path.split_once('/')) {
            ("GET", None) if r.path == "notes" => {
                let all: serde_json::Map<String, Value> = notes
                    .list_all::<String>("notes", "", None)
                    .await?
                    .into_iter()
                    .map(|d| (d.key, Value::String(d.value)))
                    .collect();
                Ok(json!({ "notes": all }))
            }
            ("POST", Some(("notes", book))) => {
                let text = r.body.as_ref().and_then(|b| b["text"].as_str()).unwrap_or_default().trim().to_owned();
                if text.is_empty() {
                    notes.delete("notes", book, Expect::Any).await?.map_err(|c| PluginError::Upstream(c.error))?;
                } else {
                    notes.put("notes", book, &text, Expect::Any).await?.map_err(|c| PluginError::Upstream(c.error))?;
                }
                Ok(json!({ "saved": book }))
            }
            _ => Err(PluginError::BadRequest(format!("no {} {}", r.method, r.path))),
        }
    }
}

#[async_trait]
impl Requests for Books {
    async fn request(&self, _c: &(), r: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.demo.request(&r)
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(DemoBooks, DemoBooks::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_demo_catalogue::day;
    use palantarr_sdk::{CalendarQuery, LibraryQuery, RequestStatus, SearchQuery, plugin::Plugin};
    use std::collections::HashSet;

    use super::*;

    #[tokio::test]
    async fn default_window_count() {
        // The server's default: a week back, four weeks on.
        let q = CalendarQuery { start: day(-7), end: day(28) };
        let entries = DemoBooks::default().calendar(q).await.unwrap();
        assert_eq!(entries.len(), IN_DEFAULT_WINDOW);
        assert!(entries.iter().all(|e| e.label.contains("(demo)")));
    }

    #[tokio::test]
    async fn library_holds_what_is_owned() {
        let d = DemoBooks::default();
        let books = d.library(LibraryQuery::of(BOOK)).await.unwrap();
        assert_eq!(books.len(), OWNED);
        assert!(books.iter().all(|b| b.available && b.fields.contains_key("genre")));
        assert!(d.library(LibraryQuery::of("comic")).await.unwrap().is_empty());
        assert_eq!(d.library(LibraryQuery::of(AUDIOBOOK)).await.unwrap().len(), 3, "the readings");
    }

    #[test]
    fn every_item_fills_only_declared_fields_and_has_source_metadata() {
        let mut ids = HashSet::new();
        let readme = include_str!("../docs/README.md");
        for b in &DATA.books {
            let declared: HashSet<_> = fields(&b.media_type).into_iter().map(|f| f.id).collect();
            assert!(ids.insert(b.id.as_str()), "duplicate book id {}", b.id);
            let built = item(b);
            assert!(built.fields.keys().all(|k| declared.contains(k)), "{}", b.id);
            let (scheme, id) =
                if b.media_type == BOOK { ("gutenberg", &b.gutenberg_id) } else { ("librivox", &b.librivox_id) };
            assert_eq!(built.external_ids.get(scheme), id.as_ref(), "{}", b.id);
            assert!(id.is_some(), "{} names its source's id", b.id);
            assert!(!b.license.is_empty(), "missing license for {}", b.id);
            assert!(!b.overview.is_empty(), "missing overview for {}", b.id);
            assert!(b.link.starts_with("https://"), "missing source link for {}", b.id);
            assert!(readme.contains(&b.title), "README.md must credit {}", b.title);
            assert!(readme.contains(&b.link), "README.md must link {}", b.link);
        }
    }

    fn tagged(media_type: &str, prefix: &str, value: &str) -> Vec<String> {
        Books::default().demo.tagged(media_type, prefix, value)
    }

    #[test]
    fn a_book_and_its_reading_share_their_author_genre_and_collection() {
        for (author, collection) in
            [("Mary Shelley", "Frankenstein"), ("Bram Stoker", "Dracula"), ("Arthur Conan Doyle", "Sherlock Holmes")]
        {
            for media_type in [BOOK, AUDIOBOOK] {
                assert_eq!(tagged(media_type, "author", author).len(), 1, "{media_type} by {author}");
                assert_eq!(tagged(media_type, "collection", collection).len(), 1, "{media_type} in {collection}");
            }
        }
        assert_eq!(tagged(BOOK, "genre", "Horror").len(), 2);
        assert_eq!(tagged(AUDIOBOOK, "genre", "Horror").len(), 2);
        let reading = DATA.books.iter().find(|b| b.id == "a1").map(item).expect("a1");
        assert_eq!((reading.media_type.as_str(), &reading.fields["narrator"]), (AUDIOBOOK, &json!(["Cori Samuel"])));
        assert_eq!(reading.external_ids.get("librivox").map(String::as_str), Some("2030"));
        assert!(reading.variants.is_empty(), "a reading is one");
    }

    #[test]
    fn a_title_with_a_cover_has_it_as_its_image_credited() {
        let readme = include_str!("../docs/README.md");
        let covered: Vec<_> = DATA.books.iter().filter(|b| b.cover.is_some()).collect();
        assert_eq!(covered.len(), 9, "every book in the library, and the readings");
        for b in covered {
            let cover = b.cover.as_ref().expect("covered");
            let media_type = b.media_type.as_str();
            assert_eq!(item(b).image, Some(format!("plugin-image:cover/{media_type}/{}.jpg", b.id)));
            assert!(readme.contains(&cover.page) && readme.contains(&cover.licence), "README.md credits {}", b.title);
        }
        let without = DATA.books.iter().find(|b| b.cover.is_none()).expect("one without");
        assert_eq!(item(without).image, None, "no cover, none");
        assert_eq!(Books::default().demo.cover_problems(), Vec::<String>::new(), "each kept in covers/");
    }

    #[test]
    fn a_books_authors_are_the_shared_field() {
        assert!(fields(BOOK).contains(&Field::author()));
        assert!(fields(AUDIOBOOK).contains(&Field::narrator()) && !fields(BOOK).contains(&Field::narrator()));
        assert_eq!(item(&DATA.books[0]).fields["author"], json!(["Jane Austen"]));
    }

    #[test]
    fn every_event_is_a_demo_book_linking_its_source() {
        assert!(
            DATA.events
                .iter()
                .all(|e| e.media_type == BOOK && e.label.contains("(demo)") && e.link.starts_with("https://"))
        );
    }

    #[tokio::test]
    async fn lookup_check_and_docs_work() {
        let d = DemoBooks::default();
        let b1 = d.item(BOOK, "b1").await.unwrap().expect("b1 exists");
        assert_eq!(b1.title, "Pride and Prejudice");
        assert!(b1.available);
        let b5 = d.item(BOOK, "b5").await.unwrap().expect("b5 exists");
        assert!(!b5.available);
        assert!(d.item("comic", "b1").await.unwrap().is_none());
        assert!(d.item(BOOK, "unknown").await.unwrap().is_none());

        let check = d.check("catalogue").await.unwrap();
        assert!(check.ok);
        assert!(check.message.contains("12 titles"));
        assert!(matches!(d.check("other").await, Err(PluginError::BadRequest(_))));

        assert!(d.doc_file("README.md").is_some());
        assert!(d.doc_file("operating.md").is_some());
        assert!(d.doc_file("missing.md").is_none());
    }

    #[tokio::test]
    async fn fills_count_the_wanted_and_find_the_same_author() {
        let d = DemoBooks::default();
        let wanted = d.fill("wanted", FillContext::default()).await.unwrap();
        assert!(matches!(wanted, FillData::Stat { ref value, .. } if value == "3"));
        let FillData::Stat { link, .. } = wanted else { panic!("a stat") };
        assert_eq!(link.as_deref(), Some("#view?reads=library&type=book"), "the books' page");
        let ctx = |plugin: &str, id: &str| FillContext {
            plugin: Some(plugin.into()),
            media_type: Some(BOOK.into()),
            item_id: Some(id.into()),
            ..Default::default()
        };
        let FillData::List { items } = d.fill("same-author", ctx("demo-books", "b1")).await.unwrap() else {
            panic!("a list")
        };
        let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Emma", "Persuasion"]);
        // Another plugin's item: nothing to say.
        let FillData::List { items } = d.fill("same-author", ctx("other", "b1")).await.unwrap() else { panic!() };
        assert!(items.is_empty());
        assert!(d.manifest().problems().is_empty());
        assert!(d.ui_file("shelf.js").is_some() && d.ui_file("other.js").is_none());
    }

    #[tokio::test]
    async fn search_then_request() {
        let d = DemoBooks::default();
        let found = d.search(SearchQuery::new("austen")).await.unwrap();
        assert_eq!(found.len(), AUSTEN);
        let wanted = found.iter().find(|r| !r.in_library).unwrap();
        let r = ItemRef::new(BOOK, wanted.item.id.clone());
        assert_eq!(d.request_status(vec![r.clone()]).await.unwrap()[0].status, RequestStatus::Requested);
        assert_eq!(d.request(r.clone()).await.unwrap().status, RequestStatus::Approved);
        assert_eq!(d.request_status(vec![r]).await.unwrap()[0].status, RequestStatus::Approved);

        let owned = ItemRef::new(BOOK, "b1");
        assert_eq!(d.request(owned).await.unwrap().status, RequestStatus::Available);
        let nothing = ItemRef::new(BOOK, "zz");
        assert!(matches!(d.request(nothing).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn dataset_exposes_catalogue_rows() {
        let d = DemoBooks::default();
        let rows = d.dataset("books").await.unwrap().rows;
        assert_eq!(rows.len(), DATA.books.len());
        assert_eq!(rows[0].get("title"), Some(&json!("Pride and Prejudice")));
        assert_eq!(rows[0].get("author"), Some(&json!(["Jane Austen"])));
        assert!(matches!(d.dataset("unknown").await, Err(PluginError::Unsupported)));
    }
}
