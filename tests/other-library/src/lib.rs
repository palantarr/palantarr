//! Another library plugin: every title in a plain list. It has its own id,
//! view and element, and none of the usual library's code, so the tests can
//! put it in that one's place and see that nothing else depended on it.

use async_trait::async_trait;
use palantarr_sdk::{
    Manifest, Section, Ui, View,
    runtime::{Plugin, UiFile},
    uses::Use,
};

pub const ID: &str = "other-library";
/// Its view's id: not the usual library's either.
pub const VIEW: &str = "titles";

pub struct OtherLibrary;

#[async_trait]
impl Plugin for OtherLibrary {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![Use::Views],
            views: vec![View {
                id: VIEW.into(),
                label: "Titles".into(),
                icon: None,
                section: Section::Main,
                order: -30,
                ui: Ui { module: "titles.js".into(), element: "x-other-library".into() },
                needs: Some("browse".into()),
                by_media_type: true,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec!["library".into()],
            }],
            ..Manifest::new(ID, "Other library", env!("CARGO_PKG_VERSION"))
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "titles.js").then(|| UiFile::module(include_str!("../ui/titles.js")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(OtherLibrary.manifest().problems(), Vec::<String>::new());
    }
}
