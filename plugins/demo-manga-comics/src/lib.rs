//! palantarr-plugin-demo-manga-comics: public-domain and CC-licensed comics and manga.
//!
//! One of two demo plugins (with `demo-books`). This one shows a single
//! plugin offering two media types, each with its own icon and fields
//! (manga has `volumes`, comics a `publisher`), and compiles to both a native HTTP
//! service and a `wasm32-wasip2` (`wasi:http`) WebAssembly component.
//!
//! Catalogue metadata and demo calendar events live in `data/catalogue.json`
//! (the static demo's fixtures are what it answers over them). Calendar dates
//! are shifted relative to today and labelled as demo editions rather than
//! real release dates.

use std::{collections::BTreeMap, sync::LazyLock};

use async_trait::async_trait;
use palantarr_demo_catalogue::{Arrival, Cover, Demo, Event, Showcase, Shown, Title};
use palantarr_sdk::integration::{Configured, Datasets, Integrated, Integration, Requests};
use palantarr_sdk::{
    CheckOutcome, Dataset, DatasetRows, Doc, Field, FieldKind, Item, ItemRef, Manifest, MediaType, OfferedCapability,
    PluginReport, RequestOutcome, plugin::PluginError, service,
};
use palantarr_titles::media_type::{COMIC, MANGA};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Catalogue {
    works: Vec<Work>,
    events: Vec<Event>,
}

#[derive(Deserialize)]
pub struct Work {
    id: String,
    media_type: String,
    title: String,
    creator: String,
    /// Who first published it: a comic's.
    #[serde(default)]
    publisher: Option<String>,
    year: i64,
    genres: Vec<String>,
    rating: f64,
    format: String,
    volumes: i64,
    owned: bool,
    /// When it came into the library.
    #[serde(default)]
    added: Option<Arrival>,
    license: String,
    link: String,
    overview: String,
    /// Who wrote the work it adapts: its `author` too, as a catalogue
    /// credits a film's source novel.
    #[serde(default)]
    based_on: Vec<String>,
    /// The series or work it belongs to, shared with its other forms.
    #[serde(default)]
    collection: Vec<String>,
    #[serde(default)]
    cover: Option<Cover>,
}

static DATA: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/catalogue.json")).expect("valid demo-manga-comics catalogue.json")
});

/// How many events fall in the server's default calendar window.
pub const IN_DEFAULT_WINDOW: usize = 5;
/// How many manga the catalogue has in the library.
pub const MANGA_OWNED: usize = 2;

/// Icons as `data:` URLs: small SVGs in a grey that reads on light and dark.
const COMIC_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M21 11.5a8.4 8.4 0 0 1-9 8.4 8.6 8.6 0 0 1-3.9-.9L3 21l1.9-5.1A8.4 8.4 0 1 1 21 11.5z'/%3E%3C/svg%3E";
const MANGA_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M2 4h7a3 3 0 0 1 3 3v13a2 2 0 0 0-2-2H2z'/%3E%3Cpath d='M22 4h-7a3 3 0 0 0-3 3v13a2 2 0 0 1 2-2h8z'/%3E%3C/svg%3E";

fn fields(media_type: &str) -> Vec<Field> {
    let mut f = palantarr_demo_catalogue::written_fields();
    f.insert(1, Field::artist());
    if media_type == MANGA {
        f.push(Field::new("volumes", "Volumes", FieldKind::Number));
    } else {
        f.insert(2, Field::publisher());
    }
    f
}

impl Title for Work {
    palantarr_demo_catalogue::entry!();

    fn searched_by(&self) -> Vec<&str> {
        vec![&self.title, &self.creator]
    }
    fn item(&self) -> Item {
        item(self)
    }
}

fn item(w: &Work) -> Item {
    let authors: Vec<&str> = std::iter::once(w.creator.as_str()).chain(w.based_on.iter().map(String::as_str)).collect();
    let mut fields: std::collections::BTreeMap<String, serde_json::Value> = [
        // A work's one creator wrote and drew it.
        ("author".to_owned(), json!(authors)),
        ("artist".to_owned(), json!([w.creator])),
        ("year".to_owned(), json!(w.year)),
        ("genre".to_owned(), json!(w.genres)),
        ("format".to_owned(), json!(w.format)),
        ("licence".to_owned(), json!(w.license)),
    ]
    .into_iter()
    .collect();
    if let Some(publisher) = &w.publisher {
        fields.insert("publisher".into(), json!([publisher]));
    }
    if w.rating > 0.0 {
        fields.insert("rating".into(), json!(w.rating));
    }
    if w.volumes > 0 {
        fields.insert("volumes".into(), json!(w.volumes));
    }
    if !w.collection.is_empty() {
        fields.insert("collection".into(), json!(w.collection));
    }
    let parts: Vec<palantarr_sdk::ItemPart> = (1..=w.volumes)
        .map(|v| palantarr_sdk::ItemPart {
            id: format!("vol-{v}"),
            label: format!("Volume {v}"),
            kind: Some("volume".into()),
            number: Some(v as u32),
            available: w.owned,
            released: None,
            parts: vec![],
            ..Default::default()
        })
        .collect();
    Item {
        content_rating: None,
        id: w.id.clone(),
        media_type: w.media_type.clone(),
        title: w.title.clone(),
        subtitle: Some(format!("{} · {}", w.creator, w.year)),
        overview: Some(w.overview.clone()),
        image: palantarr_demo_catalogue::cover_image(w),
        link: Some(w.link.clone()),
        available: w.owned,
        fields,
        parts,
        ..Default::default()
    }
}

/// The plugin: [`MangaComics`] shown.
pub type DemoMangaComics = Integrated<Shown<MangaComics>>;

/// The demo's catalogue, fills and app.
pub struct MangaComics {
    demo: Demo<Work>,
}

impl Default for MangaComics {
    fn default() -> Self {
        let covers = palantarr_demo_catalogue::covers!["comic/c1", "comic/c2", "comic/c5", "manga/m1"];
        MangaComics { demo: Demo::new(&DATA.works, &DATA.events).with_covers(covers) }
    }
}

impl Configured for MangaComics {
    type Config = ();

    fn config() -> Result<(), PluginError> {
        Ok(())
    }
}

#[async_trait]
impl Integration for MangaComics {
    fn manifest(&self) -> Manifest {
        let mut comics = MediaType::new(COMIC, "Comics").icon(COMIC_ICON).browsed_by(Field::publisher().id);
        comics.fields = fields(COMIC);
        let mut manga = MediaType::new(MANGA, "Manga").icon(MANGA_ICON).browsed_by(Field::genre().id);
        manga.fields = fields(MANGA);
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Manager],
            id: "demo-manga-comics".into(),
            name: "Demo manga & comics".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            media_types: vec![comics, manga],
            offers: OfferedCapability::each(&service::TITLES),
            checks: vec![palantarr_demo_catalogue::catalogue_check()],
            datasets: vec![Dataset {
                id: "works".into(),
                label: "Demo comics & manga catalogue".into(),
                description: Some("Sample comics and manga with authors, volumes, rating and ownership.".into()),
                fields: vec![
                    Field::new("title", "Title", FieldKind::Text),
                    Field::new("media_type", "Media type", FieldKind::Enum),
                    Field::author(),
                    Field::year(),
                    Field::new("format", "Format", FieldKind::Enum),
                    Field::new("volumes", "Volumes", FieldKind::Number),
                    Field::rating(),
                    Field::new("owned", "Owned", FieldKind::Enum),
                    Field::genre(),
                ],
                ..Default::default()
            }],
            reports: vec![
                PluginReport {
                    id: "demo-mc-catalogue".into(),
                    name: "Comics & manga catalogue".into(),
                    description: Some("All sample comics and manga sorted by rating.".into()),
                    spec: json!({
                        "render": "table",
                        "series": [{
                            "label": "Works",
                            "source": "dataset:demo-manga-comics:works",
                            "metric": { "kind": "rows" },
                            "filters": [],
                            "sort_by": "rating",
                            "sort": "desc",
                            "columns": ["title", "media_type", "author", "volumes", "rating"]
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "demo-mc-manga-volumes".into(),
                    name: "Manga volumes by title".into(),
                    description: Some("Total volumes per manga series.".into()),
                    spec: json!({
                        "render": "bar",
                        "series": [{
                            "label": "Volumes",
                            "source": "dataset:demo-manga-comics:works",
                            "metric": { "kind": "sum", "field": "volumes" },
                            "group_by": "title",
                            "filters": [{ "field": "media_type", "op": "eq", "value": MANGA }]
                        }]
                    }),
                    ..Default::default()
                },
                PluginReport {
                    id: "demo-mc-wanted".into(),
                    name: "Wanted comics & manga".into(),
                    description: Some("Sample comics and manga not yet in the library.".into()),
                    spec: json!({
                        "render": "list",
                        "series": [{
                            "label": "Wanted",
                            "source": "dataset:demo-manga-comics:works",
                            "metric": { "kind": "rows" },
                            "filters": [{ "field": "owned", "op": "eq", "value": "false" }],
                            "sort_by": "year",
                            "sort": "asc",
                            "columns": ["title", "media_type", "author", "year"]
                        }]
                    }),
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc::operating("Demo manga & comics", "Sample public-domain and openly licensed comics and manga."),
                Doc::administering("Demo manga & comics", "Sample comics and manga from a single multi-type plugin."),
            ],
            ..Default::default()
        }
    }

    palantarr_sdk::guides!();

    /// Its catalogue, read.
    async fn check_upstream(&self, _c: &()) -> CheckOutcome {
        self.demo.counted(Self::TITLES)
    }
}

impl Showcase for MangaComics {
    type Title = Work;

    const TITLES: &'static str = "titles";

    fn demo(&self) -> &Demo<Work> {
        &self.demo
    }
}

#[async_trait]
impl Datasets for MangaComics {
    async fn dataset(&self, _c: &(), id: &str) -> Result<DatasetRows, PluginError> {
        if id != "works" {
            return Err(PluginError::Unsupported);
        }
        let rows = DATA
            .works
            .iter()
            .map(|w| {
                BTreeMap::from([
                    ("title".into(), json!(w.title)),
                    ("media_type".into(), json!(w.media_type)),
                    ("author".into(), json!([w.creator])),
                    ("year".into(), json!(w.year)),
                    ("format".into(), json!(w.format)),
                    ("volumes".into(), json!(w.volumes)),
                    ("rating".into(), json!(w.rating)),
                    ("owned".into(), json!(w.owned)),
                    ("genre".into(), json!(w.genres)),
                ])
            })
            .collect();
        Ok(DatasetRows { rows })
    }
}

#[async_trait]
impl Requests for MangaComics {
    async fn request(&self, _c: &(), r: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.demo.request(&r)
    }
}

palantarr_sdk::lacks!(MangaComics: Views);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(DemoMangaComics, DemoMangaComics::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_demo_catalogue::day;
    use palantarr_sdk::{CalendarQuery, LibraryQuery, RequestStatus, SearchQuery, plugin::Plugin};
    use std::collections::HashSet;

    use super::*;

    #[tokio::test]
    async fn default_window_count() {
        let q = CalendarQuery { start: day(-7), end: day(28) };
        let entries = DemoMangaComics::default().calendar(q).await.unwrap();
        assert_eq!(entries.len(), IN_DEFAULT_WINDOW);
        assert!(entries.iter().all(|e| e.label.contains("(demo)")));
    }

    #[tokio::test]
    async fn library_per_media_type() {
        let d = DemoMangaComics::default();
        let manga = d.library(LibraryQuery { media_type: Some(MANGA.into()) }).await.unwrap();
        assert_eq!(manga.len(), MANGA_OWNED);
        assert!(manga.iter().all(|m| m.media_type == MANGA && m.fields.contains_key("volumes")));
        let comics = d.library(LibraryQuery { media_type: Some(COMIC.into()) }).await.unwrap();
        assert!(comics.iter().all(|c| c.media_type == COMIC && !c.fields.contains_key("volumes")));
        assert_eq!(d.library(LibraryQuery::default()).await.unwrap().len(), manga.len() + comics.len());
    }

    #[test]
    fn every_item_fills_only_its_types_fields_and_has_source_metadata() {
        let mut ids = HashSet::new();
        let readme = include_str!("../docs/README.md");
        for w in &DATA.works {
            assert!(ids.insert(w.id.as_str()), "duplicate work id {}", w.id);
            let declared: HashSet<_> = fields(&w.media_type).into_iter().map(|f| f.id).collect();
            let built = item(w);
            assert!(built.fields.keys().all(|k| declared.contains(k)), "{}", w.id);
            assert_eq!(built.parts.len(), w.volumes as usize, "parts count mismatch for {}", w.id);
            assert!(!w.license.is_empty(), "missing license for {}", w.id);
            assert!(!w.overview.is_empty(), "missing overview for {}", w.id);
            assert!(w.link.starts_with("https://"), "missing source link for {}", w.id);
            assert!(readme.contains(&w.title), "README.md must credit {}", w.title);
            assert!(readme.contains(&w.link), "README.md must link {}", w.link);
        }
    }

    #[test]
    fn a_works_creator_wrote_and_drew_it_and_its_genres_are_tags() {
        for t in [COMIC, MANGA] {
            let f = fields(t);
            assert!([Field::author(), Field::artist(), Field::genre()].iter().all(|w| f.contains(w)), "{t}");
        }
        let f = item(&DATA.works[0]).fields;
        assert_eq!((&f["author"], &f["artist"]), (&json!(["David Revoy"]), &json!(["David Revoy"])));
        assert_eq!(f["genre"], json!(["Fantasy", "Comedy"]));
    }

    #[test]
    fn comics_are_browsed_by_publisher_and_manga_by_genre() {
        let by: Vec<_> = MangaComics::default().manifest().media_types.into_iter().map(|t| t.browse_by).collect();
        assert_eq!(by, [Some("publisher".to_owned()), Some("genre".to_owned())]);
        let comics = DATA.works.iter().filter(|w| w.media_type == COMIC).map(item);
        assert!(comics.into_iter().all(|c| c.fields.contains_key("publisher")));
    }

    #[test]
    fn a_comic_of_frankenstein_shares_the_novels_author_genre_and_collection_and_has_its_cover() {
        let w = DATA.works.iter().find(|w| w.id == "c5").expect("c5");
        let built = item(w);
        assert_eq!(built.media_type, COMIC);
        assert!(built.available, "in the library, so the tags find it there");
        assert_eq!(built.fields["author"], json!(["Dick Briefer", "Mary Shelley"]));
        assert_eq!(built.fields["artist"], json!(["Dick Briefer"]));
        assert_eq!(built.fields["collection"], json!(["Frankenstein"]));
        assert!(built.fields["genre"].as_array().unwrap().contains(&json!("Horror")));
        assert_eq!(built.image.as_deref(), Some("plugin-image:cover/comic/c5.jpg"));
        let cover = w.cover.as_ref().expect("a cover");
        let readme = include_str!("../docs/README.md");
        assert!(readme.contains(&cover.page) && readme.contains(&cover.licence));
        let without = DATA.works.iter().find(|w| w.cover.is_none()).expect("one without");
        assert_eq!(item(without).image, None, "no cover, none");
        assert_eq!(MangaComics::default().demo.cover_problems(), Vec::<String>::new(), "each kept in covers/");
    }

    #[test]
    fn every_event_is_a_demo_linking_its_source() {
        assert!(DATA.events.iter().all(|e| e.label.contains("(demo)") && e.link.starts_with("https://")));
    }

    #[tokio::test]
    async fn lookup_search_check_and_docs_work() {
        let d = DemoMangaComics::default();
        let c1 = d.item(COMIC, "c1").await.unwrap().expect("c1 exists");
        assert_eq!(c1.title, "Pepper&Carrot");
        assert!(d.item(MANGA, "c1").await.unwrap().is_none());
        let m1 = d.item(MANGA, "m1").await.unwrap().expect("m1 exists");
        assert_eq!(m1.title, "Hokusai Manga");
        assert_eq!(m1.parts.len(), 15);

        let revoy = d.search(SearchQuery::new("revoy")).await.unwrap();
        assert_eq!(revoy.len(), 1);
        assert_eq!(revoy[0].item.id, "c1");
        let sato = d.search(SearchQuery { q: "black jack".into(), media_type: Some(MANGA.into()) }).await.unwrap();
        assert_eq!(sato.len(), 1);
        assert_eq!(sato[0].item.id, "m2");

        let check = d.check("catalogue").await.unwrap();
        assert!(check.ok);
        assert!(check.message.contains("8 titles"));
        assert!(matches!(d.check("other").await, Err(PluginError::BadRequest(_))));

        assert!(d.doc_file("README.md").is_some());
        assert!(d.doc_file("missing.md").is_none());
    }

    #[tokio::test]
    async fn an_item_is_named_by_type_and_id() {
        let d = DemoMangaComics::default();
        let wrong_type = ItemRef::new(COMIC, "m3");
        assert!(matches!(d.request(wrong_type).await, Err(PluginError::BadRequest(_))));
        let m3 = ItemRef::new(MANGA, "m3");
        assert_eq!(d.request(m3.clone()).await.unwrap().status, RequestStatus::Approved);
        assert_eq!(d.request_status(vec![m3]).await.unwrap()[0].status, RequestStatus::Approved);
        let found = d.search(SearchQuery { q: "hokusai".into(), media_type: Some(MANGA.into()) }).await.unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].in_library);
    }

    #[tokio::test]
    async fn dataset_and_manifest_are_valid() {
        let d = DemoMangaComics::default();
        assert!(d.manifest().problems().is_empty());
        let rows = d.dataset("works").await.unwrap().rows;
        assert_eq!(rows.len(), DATA.works.len());
        assert_eq!(rows[0].get("author"), Some(&json!(["David Revoy"])));
        assert!(matches!(d.dataset("other").await, Err(PluginError::Unsupported)));
    }
}
