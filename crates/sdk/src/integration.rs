//! A plugin around an upstream: each call answered with the settings as
//! they are when it's made, by the part of the integration that answers it.
//!
//! An integration implements [`Integration`] and each part it has, its
//! answers taking its [`Configured::Config`]; the parts it hasn't it
//! [`lacks!`](crate::lacks) (everything in them unsupported). [`Integrated`] is the plugin. One
//! that adapts an integration of another shape says so ([`Adapts`]), and is
//! what that one is.

mod owed;

use async_trait::async_trait;
use serde_json::Value;

use crate::{
    AppRequest, ArtworkMatch, ArtworkResolveRequest, AssetsResponse, CalendarEntry, CalendarQuery, CheckOutcome,
    DatasetRows, Fill, FillContent, FillContext, FillData, ImageSize, Item, ItemRef, ItemStatus, JobOutcome,
    LibraryQuery, ListItem, Manifest, PluginEvent, RequestOutcome, SearchQuery, SearchResult, WidgetSize,
    events::MediaAvailable,
    plugin::{AssetBytes, AssetSource, ImageResponse, Plugin, PluginError, UiFile},
    service,
};
use owed::Owing;

/// How many titles the `recent` fill lists.
pub const RECENT: usize = 7;

/// The Home widget listing what's newest upstream, the `recent` fill
/// ([`Views::fill`]).
pub fn recent_fill(label: &str, order: i32) -> Fill {
    Fill {
        id: "recent".into(),
        slot: "home.widget".into(),
        label: label.into(),
        order,
        content: FillContent::List,
        needs: Some("browse".into()),
        size: Some(WidgetSize::new(6, 4).min(3, 2)),
        ..Default::default()
    }
}

/// An integration whose answers each need its settings.
pub trait Configured: Send + Sync + 'static {
    type Config: Send + Sync;

    /// Its settings as they are now, or why they won't do.
    fn config() -> Result<Self::Config, PluginError>;
}

/// What an integration is, and whether its upstream answers.
///
/// It says how its upstream answers: one that doesn't isn't one.
///
/// ```compile_fail
/// use palantarr_sdk::{
///     Manifest,
///     integration::{Configured, Integration},
///     plugin::{PluginError, UiFile},
/// };
///
/// struct Mute;
///
/// impl Configured for Mute {
///     type Config = ();
///
///     fn config() -> Result<(), PluginError> {
///         Ok(())
///     }
/// }
///
/// #[async_trait::async_trait]
/// impl Integration for Mute {
///     fn manifest(&self) -> Manifest {
///         Manifest::new("mute", "Mute", "0.1.0")
///     }
///
///     fn doc_file(&self, _path: &str) -> Option<UiFile> {
///         None
///     }
/// }
/// ```
#[async_trait]
pub trait Integration: Configured {
    fn manifest(&self) -> Manifest;

    /// Its documentation ([`guides!`](crate::guides) serves its guides).
    fn doc_file(&self, path: &str) -> Option<UiFile>;

    /// A file of its UI.
    fn ui_file(&self, _path: &str) -> Option<UiFile> {
        None
    }

    /// Its checks besides `upstream`.
    const CHECKS: &'static [&'static str] = &[];

    /// Whether the upstream answers, for the `upstream` check.
    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome;

    /// The check `id`, `upstream` or one of its [`CHECKS`](Self::CHECKS):
    /// [`Integration::check_upstream`], unless it says otherwise.
    async fn checked(&self, c: &Self::Config, _id: &str) -> CheckOutcome {
        self.check_upstream(c).await
    }

    /// The check `id` with its settings as they are now: settings it can't
    /// read are the check's failure; an id it hasn't, a bad request.
    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        if id != "upstream" && !Self::CHECKS.contains(&id) {
            return Err(PluginError::BadRequest(format!("no check {id}")));
        }
        CheckOutcome::configured(Self::config(), async |c| self.checked(c, id).await).await
    }
}

/// The library, calendar, search, lookup, fill, app and image answers.
#[async_trait]
pub trait Views: Configured {
    async fn library(&self, _c: &Self::Config, _q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn calendar(&self, _c: &Self::Config, _q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn search(&self, _c: &Self::Config, _q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn item(&self, _c: &Self::Config, _media_type: &str, _id: &str) -> Result<Option<Item>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// What the upstream added last, newest first: at most `n`.
    async fn recent(&self, _c: &Self::Config, _n: usize) -> Result<Vec<ListItem>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Fill `id`: unless it says otherwise, the `recent` fill's list of
    /// what the upstream added last ([`Views::recent`]), and no other.
    async fn fill(&self, c: &Self::Config, id: &str, _context: FillContext) -> Result<FillData, PluginError> {
        if id != "recent" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let mut items = self.recent(c, RECENT).await?;
        items.truncate(RECENT);
        Ok(FillData::List { items })
    }

    async fn app(&self, _c: &Self::Config, _request: AppRequest) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn image(
        &self,
        _c: &Self::Config,
        _reference: &str,
        _size: ImageSize,
    ) -> Result<Option<ImageResponse>, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// Resolves a launch URL for a [`crate::ViewerOpen::Link`] viewer (`GET /v1/open/{viewer}?item=…`).
    async fn open_viewer(
        &self,
        _c: &Self::Config,
        _viewer: &str,
        _item: &str,
    ) -> Result<crate::ViewerOpenResponse, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// The datasets its reports read.
#[async_trait]
pub trait Datasets: Configured {
    async fn dataset(&self, _c: &Self::Config, _id: &str) -> Result<DatasetRows, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// Artwork for others' items, by their catalogue ids.
#[async_trait]
pub trait Artwork: Configured {
    async fn artwork_resolve(
        &self,
        _c: &Self::Config,
        _req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// The brokered `discover`, `discover.personal` and `progress`: what's new
/// upstream, what's suggested from what its account did, and what was
/// watched, read or played and how far.
#[async_trait]
pub trait Watching: Configured {
    async fn discover(&self, _c: &Self::Config, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// The lists from what the account did, asked as `discover` is: only
    /// for the user whose account it is.
    async fn discover_personal(&self, _c: &Self::Config, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn progress(&self, _c: &Self::Config, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// The other capabilities it offers through the broker.
#[async_trait]
pub trait Brokered: Configured {
    async fn capability(&self, _c: &Self::Config, _capability: &str, _payload: Value) -> Result<Value, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// An item's files, and what each asset id serves.
#[async_trait]
pub trait Assets: Configured {
    async fn assets(
        &self,
        _c: &Self::Config,
        _media_type: &str,
        _item_id: &str,
    ) -> Result<AssetsResponse, PluginError> {
        Err(PluginError::Unsupported)
    }

    /// What an asset id serves: built here, or fetched from upstream.
    async fn asset(
        &self,
        _c: &Self::Config,
        _asset_id: &str,
        _range: Option<&str>,
    ) -> Result<AssetSource, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// Requests: a title asked for, and where those asked for stand.
#[async_trait]
pub trait Requests: Configured {
    async fn request(&self, _c: &Self::Config, _item: ItemRef) -> Result<RequestOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }

    async fn request_status(&self, _c: &Self::Config, _items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// Titles that arrive, of the media types its manifest declares: the
/// upstream has them picked up.
#[async_trait]
pub trait Arrivals: Configured {
    /// Has the upstream pick up `arrived`, of `media_type`: nothing, unless
    /// it says.
    async fn arrived(
        &self,
        _c: &Self::Config,
        _arrived: &MediaAvailable,
        _media_type: &str,
    ) -> Result<(), PluginError> {
        Ok(())
    }
}

/// Its scheduled jobs.
#[async_trait]
pub trait Jobs: Configured {
    async fn run_job(&self, _c: &Self::Config, _id: &str) -> Result<JobOutcome, PluginError> {
        Err(PluginError::Unsupported)
    }
}

/// `$t` has none of the parts named (`Artwork`, `Jobs`, ...): everything
/// in them is unsupported.
///
/// ```ignore
/// palantarr_sdk::lacks!(Acme: Artwork, Assets, Jobs);
/// palantarr_sdk::lacks!(impl[U: Upstream] Wrapped<U>: Artwork, Jobs);
/// ```
#[macro_export]
macro_rules! lacks {
    (impl[$($generics:tt)*] $t:ty: $part:ident $(, $rest:ident)* $(,)?) => {
        impl<$($generics)*> $crate::integration::$part for $t {}
        $crate::lacks!(impl[$($generics)*] $t: $($rest),*);
    };
    (impl[$($generics:tt)*] $t:ty:) => {};
    ($t:ty: $($part:ident),+ $(,)?) => {
        $crate::lacks!(impl[] $t: $($part),+);
    };
}

/// Implements [`Brokered`] for an indexer integration whose `indexer_search`
/// answers `indexer.search`.
#[macro_export]
macro_rules! broker_indexer {
    ($t:ty) => {
        #[async_trait::async_trait]
        impl $crate::integration::Brokered for $t {
            async fn capability(
                &self,
                c: &<Self as $crate::integration::Configured>::Config,
                capability: &str,
                payload: serde_json::Value,
            ) -> Result<serde_json::Value, $crate::runtime::PluginError> {
                match capability {
                    $crate::service::INDEXER_SEARCH => self.indexer_search(c, payload).await,
                    _ => Err($crate::runtime::PluginError::Unsupported),
                }
            }
        }
    };
}

/// An integration that adapts one of another shape: it is what
/// [`Adapts::Inner`] is ([`Integration`]), with its settings, and has its
/// checks unless it says.
#[async_trait]
pub trait Adapts: Send + Sync + 'static {
    type Inner: Integration;

    fn inner(&self) -> &Self::Inner;

    /// Its checks besides `upstream`.
    const CHECKS: &'static [&'static str] = <Self::Inner as Integration>::CHECKS;

    /// The check `id`, `upstream` or one of its [`CHECKS`](Self::CHECKS).
    async fn checked(&self, c: &<Self::Inner as Configured>::Config, id: &str) -> CheckOutcome {
        self.inner().checked(c, id).await
    }
}

impl<A: Adapts> Configured for A {
    type Config = <A::Inner as Configured>::Config;

    fn config() -> Result<Self::Config, PluginError> {
        A::Inner::config()
    }
}

#[async_trait]
impl<A: Adapts> Integration for A {
    fn manifest(&self) -> Manifest {
        self.inner().manifest()
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        self.inner().doc_file(path)
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        self.inner().ui_file(path)
    }

    const CHECKS: &'static [&'static str] = <A as Adapts>::CHECKS;

    async fn check_upstream(&self, c: &Self::Config) -> CheckOutcome {
        Adapts::checked(self, c, "upstream").await
    }

    async fn checked(&self, c: &Self::Config, id: &str) -> CheckOutcome {
        Adapts::checked(self, c, id).await
    }
}

/// The plugin an [`Integration`] and its parts are.
#[derive(Default)]
pub struct Integrated<P>(pub P);

#[async_trait]
impl<P> Plugin for Integrated<P>
where
    P: Integration + Views + Datasets + Artwork + Watching + Brokered + Assets + Requests + Arrivals + Jobs,
{
    fn manifest(&self) -> Manifest {
        let mut m = self.0.manifest();
        m.jobs.extend(owed::job(&m));
        m
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        self.0.doc_file(path)
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        self.0.ui_file(path)
    }

    async fn check(&self, id: &str) -> Result<CheckOutcome, PluginError> {
        self.0.check(id).await
    }

    /// A title that arrived, of a media type its manifest declares: the
    /// upstream has it picked up, once it answers ([`owed`]).
    async fn on_event(&self, event: PluginEvent) -> Result<(), PluginError> {
        self.0.hear(event).await
    }

    async fn library(&self, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.0.library(&P::config()?, q).await
    }

    async fn calendar(&self, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.0.calendar(&P::config()?, q).await
    }

    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.0.search(&P::config()?, q).await
    }

    async fn item(&self, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        self.0.item(&P::config()?, media_type, id).await
    }

    async fn request(&self, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.0.request(&P::config()?, item).await
    }

    async fn request_status(&self, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.0.request_status(&P::config()?, items).await
    }

    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        self.0.fill(&P::config()?, id, context).await
    }

    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        self.0.app(&P::config()?, request).await
    }

    async fn dataset(&self, id: &str) -> Result<DatasetRows, PluginError> {
        self.0.dataset(&P::config()?, id).await
    }

    async fn image(&self, reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
        self.0.image(&P::config()?, reference, size).await
    }

    async fn artwork_resolve(&self, req: ArtworkResolveRequest) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.0.artwork_resolve(&P::config()?, req).await
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        let c = P::config()?;
        match capability {
            service::DISCOVER => self.0.discover(&c, payload).await,
            service::DISCOVER_PERSONAL => self.0.discover_personal(&c, payload).await,
            service::PROGRESS => self.0.progress(&c, payload).await,
            other => self.0.capability(&c, other, payload).await,
        }
    }

    async fn run_job(&self, id: &str) -> Result<JobOutcome, PluginError> {
        if owed::is_job(&self.0.manifest(), id) {
            return self.0.tell_again().await;
        }
        self.0.run_job(&P::config()?, id).await
    }

    async fn assets(&self, media_type: &str, item_id: &str) -> Result<AssetsResponse, PluginError> {
        self.0.assets(&P::config()?, media_type, item_id).await
    }

    async fn asset(&self, asset_id: &str, range: Option<&str>) -> Result<AssetBytes, PluginError> {
        self.0.asset(&P::config()?, asset_id, range).await?.bytes().await
    }

    async fn open_viewer(&self, viewer: &str, item: &str) -> Result<crate::ViewerOpenResponse, PluginError> {
        self.0.open_viewer(&P::config()?, viewer, item).await
    }

    /// Passed on as it comes: a film needn't fit in memory.
    #[cfg(feature = "plugin")]
    async fn asset_stream(
        &self,
        asset_id: &str,
        range: Option<&str>,
    ) -> Result<crate::plugin::AssetStream, PluginError> {
        self.0.asset(&P::config()?, asset_id, range).await?.stream().await
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use super::*;

    /// An upstream with a library and nothing else, its settings `ok`.
    struct Shelf;

    impl Configured for Shelf {
        type Config = &'static str;

        fn config() -> Result<&'static str, PluginError> {
            Ok("ok")
        }
    }

    #[async_trait]
    impl Integration for Shelf {
        fn manifest(&self) -> Manifest {
            Manifest::new("shelf", "Shelf", "0.1.0")
        }

        fn doc_file(&self, _path: &str) -> Option<UiFile> {
            None
        }

        const CHECKS: &'static [&'static str] = &["count"];

        async fn check_upstream(&self, c: &&'static str) -> CheckOutcome {
            CheckOutcome::ok(*c)
        }

        async fn checked(&self, c: &&'static str, id: &str) -> CheckOutcome {
            match id {
                "count" => CheckOutcome::ok("1"),
                _ => self.check_upstream(c).await,
            }
        }
    }

    #[async_trait]
    impl Views for Shelf {
        async fn library(&self, c: &&'static str, _q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
            Ok(vec![Item { id: (*c).into(), ..Default::default() }])
        }

        async fn recent(&self, _c: &&'static str, n: usize) -> Result<Vec<ListItem>, PluginError> {
            Ok((0..=n)
                .map(|i| ListItem {
                    title: i.to_string(),
                    subtitle: None,
                    image: None,
                    link: None,
                    at: None,
                    item: None,
                })
                .collect())
        }
    }
    impl Datasets for Shelf {}
    impl Artwork for Shelf {}
    impl Watching for Shelf {}
    impl Assets for Shelf {}
    impl Requests for Shelf {}
    impl Arrivals for Shelf {}
    impl Jobs for Shelf {}

    #[async_trait]
    impl Brokered for Shelf {
        async fn capability(&self, c: &&'static str, capability: &str, _payload: Value) -> Result<Value, PluginError> {
            match capability {
                "shelf.count" => Ok(Value::from(*c)),
                _ => Err(PluginError::Unsupported),
            }
        }
    }

    /// Shelf, adapted: its library one item longer.
    struct Shelves(Shelf);

    impl Adapts for Shelves {
        type Inner = Shelf;

        fn inner(&self) -> &Shelf {
            &self.0
        }
    }

    #[async_trait]
    impl Views for Shelves {
        async fn library(&self, c: &&'static str, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
            let mut items = self.0.library(c, q).await?;
            items.push(Item { id: "more".into(), ..Default::default() });
            Ok(items)
        }
    }
    impl Datasets for Shelves {}
    impl Artwork for Shelves {}
    impl Watching for Shelves {}
    impl Brokered for Shelves {}
    impl Assets for Shelves {}
    impl Requests for Shelves {}
    impl Arrivals for Shelves {}
    impl Jobs for Shelves {}

    #[tokio::test]
    async fn each_call_is_answered_by_its_part_with_the_settings_and_the_rest_unsupported() {
        let p = Integrated(Shelf);
        assert_eq!(p.library(LibraryQuery::default()).await.unwrap()[0].id, "ok");
        assert_eq!(p.check("upstream").await.unwrap(), CheckOutcome::ok("ok"));
        assert_eq!(p.check("count").await.unwrap(), CheckOutcome::ok("1"));
        assert!(matches!(p.check("other").await, Err(PluginError::BadRequest(_))));
        assert!(matches!(p.search(SearchQuery::new("x")).await, Err(PluginError::Unsupported)));
        assert!(matches!(p.handle_capability("discover", Value::Null).await, Err(PluginError::Unsupported)));
        assert_eq!(p.handle_capability("shelf.count", Value::Null).await.unwrap(), "ok");
        assert!(matches!(p.handle_capability("other", Value::Null).await, Err(PluginError::Unsupported)));
        assert!(matches!(p.request(ItemRef::default()).await, Err(PluginError::Unsupported)));
        assert!(matches!(p.asset("a", None).await, Err(PluginError::Unsupported)));
        assert!(matches!(p.run_job("a").await, Err(PluginError::Unsupported)));
        assert_eq!(p.manifest().id, "shelf");
        let event = serde_json::json!({"id": "1", "kind": "media.available", "plugin": "x", "at": "2026-01-01T00:00:00Z", "payload": {"title": "T"}});
        assert!(p.on_event(serde_json::from_value(event).unwrap()).await.is_ok(), "picks up nothing");
    }

    #[tokio::test]
    async fn the_recent_fill_lists_what_was_added_last_and_no_other_fill_is_there() {
        let p = Integrated(Shelf);
        let FillData::List { items } = p.fill("recent", FillContext::default()).await.unwrap() else {
            panic!("a list")
        };
        assert_eq!(items.len(), RECENT);
        assert!(matches!(p.fill("other", FillContext::default()).await, Err(PluginError::BadRequest(_))));
    }

    #[tokio::test]
    async fn an_adapter_is_what_it_adapts_and_answers_with_its_own_parts() {
        let p = Integrated(Shelves(Shelf));
        assert_eq!(p.manifest().id, "shelf");
        assert_eq!(p.check("upstream").await.unwrap(), CheckOutcome::ok("ok"));
        assert_eq!(p.check("count").await.unwrap(), CheckOutcome::ok("1"));
        let ids: Vec<_> = p.library(LibraryQuery::default()).await.unwrap().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["ok", "more"]);
        assert!(matches!(p.handle_capability("shelf.count", Value::Null).await, Err(PluginError::Unsupported)));
    }
}
