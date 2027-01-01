//! Search: finds things to add across every plugin that can search. A
//! default plugin: the Search view, whose rows carry other
//! plugins' actions (the `item.row_action` slot, through the host). It has
//! no sidebar entry: it's the app's search results, which the search box's
//! "View all results" opens.

use async_trait::async_trait;
use palantarr_sdk::{
    Doc, Manifest, Section, Ui, View,
    runtime::{Plugin, UiFile},
};

pub const ID: &str = "search";

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Ccircle cx='11' cy='11' r='7'/%3E%3Cpath d='m20 20-3.5-3.5'/%3E%3C/svg%3E";

/// The search plugin.
#[derive(Clone)]
pub struct Search;

#[async_trait]
impl Plugin for Search {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            on_devices: palantarr_sdk::OnDevices::Always,
            name: "Search".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: "search".into(),
                label: "Search".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: -10,
                ui: Ui { module: "search.js".into(), element: "palantarr-search".into() },
                needs: Some("browse".into()),
                by_media_type: false,
                unlisted: true,
                search_results: true,
                plugins_page: false,
                reads: vec!["search".into()],
            }],
            docs: vec![
                Doc::operating("Search", "Find titles and jump to pages with quick search and full results."),
                Doc::administering("Search", "Search across every search-capable plugin."),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "search.js" => Some(UiFile::module(include_str!("../ui/search.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Search, Search);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(Search.manifest().problems(), Vec::<String>::new());
    }
}
