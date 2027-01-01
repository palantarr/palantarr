//! A demo plugin's catalogue: the titles and calendar events it reads from
//! its own file, the events dated from today so the calendar always has
//! something on, and what's requested kept in memory (a restart forgets it).
//! The plugin says what a title is ([`Title`]); [`Demo`] answers the
//! calendar, library, search, lookup and requests over them
//! ([`service::TITLES`](palantarr_sdk::service::TITLES)). A demo plugin is
//! a [`Showcase`]; [`Shown`] is the integration it makes.
//!
//! A title may have a [`Cover`]: a public-domain image, credited, whose
//! thumbnail the plugin keeps in its `covers/<type>/<id>.jpg` and serves
//! (`GET /v1/images/cover/<type>/<id>.jpg`), compiled in ([`covers!`]) so
//! a demo never waits on the internet. `.github/scripts/demo-files.mjs`
//! makes the thumbnails from the source, and copies them for the static demo.

use std::{collections::HashSet, sync::Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Days, NaiveDate, Utc};
use palantarr_sdk::{
    AppRequest, CalendarEntry, CalendarQuery, CheckOutcome, DatasetRows, Field, FieldKind, FillContext, FillData,
    ImageSize, Item, ItemRef, ItemStatus, LibraryQuery, PluginCheck, RequestOutcome, RequestStatus, SearchQuery,
    SearchResult, http, image_ref,
    integration::{Adapts, Datasets, Integration, Requests, Views},
    plugin::{ImageResponse, PluginError},
    sync::Locked as _,
};
use serde::Deserialize;
use serde_json::Value;

/// When a title came into the library.
pub type Arrival = DateTime<Utc>;

/// One of a demo catalogue's titles.
pub trait Title: Sync + 'static {
    fn id(&self) -> &str;
    fn media_type(&self) -> &str;
    /// In the library; otherwise it can be requested.
    fn owned(&self) -> bool;
    /// When it came into the library, if the catalogue says.
    fn added(&self) -> Option<Arrival> {
        None
    }
    /// What a search finds it by: its title, who made it, ...
    fn searched_by(&self) -> Vec<&str>;
    /// As the contract has it.
    fn item(&self) -> Item;
    /// Its cover, when it has one whose licence lets it be shown.
    fn cover(&self) -> Option<&Cover> {
        None
    }
}

/// A title's cover: the image (`source`), the page saying its licence
/// (`page`), the licence, and who made it (`credit`). Only an image whose
/// licence allows redistribution, credited in the plugin's docs.
#[derive(Debug, Deserialize)]
pub struct Cover {
    pub source: String,
    pub page: String,
    pub licence: String,
    pub credit: String,
}

/// A [`Title`]'s methods for a title with the fields `id`, `media_type`,
/// `owned`, `added` and `cover` (an `Option<Cover>`), inside its `impl Title`.
#[macro_export]
macro_rules! entry {
    () => {
        fn id(&self) -> &str {
            &self.id
        }
        fn media_type(&self) -> &str {
            &self.media_type
        }
        fn owned(&self) -> bool {
            self.owned
        }
        fn added(&self) -> Option<$crate::Arrival> {
            self.added
        }
        fn cover(&self) -> Option<&$crate::Cover> {
            self.cover.as_ref()
        }
    };
}

/// A plugin's cover thumbnails: each the reference it's served at
/// (`cover/<type>/<id>.jpg`) and its bytes ([`covers!`]).
pub type Covers = &'static [(&'static str, &'static [u8])];

/// The [`Covers`] in the calling plugin's `covers/` folder, compiled in:
/// each named `"<type>/<id>"`, served as `cover/<type>/<id>.jpg` from
/// `covers/<type>/<id>.jpg`.
#[macro_export]
macro_rules! covers {
    ($($at:literal),* $(,)?) => {
        &[$((
            concat!("cover/", $at, ".jpg"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/covers/", $at, ".jpg")) as &[u8],
        )),*]
    };
}

/// `t`'s image, a plugin-served reference to its cover, when it has one.
pub fn cover_image<T: Title>(t: &T) -> Option<String> {
    t.cover().map(|_| image_ref(cover_reference(t)))
}

/// Where a title's cover is served: by its type and id, as ids are a type's.
fn cover_reference<T: Title>(t: &T) -> String {
    format!("cover/{}/{}.jpg", t.media_type(), t.id())
}

/// A calendar event `offset_days` from today.
#[derive(Debug, Deserialize)]
pub struct Event {
    pub offset_days: i64,
    pub media_type: String,
    pub title: String,
    pub subtitle: String,
    pub label: String,
    pub available: bool,
    pub link: String,
}

/// The day `offset` days from today (before it, when negative).
pub fn day(offset: i64) -> NaiveDate {
    let today = Utc::now().date_naive();
    if offset >= 0 { today + Days::new(offset as u64) } else { today - Days::new(offset.unsigned_abs()) }
}

/// The fields of a demo's written works (books, comics, manga): who wrote
/// it, its year, genres, the series or work it belongs to, rating, format
/// and licence.
pub fn written_fields() -> Vec<Field> {
    vec![
        Field::author(),
        Field::year(),
        Field::genre(),
        Field::collection(),
        Field::rating(),
        Field::new("format", "Format", FieldKind::Enum),
        Field::new("licence", "Licence", FieldKind::Text),
    ]
}

/// The check [`Demo::check`] runs: the catalogue reads.
pub fn catalogue_check() -> PluginCheck {
    PluginCheck { id: "catalogue".into(), label: "Catalogue readable".into() }
}

/// A plugin's catalogue, and the titles requested since it started.
pub struct Demo<T: 'static> {
    titles: &'static [T],
    events: &'static [Event],
    covers: Covers,
    requested: Mutex<HashSet<&'static str>>,
}

impl<T: Title> Demo<T> {
    pub fn new(titles: &'static [T], events: &'static [Event]) -> Self {
        Demo { titles, events, covers: &[], requested: Mutex::default() }
    }

    /// Serving `covers`, its titles' thumbnails.
    #[must_use]
    pub fn with_covers(self, covers: Covers) -> Self {
        Demo { covers, ..self }
    }

    /// The title `r` names.
    pub fn find(&self, r: &ItemRef) -> Option<&'static T> {
        self.titles.iter().find(|t| t.id() == r.item_id && t.media_type() == r.media_type)
    }

    /// The titles of `media_type` whose `prefix` field has `value`, as the
    /// library's tag query matches it: whole, ignoring case.
    pub fn tagged(&self, media_type: &str, prefix: &str, value: &str) -> Vec<String> {
        self.titles
            .iter()
            .filter(|t| t.media_type() == media_type)
            .map(T::item)
            .filter(|i| {
                let values = i.fields.get(prefix).and_then(Value::as_array).into_iter().flatten();
                values.filter_map(Value::as_str).any(|v| v.to_lowercase() == value.to_lowercase())
            })
            .map(|i| i.title)
            .collect()
    }

    /// The cover served at `reference` ([`cover_image`]'s).
    pub fn cover(&self, reference: &str) -> Option<&'static Cover> {
        self.titles.iter().filter(|t| cover_reference(*t) == reference).find_map(Title::cover)
    }

    /// The thumbnail of the cover served at `reference`, from its
    /// [`Covers`], kept a day (a cover doesn't change); `None` for another
    /// reference. Never fetched from the cover's source.
    pub fn image(&self, reference: &str) -> Option<ImageResponse> {
        self.cover(reference)?;
        let (_, bytes) = self.covers.iter().find(|(r, _)| *r == reference)?;
        Some(ImageResponse {
            cache_control: Some("public, max-age=86400".into()),
            etag: Some(http::tag_of(bytes)),
            ..ImageResponse::new("image/jpeg", bytes.to_vec())
        })
    }

    /// What's wrong with its covers: a title's without its thumbnail, or a
    /// thumbnail no title has as its cover.
    pub fn cover_problems(&self) -> Vec<String> {
        let kept = |r: &str| self.covers.iter().any(|(k, _)| *k == r);
        let missing = self
            .titles
            .iter()
            .filter(|t| t.cover().is_some())
            .map(|t| (cover_reference(t), t))
            .filter(|(r, _)| !kept(r));
        let missing = missing.map(|(r, t)| format!("{r}: {}'s cover isn't in covers/", t.item().title));
        let stray = self
            .covers
            .iter()
            .filter(|(r, _)| self.cover(r).is_none())
            .map(|(r, _)| format!("{r}: no title has it as its cover"));
        missing.chain(stray).collect()
    }

    /// The events in `q`'s window, each its index as its id.
    pub fn calendar(&self, q: &CalendarQuery) -> Vec<CalendarEntry> {
        self.events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let date = day(e.offset_days);
                (q.start..=q.end).contains(&date).then(|| CalendarEntry {
                    id: i.to_string(),
                    media_type: e.media_type.clone(),
                    title: e.title.clone(),
                    subtitle: Some(e.subtitle.clone()),
                    label: e.label.clone(),
                    available: e.available,
                    image: None,
                    link: Some(e.link.clone()),
                    ..CalendarEntry::all_day(date)
                })
            })
            .collect()
    }

    /// The titles owned, of the media type asked for.
    pub fn library(&self, q: &LibraryQuery) -> Vec<Item> {
        let owned = self.titles.iter().filter(|t| t.owned() && q.wants_media(t.media_type()));
        owned.map(|t| Item { added_at: t.added(), ..t.item() }).collect()
    }

    /// The titles of the media type asked for that a search finds.
    pub fn search(&self, q: &SearchQuery) -> Vec<SearchResult> {
        self.titles
            .iter()
            .filter(|t| q.wants_media(t.media_type()))
            .filter(|t| q.matches(&t.searched_by().into_iter().map(Some).collect::<Vec<_>>()))
            .map(|t| SearchResult { item: t.item(), in_library: t.owned() })
            .collect()
    }

    pub fn item(&self, media_type: &str, id: &str) -> Option<Item> {
        self.find(&ItemRef::new(media_type, id)).map(T::item)
    }

    /// Where `r` stands: in the library, requested since the plugin started,
    /// or (as the plugin would have it) asked for.
    pub fn status(&self, r: &ItemRef) -> Option<RequestStatus> {
        let t = self.find(r)?;
        Some(if t.owned() {
            RequestStatus::Available
        } else if self.requested.locked().contains(t.id()) {
            RequestStatus::Approved
        } else {
            RequestStatus::Requested
        })
    }

    /// Keeps `t` as requested, unless it's owned.
    pub fn take_request(&self, t: &'static T) {
        if !t.owned() {
            self.requested.locked().insert(t.id());
        }
    }

    /// Asks for `r`: approved at once, or already in the library.
    pub fn request(&self, r: &ItemRef) -> Result<RequestOutcome, PluginError> {
        let Some(t) = self.find(r) else {
            return Err(PluginError::BadRequest(format!("no {} {} here", r.media_type, r.item_id)));
        };
        self.take_request(t);
        let status = self.status(r).unwrap_or(RequestStatus::Requested);
        let message = (status == RequestStatus::Available).then(|| "Already in the library".to_owned());
        Ok(RequestOutcome { status, message })
    }

    /// Where those of `items` that are here stand.
    pub fn request_status(&self, items: Vec<ItemRef>) -> Vec<ItemStatus> {
        items
            .into_iter()
            .filter_map(|item| Some(ItemStatus { status: self.status(&item)?, item, ..Default::default() }))
            .collect()
    }

    /// [`catalogue_check`]: how many titles it read, as `what` they are.
    pub fn counted(&self, what: &str) -> CheckOutcome {
        CheckOutcome::ok(format!("{} {what}", self.titles.len()))
    }
}

/// A demo plugin: an integration without settings, its titles (a
/// [`Demo`]), and the parts that are its own: the rest of its views, its
/// datasets and its requests.
pub trait Showcase: Integration<Config = ()> + Views + Datasets + Requests {
    type Title: Title;

    /// What its titles are, as its `catalogue` check counts them.
    const TITLES: &'static str;

    fn demo(&self) -> &Demo<Self::Title>;
}

/// A [`Showcase`] as an integration without settings: its calendar,
/// library, search, lookup and request statuses its [`Demo`]'s, the rest
/// its own parts', and its checks its upstream's.
#[derive(Default)]
pub struct Shown<P>(pub P);

#[async_trait]
impl<P: Showcase> Adapts for Shown<P> {
    type Inner = P;

    fn inner(&self) -> &P {
        &self.0
    }

    const CHECKS: &'static [&'static str] = &["catalogue"];
}

#[async_trait]
impl<P: Showcase> Views for Shown<P> {
    async fn library(&self, _c: &(), q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(self.0.demo().library(&q))
    }

    async fn calendar(&self, _c: &(), q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(self.0.demo().calendar(&q))
    }

    async fn search(&self, _c: &(), q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(self.0.demo().search(&q))
    }

    async fn item(&self, _c: &(), media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(self.0.demo().item(media_type, id))
    }

    async fn fill(&self, c: &(), id: &str, context: FillContext) -> Result<FillData, PluginError> {
        self.0.fill(c, id, context).await
    }

    async fn app(&self, c: &(), request: AppRequest) -> Result<Value, PluginError> {
        self.0.app(c, request).await
    }

    /// A title's cover, else the plugin's own image.
    async fn image(&self, c: &(), reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        match self.0.demo().image(reference) {
            Some(cover) => Ok(Some(cover)),
            None => self.0.image(c, reference, size).await,
        }
    }
}

#[async_trait]
impl<P: Showcase> Datasets for Shown<P> {
    async fn dataset(&self, c: &(), id: &str) -> Result<DatasetRows, PluginError> {
        self.0.dataset(c, id).await
    }
}

#[async_trait]
impl<P: Showcase> Requests for Shown<P> {
    async fn request(&self, c: &(), item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.0.request(c, item).await
    }

    async fn request_status(&self, _c: &(), items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        Ok(self.0.demo().request_status(items))
    }
}

palantarr_sdk::lacks!(impl[P: Showcase] Shown<P>: Artwork, Watching, Brokered, Assets, Arrivals, Jobs);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::LazyLock;

    use super::*;

    struct Work {
        id: &'static str,
        media_type: &'static str,
        title: &'static str,
        owned: bool,
        cover: Option<Cover>,
    }

    impl Title for Work {
        fn id(&self) -> &str {
            self.id
        }
        fn media_type(&self) -> &str {
            self.media_type
        }
        fn owned(&self) -> bool {
            self.owned
        }
        fn searched_by(&self) -> Vec<&str> {
            vec![self.title]
        }
        fn item(&self) -> Item {
            let fields = [("genre".to_owned(), serde_json::json!(["Tides"]))].into();
            Item {
                id: self.id.into(),
                media_type: self.media_type.into(),
                title: self.title.into(),
                fields,
                ..Item::default()
            }
        }
        fn cover(&self) -> Option<&Cover> {
            self.cover.as_ref()
        }
    }

    fn cover(source: &str) -> Option<Cover> {
        Some(Cover {
            source: source.into(),
            page: "https://example.com/page".into(),
            licence: "Public domain".into(),
            credit: "Someone".into(),
        })
    }

    static WORKS: LazyLock<Vec<Work>> = LazyLock::new(|| {
        vec![
            Work { id: "1", media_type: "zine", title: "Tide Charts", owned: true, cover: None },
            Work { id: "2", media_type: "zine", title: "Lantern Moths", owned: false, cover: None },
            Work {
                id: "1",
                media_type: "map",
                title: "Tide Coast",
                owned: false,
                cover: cover("https://example.com/coast.jpg"),
            },
        ]
    });

    static EVENTS: LazyLock<Vec<Event>> = LazyLock::new(|| {
        [-10, 0, 30]
            .into_iter()
            .map(|offset_days| Event {
                offset_days,
                media_type: "zine".into(),
                title: format!("Issue {offset_days}"),
                subtitle: "A reissue (demo)".into(),
                label: "Out (demo)".into(),
                available: false,
                link: "https://example.com".into(),
            })
            .collect()
    });

    fn demo() -> Demo<Work> {
        Demo::new(&WORKS, &EVENTS)
    }

    #[test]
    fn a_tag_finds_the_titles_of_a_type_with_it_whole_and_in_any_case() {
        let d = demo();
        assert_eq!(d.tagged("zine", "genre", "tides"), ["Tide Charts", "Lantern Moths"]);
        assert!(d.tagged("zine", "genre", "tide").is_empty(), "whole");
        assert_eq!(d.tagged("map", "genre", "TIDES"), ["Tide Coast"], "of its type");
    }

    #[test]
    fn a_title_with_a_cover_is_its_image_named_by_type_and_id() {
        let d = demo();
        let coast = d.find(&ItemRef::new("map", "1")).unwrap();
        assert_eq!(cover_image(coast).as_deref(), Some("plugin-image:cover/map/1.jpg"));
        assert_eq!(cover_image(d.find(&ItemRef::new("zine", "1")).unwrap()), None);
        assert_eq!(d.cover("cover/map/1.jpg").map(|c| c.source.as_str()), Some("https://example.com/coast.jpg"));
        assert!(d.cover("cover/zine/1.jpg").is_none(), "a title without one");
        assert!(d.cover("cover/map/1").is_none() && d.cover("other").is_none());
    }

    #[tokio::test]
    async fn a_cover_is_the_plugins_own_bytes_never_fetched_from_its_source() {
        use palantarr_sdk::testing::{Answer, Upstream};
        let source = Upstream::start(|_| Answer::text("image/jpeg", "the source's full-size image")).await;
        let works = vec![Work {
            id: "1",
            media_type: "map",
            title: "Tide Coast",
            owned: true,
            cover: cover(&format!("{}/coast.jpg", source.url())),
        }];
        let kept: Covers = &[("cover/map/1.jpg", b"a thumbnail")];
        let d = Demo::new(Box::leak(works.into_boxed_slice()), &EVENTS).with_covers(kept);
        let img = d.image("cover/map/1.jpg").expect("its cover");
        assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", b"a thumbnail".as_slice()));
        assert_eq!(img.etag, Some(palantarr_sdk::http::tag_of(b"a thumbnail")), "a cache can ask again cheaply");
        assert!(img.cache_control.is_some());
        assert!(d.image("cover/map/2.jpg").is_none() && d.image("other").is_none());
        assert!(source.asked().is_empty(), "nothing asked of where it came from");
    }

    #[test]
    fn a_cover_without_its_thumbnail_or_a_thumbnail_without_a_cover_is_a_problem() {
        let kept: Covers = &[("cover/map/1.jpg", b"coast"), ("cover/zine/9.jpg", b"stray")];
        assert_eq!(demo().with_covers(kept).cover_problems(), ["cover/zine/9.jpg: no title has it as its cover"]);
        assert_eq!(demo().cover_problems(), ["cover/map/1.jpg: Tide Coast's cover isn't in covers/"]);
    }

    #[test]
    fn the_calendar_has_the_events_in_its_window_dated_from_today() {
        let d = demo();
        let week = d.calendar(&CalendarQuery { start: day(-7), end: day(7) });
        assert_eq!(week.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Issue 0"]);
        assert_eq!(week[0].id, "1");
        assert_eq!(d.calendar(&CalendarQuery { start: day(-40), end: day(40) }).len(), 3);
        assert!(d.calendar(&CalendarQuery { start: day(100), end: day(110) }).is_empty());
    }

    #[test]
    fn a_title_is_named_by_its_type_and_id_and_searched_within_its_type() {
        let d = demo();
        assert_eq!(d.item("map", "1").unwrap().title, "Tide Coast");
        assert!(d.item("map", "2").is_none());
        let zines = SearchQuery { q: "TIDE".into(), media_type: Some("zine".into()) };
        assert_eq!(d.search(&zines).iter().map(|r| r.in_library).collect::<Vec<_>>(), [true]);
        assert_eq!(d.search(&SearchQuery::new("tide")).len(), 2);
        assert_eq!(d.library(&LibraryQuery::default()).len(), 1);
        assert!(d.library(&LibraryQuery::of("map")).is_empty());
    }

    #[test]
    fn a_request_is_approved_and_kept_and_an_owned_title_is_already_there() {
        let d = demo();
        let wanted = ItemRef::new("zine", "2");
        assert_eq!(d.request_status(vec![wanted.clone()])[0].status, RequestStatus::Requested);
        assert_eq!(d.request(&wanted).unwrap().status, RequestStatus::Approved);
        assert_eq!(d.request_status(vec![wanted, ItemRef::new("zine", "9")]).len(), 1);
        let owned = d.request(&ItemRef::new("zine", "1")).unwrap();
        assert_eq!(
            (owned.status, owned.message.as_deref()),
            (RequestStatus::Available, Some("Already in the library"))
        );
        assert!(matches!(d.request(&ItemRef::new("map", "2")), Err(PluginError::BadRequest(_))));
        assert_eq!(d.counted("works").message, "3 works");
    }
}
