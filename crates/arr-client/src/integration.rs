//! An *arr as a plugin: its own views, requests, datasets and artwork, and
//! the checks and brokered capabilities every *arr answers alike.

use std::ops::Deref;

use async_trait::async_trait;
use palantarr_sdk::{
    AppRequest, ArtworkMatch, ArtworkResolveRequest, CalendarEntry, CalendarQuery, CheckOutcome, DatasetRows,
    FillContext, FillData, ImageSize, Item, ItemRef, ItemStatus, LibraryQuery, ListItem, RequestOutcome, SearchQuery,
    SearchResult,
    integration::{Adapts, Artwork, Brokered, Datasets, Requests, Views},
    runtime::{ImageResponse, PluginError},
};
use serde_json::Value;

use crate::brokered::{self, Arr};

/// The *arr `A` as an integration: its parts, its `health` check and the
/// brokered capabilities [`brokered::answer`] answers.
#[derive(Clone, Default)]
pub struct Managed<A>(pub A);

impl<A> Deref for Managed<A> {
    type Target = A;

    fn deref(&self) -> &A {
        &self.0
    }
}

#[async_trait]
impl<A: Arr> Adapts for Managed<A> {
    type Inner = A;

    fn inner(&self) -> &A {
        &self.0
    }

    const CHECKS: &'static [&'static str] = brokered::CHECKS;

    async fn checked(&self, c: &A::Config, id: &str) -> CheckOutcome {
        brokered::checked(&self.0, c, id).await
    }
}

#[async_trait]
impl<A: Arr> Views for Managed<A> {
    async fn library(&self, c: &A::Config, q: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        self.0.library(c, q).await
    }

    async fn calendar(&self, c: &A::Config, q: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        self.0.calendar(c, q).await
    }

    async fn search(&self, c: &A::Config, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        self.0.search(c, q).await
    }

    async fn item(&self, c: &A::Config, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        self.0.item(c, media_type, id).await
    }

    async fn recent(&self, c: &A::Config, n: usize) -> Result<Vec<ListItem>, PluginError> {
        self.0.recent(c, n).await
    }

    async fn fill(&self, c: &A::Config, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        self.0.fill(c, id, context).await
    }

    async fn app(&self, c: &A::Config, request: AppRequest) -> Result<Value, PluginError> {
        self.0.app(c, request).await
    }

    /// Its media covers, if it has variants ([`Arr::variant`]): otherwise
    /// its own images.
    async fn image(
        &self,
        c: &A::Config,
        reference: &str,
        size: ImageSize,
    ) -> Result<Option<ImageResponse>, PluginError> {
        match A::variant(c) {
            Some(variant) => self.0.client(c).media_cover(reference, size, variant).await,
            None => self.0.image(c, reference, size).await,
        }
    }
}

#[async_trait]
impl<A: Arr> Requests for Managed<A> {
    async fn request(&self, c: &A::Config, item: ItemRef) -> Result<RequestOutcome, PluginError> {
        self.0.request(c, item).await
    }

    async fn request_status(&self, c: &A::Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        self.0.request_status(c, items).await
    }
}

#[async_trait]
impl<A: Arr> Datasets for Managed<A> {
    async fn dataset(&self, c: &A::Config, id: &str) -> Result<DatasetRows, PluginError> {
        self.0.dataset(c, id).await
    }
}

#[async_trait]
impl<A: Arr> Artwork for Managed<A> {
    async fn artwork_resolve(
        &self,
        c: &A::Config,
        req: ArtworkResolveRequest,
    ) -> Result<Vec<ArtworkMatch>, PluginError> {
        self.0.artwork_resolve(c, req).await
    }
}

#[async_trait]
impl<A: Arr> Brokered for Managed<A> {
    async fn capability(&self, c: &A::Config, capability: &str, payload: Value) -> Result<Value, PluginError> {
        brokered::answer(&self.0, c, capability, payload).await
    }
}

palantarr_sdk::lacks!(impl[A: Arr] Managed<A>: Watching, Assets, Arrivals, Jobs);
