//! palantarr-plugin-demo-films-music: public-domain and open films and recordings.
//!
//! One of the demo plugins (with `demo-books`, `demo-manga-comics` and
//! `demo-games`): silent films of Frankenstein, Dracula and Sherlock Holmes,
//! an open film on a disc, and a 1915 recording of Danse macabre. Each title's tags (`author`,
//! `director`, `cast`, `studio`, `artist`, `genre`, `collection`) are the
//! shared prefixes, so a film is found with the book, reading and comic of
//! the same work in the other demos (`author:"Mary Shelley"`).
//!
//! The catalogue lives in `data/catalogue.json` (the static demo's fixtures
//! are what it answers over it). It has no calendar events: its titles are
//! all out. Requests are kept in memory, so a restart forgets them.

use std::{collections::BTreeMap, sync::LazyLock};

use async_trait::async_trait;
use palantarr_demo_catalogue::{Arrival, Cover, Demo, Event, Showcase, Shown, Title};
use palantarr_sdk::integration::{Configured, Integrated, Integration, Requests};
use palantarr_sdk::{
    CheckOutcome, Doc, Field, FieldKind, Item, ItemRef, Manifest, MediaType, OfferedCapability, RequestOutcome,
    plugin::PluginError, service, uses::Use,
};
use palantarr_titles::media_type::{MOVIE, MUSIC};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Catalogue {
    works: Vec<Work>,
    events: Vec<Event>,
}

/// A film or a recording.
#[derive(Deserialize)]
pub struct Work {
    id: String,
    media_type: String,
    title: String,
    year: i64,
    /// Its tags, by prefix: each a field its type declares.
    tags: BTreeMap<String, Vec<String>>,
    owned: bool,
    /// When it came into the library.
    #[serde(default)]
    added: Option<Arrival>,
    license: String,
    link: String,
    overview: String,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
    #[serde(default)]
    cover: Option<Cover>,
}

static DATA: LazyLock<Catalogue> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/catalogue.json")).expect("valid demo-films-music catalogue.json")
});

/// Icons as `data:` URLs: small SVGs in a grey that reads on light and dark.
const FILM_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='2' y='2' width='20' height='20' rx='2.2'/%3E%3Cpath d='M7 2v20M17 2v20M2 12h20M2 7h5M2 17h5M17 17h5M17 7h5'/%3E%3C/svg%3E";
const MUSIC_ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M9 18V5l12-2v13'/%3E%3Ccircle cx='6' cy='18' r='3'/%3E%3Ccircle cx='18' cy='16' r='3'/%3E%3C/svg%3E";

/// A type's fields: who made it, as its type credits them, then its year,
/// genres, the work it belongs to and its licence.
fn fields(media_type: &str) -> Vec<Field> {
    let credits = if media_type == MUSIC {
        vec![Field::artist(), Field::author()]
    } else {
        vec![Field::author(), Field::director(), Field::cast(), Field::studio()]
    };
    let rest = [Field::year(), Field::genre(), Field::collection(), Field::new("licence", "Licence", FieldKind::Text)];
    credits.into_iter().chain(rest).collect()
}

impl Title for Work {
    palantarr_demo_catalogue::entry!();

    fn searched_by(&self) -> Vec<&str> {
        let credited = ["author", "director", "artist"].into_iter().filter_map(|p| self.tags.get(p)).flatten();
        std::iter::once(self.title.as_str()).chain(credited.map(String::as_str)).collect()
    }
    fn item(&self) -> Item {
        item(self)
    }
}

fn item(w: &Work) -> Item {
    let mut fields: BTreeMap<String, serde_json::Value> =
        w.tags.iter().map(|(prefix, values)| (prefix.clone(), json!(values))).collect();
    fields.insert("year".into(), json!(w.year));
    fields.insert("licence".into(), json!(w.license));
    // A film by its director, a recording by its performers.
    let by = ["director", "artist"].into_iter().find_map(|p| w.tags.get(p)?.first());
    Item {
        id: w.id.clone(),
        media_type: w.media_type.clone(),
        title: w.title.clone(),
        subtitle: Some(by.map_or_else(|| w.year.to_string(), |by| format!("{by} · {}", w.year))),
        overview: Some(w.overview.clone()),
        image: palantarr_demo_catalogue::cover_image(w),
        link: Some(w.link.clone()),
        available: w.owned,
        fields,
        external_ids: w.external_ids.clone(),
        ..Default::default()
    }
}

/// The plugin: [`FilmsMusic`] shown.
pub type DemoFilmsMusic = Integrated<Shown<FilmsMusic>>;

/// The demo's catalogue.
pub struct FilmsMusic {
    demo: Demo<Work>,
}

impl Default for FilmsMusic {
    fn default() -> Self {
        let covers = palantarr_demo_catalogue::covers!["movie/f1", "movie/f2", "movie/f3", "movie/f4", "music/r1"];
        FilmsMusic { demo: Demo::new(&DATA.works, &DATA.events).with_covers(covers) }
    }
}

impl Configured for FilmsMusic {
    type Config = ();

    fn config() -> Result<(), PluginError> {
        Ok(())
    }
}

#[async_trait]
impl Integration for FilmsMusic {
    fn manifest(&self) -> Manifest {
        let mut films = MediaType::new(MOVIE, "Movies").icon(FILM_ICON).browsed_by(Field::genre().id);
        films.fields = fields(MOVIE);
        let mut music = MediaType::new(MUSIC, "Music").icon(MUSIC_ICON).browsed_by(Field::genre().id);
        music.fields = fields(MUSIC);
        Manifest {
            uses: vec![Use::Manager],
            media_types: vec![palantarr_titles::table::logged(films), music],
            offers: OfferedCapability::each(&service::TITLES),
            checks: vec![palantarr_demo_catalogue::catalogue_check()],
            docs: vec![
                Doc::operating(
                    "Demo films & music",
                    "Sample public-domain silent films, an open film and an early recording.",
                ),
                Doc::administering(
                    "Demo films & music",
                    "Sample public-domain and open films and music from one plugin.",
                ),
            ],
            ..Manifest::new("demo-films-music", "Demo films & music", env!("CARGO_PKG_VERSION"))
        }
    }

    palantarr_sdk::guides!();

    /// Its catalogue, read.
    async fn check_upstream(&self, _c: &()) -> CheckOutcome {
        self.demo.counted(Self::TITLES)
    }
}

impl Showcase for FilmsMusic {
    type Title = Work;

    const TITLES: &'static str = "titles";

    fn demo(&self) -> &Demo<Work> {
        &self.demo
    }
}

#[async_trait]
impl Requests for FilmsMusic {
    async fn request(&self, _c: &(), r: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.demo.request(&r)
    }
}

palantarr_sdk::lacks!(FilmsMusic: Views, Datasets);

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(DemoFilmsMusic, DemoFilmsMusic::default());

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::collections::HashSet;

    use palantarr_sdk::{LibraryQuery, SearchQuery, plugin::Plugin};

    use super::*;

    fn tagged(media_type: &str, prefix: &str, value: &str) -> Vec<String> {
        FilmsMusic::default().demo.tagged(media_type, prefix, value)
    }

    #[test]
    fn a_film_shares_its_source_works_author_and_collection() {
        for (author, collection, film) in [
            ("Mary Shelley", "Frankenstein", "Frankenstein"),
            ("Bram Stoker", "Dracula", "Nosferatu"),
            ("Arthur Conan Doyle", "Sherlock Holmes", "Sherlock Holmes"),
        ] {
            assert_eq!(tagged(MOVIE, "author", author), [film]);
            assert_eq!(tagged(MOVIE, "collection", collection), [film]);
        }
        assert_eq!(tagged(MOVIE, "director", "F. W. Murnau"), ["Nosferatu"]);
        assert_eq!(tagged(MOVIE, "cast", "Max Schreck"), ["Nosferatu"]);
        assert_eq!(tagged(MOVIE, "genre", "Horror").len(), 2);
        assert_eq!(tagged(MUSIC, "genre", "Horror"), ["Danse macabre"]);
        assert_eq!(tagged(MUSIC, "artist", "Prince's Orchestra"), ["Danse macabre"]);
    }

    #[test]
    fn every_item_fills_only_its_types_fields_and_has_source_metadata() {
        let mut ids = HashSet::new();
        let readme = include_str!("../docs/README.md");
        assert!(!DATA.works.is_empty());
        for w in &DATA.works {
            assert!(ids.insert((&w.media_type, &w.id)), "duplicate id {}", w.id);
            let declared: HashSet<_> = fields(&w.media_type).into_iter().map(|f| f.id).collect();
            assert!(item(w).fields.keys().all(|k| declared.contains(k)), "{}", w.id);
            assert!(w.owned, "{} is in the library, so the tags find it there", w.id);
            assert!(!w.license.is_empty() && !w.overview.is_empty(), "{}", w.id);
            assert!(readme.contains(&w.title) && readme.contains(&w.link), "README.md credits {}", w.title);
        }
    }

    #[test]
    fn a_title_with_a_cover_has_it_as_its_image_credited() {
        let readme = include_str!("../docs/README.md");
        let covered: Vec<_> = DATA.works.iter().filter(|w| w.cover.is_some()).collect();
        assert_eq!(covered.len(), 5, "the four films' posters and the record's label");
        for w in covered {
            let cover = w.cover.as_ref().expect("covered");
            assert_eq!(item(w).image, Some(format!("plugin-image:cover/{}/{}.jpg", w.media_type, w.id)));
            assert!(readme.contains(&cover.page) && readme.contains(&cover.licence), "README.md credits {}", w.title);
        }
        assert_eq!(FilmsMusic::default().demo.cover_problems(), Vec::<String>::new(), "each kept in covers/");
    }

    #[tokio::test]
    async fn library_search_check_and_docs_work() {
        let d = DemoFilmsMusic::default();
        assert!(d.manifest().problems().is_empty());
        assert_eq!(d.library(LibraryQuery::of(MOVIE)).await.unwrap().len(), 4);
        assert_eq!(d.library(LibraryQuery::of(MUSIC)).await.unwrap().len(), 1);
        let murnau = d.search(SearchQuery::new("murnau")).await.unwrap();
        assert_eq!(murnau.iter().map(|r| r.item.title.as_str()).collect::<Vec<_>>(), ["Nosferatu"]);
        let film = d.item(MOVIE, "f2").await.unwrap().expect("f2");
        assert_eq!(film.subtitle.as_deref(), Some("F. W. Murnau · 1922"));
        assert!(d.check("catalogue").await.unwrap().message.contains("5 titles"));
        assert!(d.doc_file("README.md").is_some() && d.doc_file("operating.md").is_some());
    }
}
