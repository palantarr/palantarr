//! A metadata catalogue's plugin: a service that knows titles it doesn't
//! keep, searched and looked up for others, with its calendar, discover
//! lists, artwork and images.
//!
//! A catalogue is an [`Integration`] and implements [`Catalogue`];
//! [`Provider`] adapts it to the parts of the plugin
//! (`Integrated(Provider(catalogue))`), and [`manifest`] is what its
//! manifest says of it. Search, lookup and images every catalogue answers;
//! a calendar, discover lists, titles by tag and artwork only one that
//! says so.

use async_trait::async_trait;
use palantarr_sdk::{
    ArtworkMatch, ArtworkResolveRequest, ArtworkRole, CalendarEntry, CalendarQuery, CatalogueLookup,
    CatalogueLookupRequest, CatalogueResults, CatalogueSearchRequest, CatalogueTaggedRequest, CatalogueTitle,
    ImageSize, Item, Manifest, MediaType, OfferedCapability, SearchQuery, SearchResult,
    http::Response,
    integration::{Adapts, Artwork, Brokered, Integration, Views, Watching},
    runtime::{ImageResponse, PluginError},
    service, uses,
};
use serde_json::{Value, json};

/// At most this many names are a title's tags of one prefix (see
/// [`tag_names`]): its cast's top-billed, its first directors, authors and
/// studios.
pub const TAG_NAMES_KEPT: usize = 10;

/// The brokered capabilities a catalogue offers for its media types.
const BROKERED: [&str; 3] = [service::CATALOGUE_SEARCH, service::CATALOGUE_LOOKUP, service::DISCOVER];

/// A service that knows titles.
#[async_trait]
pub trait Catalogue: Integration {
    /// Whether it has a calendar ([`Self::calendar`]).
    const CALENDAR: bool = false;
    /// Whether it has discover lists ([`Self::discover`]).
    const DISCOVER: bool = false;
    /// Whether it knows titles by tag ([`Self::tagged`]).
    const TAGGED: bool = false;

    /// The titles matching `query`, of `media_type` (any it has, for none):
    /// at most `limit`.
    async fn search(
        &self,
        c: &Self::Config,
        query: &str,
        media_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CatalogueTitle>, PluginError>;

    /// The title `req` asks for, by its id or others'.
    async fn lookup(
        &self,
        c: &Self::Config,
        req: CatalogueLookupRequest,
    ) -> Result<Option<CatalogueTitle>, PluginError>;

    /// Title `id`, of `media_type`.
    async fn title(&self, c: &Self::Config, media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, PluginError>;

    /// Its calendar: none, unless [`Self::CALENDAR`].
    async fn calendar(&self, _c: &Self::Config, _q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![])
    }

    /// The `discover` lists `payload` asks for: unsupported, unless
    /// [`Self::DISCOVER`].
    async fn discover(&self, _c: &Self::Config, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// The titles carrying `req`'s tag, of its media type (any it has, for
    /// none): unsupported, unless [`Self::TAGGED`]. Those before its
    /// `since` and past its limit are left out for it.
    async fn tagged(
        &self,
        _c: &Self::Config,
        _req: CatalogueTaggedRequest,
    ) -> Result<Vec<CatalogueTitle>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Artwork for `req`'s items: unsupported, unless its manifest names
    /// artwork roles.
    async fn artwork_resolve(
        &self,
        _c: &Self::Config,
        _req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// One of its images, by the reference its titles name it with
    /// (`plugin-image:<reference>`).
    async fn image(&self, c: &Self::Config, path: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError>;
}

/// Catalogue `C`'s manifest: plugin `id`, `name` at `version`, its
/// `media_types` (searched, looked up, and on its calendar, discovered
/// and by tag if it has them), and artwork in `roles` (none, for no artwork) for
/// titles by the ids of `schemes`. The rest is filled in over it.
pub fn manifest<C: Catalogue>(
    id: &str,
    name: &str,
    version: &str,
    media_types: Vec<MediaType>,
    roles: Vec<ArtworkRole>,
    schemes: &[&str],
) -> Manifest {
    let services = [
        Some(service::SEARCH),
        Some(service::LOOKUP),
        C::CALENDAR.then_some(service::CALENDAR),
        (!roles.is_empty()).then_some(service::ARTWORK),
    ];
    let mut offers = OfferedCapability::each(&services.into_iter().flatten().collect::<Vec<_>>());
    let tagged = C::TAGGED.then_some(service::CATALOGUE_TAGGED);
    let brokered = BROKERED.into_iter().filter(|c| *c != "discover" || C::DISCOVER).chain(tagged);
    for capability in brokered {
        offers.extend(media_types.iter().map(|mt| OfferedCapability::new(capability).media_type(&mt.id)));
    }
    Manifest {
        uses: vec![uses::Use::Metadata],
        media_types,
        artwork_roles: roles,
        artwork_schemes: schemes.iter().map(|s| (*s).into()).collect(),
        offers,
        store_bounds: vec![palantarr_sdk::catalogue_cache::store_bound()],
        ..Manifest::new(id, name, version)
    }
}

/// `names` as one prefix's tags: trimmed, any blank left out, each once,
/// the first [`TAG_NAMES_KEPT`].
pub fn tag_names<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut kept: Vec<String> = vec![];
    for name in names {
        let name = name.as_ref().trim();
        if kept.len() < TAG_NAMES_KEPT && !name.is_empty() && !kept.iter().any(|k| k == name) {
            kept.push(name.to_owned());
        }
    }
    kept
}

/// `titles` newest first, each once (by its media type and id): those not
/// dated yet first, as still to come. Titles by tag are answered so.
pub fn newest_first(mut titles: Vec<CatalogueTitle>) -> Vec<CatalogueTitle> {
    let mut seen = std::collections::HashSet::new();
    titles.retain(|t| seen.insert((t.media_type.clone(), t.id.clone())));
    titles.sort_by(|a, b| match (&a.release_date, &b.release_date) {
        (Some(a), Some(b)) => b.cmp(a),
        (a, b) => a.is_some().cmp(&b.is_some()),
    });
    titles
}

/// Whether an upstream's `name` is a tag's `value`: equal, case and outer
/// space aside. A catalogue answers for what is named so, not a guess.
pub fn same_name(name: &str, value: &str) -> bool {
    name.trim().to_lowercase() == value.trim().to_lowercase()
}

/// One of a catalogue's images, as `resp` brought it (`fallback` its type
/// if it names none): kept a day, whatever it says, as a catalogue's
/// images don't change.
pub fn image_kept(resp: Response, fallback: &str) -> Result<Option<ImageResponse>, PluginError> {
    Ok(ImageResponse::passed_on(resp, fallback)?
        .map(|img| ImageResponse { cache_control: Some("public, max-age=86400".into()), ..img }))
}

/// What `cat` answers to the brokered `capability` with `payload`, its
/// settings `c`: a search, lookup or titles by tag for others, or its
/// discover lists.
pub async fn brokered<C: Catalogue>(
    cat: &C,
    c: &C::Config,
    capability: &str,
    payload: Value,
) -> Result<Value, PluginError> {
    match capability {
        service::CATALOGUE_SEARCH => {
            let req = CatalogueSearchRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
            let limit = req.limit_or(SEARCHED.0, SEARCHED.1);
            let items = cat.search(c, &req.query, req.media_type.as_deref(), limit).await?;
            Ok(json!(CatalogueResults { items }))
        }
        service::CATALOGUE_LOOKUP => {
            let req = CatalogueLookupRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
            Ok(json!(CatalogueLookup { item: cat.lookup(c, req).await? }))
        }
        service::CATALOGUE_TAGGED if C::TAGGED => {
            let req = CatalogueTaggedRequest::from_payload(payload).map_err(PluginError::BadRequest)?;
            let limit = req.limit_or(SEARCHED.0, SEARCHED.1);
            let mut items = cat.tagged(c, req.clone()).await?;
            items.retain(|t| req.keeps(t.release_date.as_deref()));
            items.truncate(limit);
            Ok(json!(CatalogueResults { items }))
        }
        service::DISCOVER if C::DISCOVER => cat.discover(c, payload).await,
        _ => Err(PluginError::Unsupported),
    }
}

/// A [`Catalogue`] as the parts of a plugin: its own search and lookup
/// are its titles, not in a library.
#[derive(Default)]
pub struct Provider<C>(pub C);

/// What a search for others lists at most, by default and at most.
const SEARCHED: (usize, usize) = (20, 50);

impl<C: Catalogue> Adapts for Provider<C> {
    type Inner = C;

    fn inner(&self) -> &C {
        &self.0
    }
}

#[async_trait]
impl<C: Catalogue> Views for Provider<C> {
    async fn search(&self, c: &C::Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let found = self.0.search(c, &q.q, q.media_type.as_deref(), SEARCHED.0).await?;
        Ok(found.into_iter().map(|t| SearchResult { item: t.into(), in_library: false }).collect())
    }

    async fn item(&self, c: &C::Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(self.0.title(c, media_type, id).await?.map(Item::from))
    }

    async fn calendar(&self, c: &C::Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.0.calendar(c, q).await
    }

    async fn image(&self, c: &C::Config, path: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.0.image(c, path, size).await
    }
}

#[async_trait]
impl<C: Catalogue> Brokered for Provider<C> {
    async fn capability(&self, c: &C::Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        brokered(&self.0, c, capability, payload).await
    }
}

#[async_trait]
impl<C: Catalogue> Artwork for Provider<C> {
    async fn artwork_resolve(
        &self,
        c: &C::Config,
        req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.0.artwork_resolve(c, req).await
    }
}

#[async_trait]
impl<C: Catalogue> Watching for Provider<C> {
    async fn discover(&self, c: &C::Config, payload: Value) -> Result<Value, PluginError> {
        self.0.discover(c, payload).await
    }
}

palantarr_sdk::lacks!(impl[C: Catalogue] Provider<C>: Datasets, Assets, Requests, Arrivals, Jobs);

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use palantarr_sdk::{
        CheckOutcome, DiscoverList, Discovered,
        integration::{Configured, Integrated},
        runtime::{Plugin, UiFile},
    };

    use super::*;

    /// Knows one zine, `z1`, called "Zine".
    struct Zines;

    fn zine() -> CatalogueTitle {
        CatalogueTitle {
            id: "z1".into(),
            media_type: "zine".into(),
            title: "Zine".into(),
            image: Some(palantarr_sdk::image_ref("cover/z1.jpg")),
            ..Default::default()
        }
    }

    impl Configured for Zines {
        type Config = usize;

        fn config() -> Result<usize, PluginError> {
            Ok(3)
        }
    }

    #[async_trait]
    impl Integration for Zines {
        fn manifest(&self) -> Manifest {
            manifest::<Self>(
                "zines",
                "Zines",
                "0.1.0",
                vec![MediaType::new("zine", "Zines")],
                vec![ArtworkRole::Cover],
                &["zid"],
            )
        }

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        async fn check_upstream(&self, c: &usize) -> CheckOutcome {
            CheckOutcome::ok(c.to_string())
        }
    }

    #[async_trait]
    impl Catalogue for Zines {
        const DISCOVER: bool = true;
        const TAGGED: bool = true;

        async fn tagged(&self, _c: &usize, req: CatalogueTaggedRequest) -> Result<Vec<CatalogueTitle>, PluginError> {
            let dated = |id: &str, date: Option<&str>| CatalogueTitle {
                id: id.into(),
                subtitle: Some(format!("{}:{}", req.prefix, req.value)),
                release_date: date.map(str::to_owned),
                ..zine()
            };
            Ok(vec![dated("z1", Some("2020-01-01")), dated("z2", Some("2027-03-04")), dated("z3", None)])
        }

        async fn search(
            &self,
            _c: &usize,
            query: &str,
            _media_type: Option<&str>,
            limit: usize,
        ) -> Result<Vec<CatalogueTitle>, PluginError> {
            Ok(vec![CatalogueTitle { subtitle: Some(format!("{query} {limit}")), ..zine() }])
        }

        async fn lookup(&self, _c: &usize, req: CatalogueLookupRequest) -> Result<Option<CatalogueTitle>, PluginError> {
            Ok((req.id.as_deref() == Some("z1")).then(zine))
        }

        async fn title(&self, _c: &usize, _media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, PluginError> {
            Ok((id == "z1").then(zine))
        }

        async fn calendar(&self, _c: &usize, _q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
            let z = zine();
            Ok(vec![CalendarEntry {
                id: z.id,
                media_type: z.media_type,
                title: z.title,
                image: z.image,
                ..Default::default()
            }])
        }

        async fn discover(&self, c: &usize, _payload: Value) -> Result<Value, PluginError> {
            let items = vec![Item::from(zine()).into()];
            Ok(json!(Discovered {
                lists: vec![DiscoverList { id: "recent".into(), label: c.to_string(), items }],
                ..Default::default()
            }))
        }

        async fn artwork_resolve(
            &self,
            _c: &usize,
            req: ArtworkResolveRequest,
        ) -> Result<Vec<ArtworkMatch>, PluginError> {
            Ok(req.items.iter().map(|_| ArtworkMatch::default()).collect())
        }

        async fn image(&self, _c: &usize, _path: &str, _size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn searches_and_lookups_for_others_are_the_catalogues_with_their_limits() {
        let p = Integrated(Provider(Zines));
        let found = p.handle_capability("catalogue.search", json!({ "query": "zi" })).await.unwrap();
        assert_eq!(found["items"][0]["subtitle"], "zi 20");
        let found = p.handle_capability("catalogue.search", json!({ "query": "zi", "limit": 99 })).await.unwrap();
        assert_eq!(found["items"][0]["subtitle"], "zi 50");
        let looked = p.handle_capability("catalogue.lookup", json!({ "id": "z1" })).await.unwrap();
        assert_eq!(looked["item"]["title"], "Zine");
        assert_eq!(looked["item"]["image"], "plugin-image:cover/z1.jpg", "for others to pass on");
        let discovered = p.handle_capability("discover", json!({})).await.unwrap();
        assert_eq!(discovered["lists"][0]["label"], "3");
        // Its images, its own: references to its /v1/images.
        assert_eq!(discovered["lists"][0]["items"][0]["image"], "plugin-image:cover/z1.jpg");
        assert!(matches!(p.handle_capability("other", Value::Null).await, Err(PluginError::Unsupported)));
    }

    #[tokio::test]
    async fn titles_by_tag_are_the_catalogues_since_the_date_asked_and_at_most_the_limit() {
        let p = Integrated(Provider(Zines));
        let ask = |payload| p.handle_capability("catalogue.tagged", payload);
        let all = ask(json!({ "prefix": "Studio", "value": "Inkwell" })).await.unwrap();
        let ids = |v: &Value| v["items"].as_array().unwrap().iter().map(|i| i["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(&all), [json!("z1"), json!("z2"), json!("z3")]);
        assert_eq!(all["items"][0]["subtitle"], "studio:Inkwell", "asked as read: the prefix lower-cased");
        let since = ask(json!({ "prefix": "studio", "value": "Inkwell", "since": "2026-01-01" })).await.unwrap();
        assert_eq!(ids(&since), [json!("z2"), json!("z3")], "out since, or not dated yet");
        let one = ask(json!({ "prefix": "studio", "value": "Inkwell", "limit": 1 })).await.unwrap();
        assert_eq!(ids(&one), [json!("z1")]);
        assert!(matches!(ask(json!({ "prefix": "studio" })).await, Err(PluginError::BadRequest(_))));
        // Its images, its own: references to its /v1/images.
        assert_eq!(all["items"][0]["image"], "plugin-image:cover/z1.jpg", "as every answer has it");
    }

    #[test]
    fn titles_by_tag_are_newest_first_each_once_the_undated_first() {
        let dated = |id: &str, media_type: &str, date: Option<&str>| CatalogueTitle {
            id: id.into(),
            media_type: media_type.into(),
            release_date: date.map(str::to_owned),
            ..zine()
        };
        let titles = vec![
            dated("a", "zine", Some("2001-02-03")),
            dated("b", "zine", Some("2024-05-06")),
            dated("a", "zine", Some("2001-02-03")),
            dated("a", "pamphlet", Some("1999-01-01")),
            dated("c", "zine", None),
        ];
        let sorted: Vec<(String, String)> = newest_first(titles).into_iter().map(|t| (t.media_type, t.id)).collect();
        let pair = |mt: &str, id: &str| (mt.to_owned(), id.to_owned());
        assert_eq!(sorted, [pair("zine", "c"), pair("zine", "b"), pair("zine", "a"), pair("pamphlet", "a")]);
    }

    #[test]
    fn a_name_is_a_tags_value_case_and_outer_space_aside() {
        assert!(same_name(" Ada Vance", "ada vance ") && same_name("ÉLAN", "élan"));
        assert!(!same_name("Ada Vancette", "Ada Vance") && !same_name("Ada  Vance", "Ada Vance"));
    }

    #[tokio::test]
    async fn its_own_search_and_items_are_titles_not_in_a_library() {
        let p = Integrated(Provider(Zines));
        let hits = p.search(SearchQuery::new("zi")).await.unwrap();
        assert_eq!((hits[0].item.title.as_str(), hits[0].in_library), ("Zine", false));
        assert_eq!(p.item("zine", "z1").await.unwrap().map(|i| i.id), Some("z1".into()));
        // Its images, its own: references to its /v1/images.
        assert_eq!(hits[0].item.image.as_deref(), Some("plugin-image:cover/z1.jpg"));
        assert_eq!(p.item("zine", "z1").await.unwrap().unwrap().image.as_deref(), Some("plugin-image:cover/z1.jpg"));
        let entries = p.calendar(CalendarQuery::month(2026, 1).unwrap()).await.unwrap();
        assert_eq!(entries[0].image.as_deref(), Some("plugin-image:cover/z1.jpg"));
        assert_eq!(p.check("upstream").await.unwrap(), CheckOutcome::ok("3"));
        assert!(matches!(p.check("other").await, Err(PluginError::BadRequest(_))));
    }

    #[test]
    fn its_manifest_offers_each_capability_for_each_media_type() {
        let m = Zines.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        for capability in BROKERED {
            assert_eq!(m.offer(capability, Some("zine"), None), Some(0), "{capability}");
        }
        assert_eq!(m.offer(service::CATALOGUE_TAGGED, Some("zine"), None), Some(0));
        assert_eq!(m.uses, [uses::Use::Metadata]);
        assert_eq!(m.offer(service::CALENDAR, None, None), None, "no calendar of its own");
        assert!(m.offer(service::ARTWORK, None, None).is_some());
    }

    /// Knows no zine, and has no artwork, calendar or discover lists.
    struct Plain;

    impl Configured for Plain {
        type Config = ();

        fn config() -> Result<(), PluginError> {
            Ok(())
        }
    }

    #[async_trait]
    impl Integration for Plain {
        fn manifest(&self) -> Manifest {
            manifest::<Self>("plain", "Plain", "0.1.0", vec![MediaType::new("zine", "Zines")], vec![], &[])
        }

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        async fn check_upstream(&self, _c: &()) -> CheckOutcome {
            CheckOutcome::ok("")
        }
    }

    #[async_trait]
    impl Catalogue for Plain {
        async fn search(&self, _: &(), _: &str, _: Option<&str>, _: usize) -> Result<Vec<CatalogueTitle>, PluginError> {
            Ok(vec![])
        }

        async fn lookup(&self, _: &(), _: CatalogueLookupRequest) -> Result<Option<CatalogueTitle>, PluginError> {
            Ok(None)
        }

        async fn title(&self, _: &(), _: &str, _: &str) -> Result<Option<CatalogueTitle>, PluginError> {
            Ok(None)
        }

        async fn image(&self, _: &(), _: &str, _: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn a_catalogue_offers_only_the_calendar_discover_and_artwork_it_has() {
        let m = Plain.manifest();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        for absent in [service::CALENDAR, service::ARTWORK] {
            assert_eq!(m.offer(absent, None, None), None, "{absent}");
        }
        assert_eq!(m.offer("discover", Some("zine"), None), None);
        assert_eq!(m.offer("catalogue.tagged", Some("zine"), None), None);
        assert_eq!(m.offer("catalogue.search", Some("zine"), None), Some(0));
        let p = Integrated(Provider(Plain));
        assert!(
            matches!(p.handle_capability("discover", json!({})).await, Err(PluginError::Unsupported)),
            "no discover lists"
        );
        let tagged = p.handle_capability("catalogue.tagged", json!({ "prefix": "genre", "value": "x" })).await;
        assert!(matches!(tagged, Err(PluginError::Unsupported)), "no titles by tag");
    }
}
