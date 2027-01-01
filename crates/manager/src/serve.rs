//! A native manager's plugin surface every one has ([`serves!`]).

/// Inside a manager's `#[async_trait] impl Plugin`, the plugin methods
/// every [`Manager`](crate::Manager) answers alike: `library`, `search`,
/// `item`, `request`, `request_status` and `calendar` from its titles, as
/// its variant has them (see the `*_with` methods of
/// [`Keeper`](crate::Keeper) and [`Manager`](crate::Manager)), its home widget
/// ([`Keeper::home`](crate::Keeper::home)) and dataset
/// ([`Keeper::rows`](crate::Keeper::rows)), the `storage` and `settings` checks and that of
/// its files being whole ([`broken::check`](crate::broken::check)), the
/// app's routes ([`Manager::answer_app`](crate::Manager::answer_app)),
/// its capabilities ([`Manager::answer`](crate::Manager::answer)), its
/// events ([`Manager::on_event_with`](crate::Manager::on_event_with)),
/// its jobs ([`Manager::job`](crate::Manager::job)), its titles' art
/// ([`art::served`](crate::art::served)) and that of the catalogue's it
/// hands on ([`catalogue_image`](crate::catalogue_image)), and its UI: the
/// module `ui/<ui>` in its folder, and the release picker.
///
/// They're written as `async_trait` writes them, being expanded after it.
#[macro_export]
macro_rules! serves {
    ($ui:literal) => {
        fn library<'life0, 'async_trait>(
            &'life0 self,
            query: $crate::__private::LibraryQuery,
        ) -> $crate::__private::Answer<'async_trait, Vec<$crate::__private::Item>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::library_with(self, &$crate::Config::now(), query).await })
        }

        fn search<'life0, 'async_trait>(
            &'life0 self,
            query: $crate::__private::SearchQuery,
        ) -> $crate::__private::Answer<'async_trait, Vec<$crate::__private::SearchResult>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::search_with(self, &$crate::Config::now(), &query).await })
        }

        fn item<'life0, 'life1, 'life2, 'async_trait>(
            &'life0 self,
            media_type: &'life1 str,
            id: &'life2 str,
        ) -> $crate::__private::Answer<'async_trait, Option<$crate::__private::Item>>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            'life2: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::item_with(self, &$crate::Config::now(), media_type, id).await })
        }

        fn request_status<'life0, 'async_trait>(
            &'life0 self,
            items: Vec<$crate::__private::ItemRef>,
        ) -> $crate::__private::Answer<'async_trait, Vec<$crate::__private::ItemStatus>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Manager::statuses_with(self, &$crate::Config::now(), items).await })
        }

        fn request<'life0, 'async_trait>(
            &'life0 self,
            item: $crate::__private::ItemRef,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::RequestOutcome>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::request_with(self, &$crate::Config::now(), item).await })
        }

        fn calendar<'life0, 'async_trait>(
            &'life0 self,
            query: $crate::__private::CalendarQuery,
        ) -> $crate::__private::Answer<'async_trait, Vec<$crate::__private::CalendarEntry>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::calendar_with(self, &$crate::Config::now(), query).await })
        }

        fn fill<'life0, 'life1, 'async_trait>(
            &'life0 self,
            id: &'life1 str,
            _context: $crate::__private::FillContext,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::FillData>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::home(self, id).await })
        }

        fn dataset<'life0, 'life1, 'async_trait>(
            &'life0 self,
            id: &'life1 str,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::DatasetRows>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Keeper::rows(self, &$crate::Config::now(), id).await })
        }

        fn check<'life0, 'life1, 'async_trait>(
            &'life0 self,
            id: &'life1 str,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::CheckOutcome>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                match id {
                    "storage" => Ok($crate::Config::<Self>::now().check().await),
                    $crate::__private::PluginCheck::SETTINGS => Ok($crate::Config::<Self>::now().known()),
                    $crate::broken::CHECK => $crate::broken::check().await,
                    _ => Err($crate::__private::PluginError::Unsupported),
                }
            })
        }

        fn app<'life0, 'async_trait>(
            &'life0 self,
            request: $crate::__private::AppRequest,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::Value>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Manager::answer_app(self, request).await })
        }

        fn handle_capability<'life0, 'life1, 'async_trait>(
            &'life0 self,
            capability: &'life1 str,
            payload: $crate::__private::Value,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::Value>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Manager::answer(self, capability, payload).await })
        }

        fn on_event<'life0, 'async_trait>(
            &'life0 self,
            event: $crate::__private::PluginEvent,
        ) -> $crate::__private::Answer<'async_trait, ()>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Manager::on_event_with(self, &$crate::Config::now(), &event).await })
        }

        fn run_job<'life0, 'life1, 'async_trait>(
            &'life0 self,
            id: &'life1 str,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::JobOutcome>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::Manager::job(self, id).await })
        }

        fn image<'life0, 'life1, 'async_trait>(
            &'life0 self,
            reference: &'life1 str,
            size: $crate::__private::ImageSize,
        ) -> $crate::__private::Answer<'async_trait, Option<$crate::__private::ImageResponse>>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                match $crate::catalogue_image(reference, size).await? {
                    Some(image) => Ok(Some(image)),
                    None => $crate::art::served(&$crate::Config::<Self>::now().library_root, reference).await,
                }
            })
        }

        fn assets<'life0, 'life1, 'life2, 'async_trait>(
            &'life0 self,
            media_type: &'life1 str,
            item_id: &'life2 str,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::AssetsResponse>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            'life2: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::assets::list(self, &$crate::Config::now(), media_type, item_id).await })
        }

        fn asset<'life0, 'life1, 'life2, 'async_trait>(
            &'life0 self,
            asset_id: &'life1 str,
            range: Option<&'life2 str>,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::AssetBytes>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            'life2: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::assets::serve(self, &$crate::Config::now(), asset_id, range).await })
        }

        #[cfg(not(target_arch = "wasm32"))]
        fn asset_stream<'life0, 'life1, 'life2, 'async_trait>(
            &'life0 self,
            asset_id: &'life1 str,
            range: Option<&'life2 str>,
        ) -> $crate::__private::Answer<'async_trait, $crate::__private::AssetStream>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            'life2: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { $crate::assets::serve_stream(self, &$crate::Config::now(), asset_id, range).await })
        }

        fn ui_file(&self, path: &str) -> Option<$crate::__private::UiFile> {
            match path {
                $ui => Some($crate::__private::UiFile::module(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/ui/",
                    $ui
                )))),
                "copies.js" => Some($crate::__private::UiFile::module($crate::copies::UI)),
                "file-tags.js" => Some($crate::__private::UiFile::module($crate::file_tags::UI)),
                "releases.js" => Some($crate::__private::UiFile::module($crate::releases::UI)),
                _ => None,
            }
        }
    };
}
