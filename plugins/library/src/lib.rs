//! Library: what the plugins' libraries hold. A default plugin: the Library
//! view (every media type, and each one's library as covers, a
//! list or a table, filtered, sorted and grouped by its fields), and Home's tiles
//! with each media type's size and what the user is partway through.

use async_trait::async_trait;
use palantarr_sdk::{
    Doc, Fill, FillContent, FillContext, FillData, FrontendViewRef, Manifest, PremadeFrontend, Section, StatItem, Tone,
    Ui, View, WidgetParam, WidgetSize,
    runtime::{Host, Plugin, PluginError, UiFile, host},
    service,
};

pub const ID: &str = "library";

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M4 4h4v16H4zM10 4h4v16h-4z'/%3E%3Cpath d='m16 5 3.5-1 3 15.5-3.5 1z'/%3E%3C/svg%3E";

fn the_host() -> Result<Host, PluginError> {
    host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

/// The library plugin.
#[derive(Clone)]
pub struct Library;

#[async_trait]
impl Plugin for Library {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            on_devices: palantarr_sdk::OnDevices::Always,
            name: "Library".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: "library".into(),
                label: "Library".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: -30,
                ui: Ui { module: "library.js".into(), element: "palantarr-library".into() },
                needs: Some("browse".into()),
                by_media_type: true,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec!["library".into()],
            }],
            fills: vec![
                Fill {
                    id: "sizes".into(),
                    slot: "home.widget".into(),
                    label: "Library sizes".into(),
                    order: -10,
                    content: FillContent::Stats,
                    needs: Some("browse".into()),
                    size: Some(WidgetSize::new(6, 2).min(3, 2)),
                    parameters: vec![
                        WidgetParam::text("media_type", "Media type filter")
                            .describe("Optional media type id (e.g. movie, book). Leave blank for all."),
                    ],
                    uses_time_range: false,
                    ..Default::default()
                },
                Fill {
                    id: "continue".into(),
                    slot: "home.widget".into(),
                    label: "Continue".into(),
                    order: -20,
                    content: FillContent::Component {
                        ui: Ui { module: "continue.js".into(), element: "palantarr-library-continue".into() },
                    },
                    needs: Some("browse".into()),
                    size: Some(WidgetSize::new(12, 5).min(4, 4)),
                    parameters: vec![
                        WidgetParam::text("media_type", "Media type filter")
                            .describe("Optional media type id (e.g. movie, book). Leave blank for all."),
                    ],
                    ..Default::default()
                },
            ],
            frontends: vec![PremadeFrontend {
                id: "tv".into(),
                name: "TV".into(),
                description: Some(
                    "The library and search in large type, for a screen across the room and a remote or a pad.".into(),
                ),
                default_slug: "tv".into(),
                views: vec![FrontendViewRef { plugin: ID.into(), view: "library".into() }],
                allow_search: true,
                hide_sidebar: true,
                large: true,
                ..Default::default()
            }],
            docs: vec![
                Doc::operating(
                    "Library",
                    "Browse, filter, sort and group your media collections as covers, a list or a table.",
                ),
                Doc::administering(
                    "Library",
                    "Combined and per-type library views with filtering, sorting and grouping.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        if id != "sizes" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let h = the_host()?;
        let media_filter = context.param("media_type").map(str::to_ascii_lowercase);
        let (types, summary) =
            futures::try_join!(h.media_types(), h.library_summary()).map_err(PluginError::upstream)?;
        let items = types
            .into_iter()
            .filter(|t| t.services.iter().any(|s| s == service::LIBRARY))
            .filter(|t| media_filter.as_deref().is_none_or(|want| t.media_type.id.eq_ignore_ascii_case(want)))
            .map(|t| {
                let count = summary.counts.iter().find(|c| c.media_type == t.media_type.id);
                // A plugin offering it didn't answer: its count is short.
                let short = summary.failures.iter().any(|f| t.plugins.contains(&f.plugin));
                StatItem {
                    label: t.media_type.name.clone(),
                    value: count.map_or(0, |c| c.total).to_string(),
                    caption: short.then(|| "not every plugin answered".into()),
                    tone: short.then_some(Tone::Warn),
                    link: Some(format!("#view?plugin={ID}&id=library&type={}", t.media_type.id)),
                    icon: t.media_type.icon.clone(),
                }
            })
            .collect();
        Ok(FillData::Stats { items })
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "library.js" => Some(UiFile::module(include_str!("../ui/library.js"))),
            "shelves.js" => Some(UiFile::module(include_str!("../ui/shelves.js"))),
            "continue.js" => Some(UiFile::module(include_str!("../ui/continue.js"))),
            "items.js" => Some(UiFile::module(include_str!("../ui/items.js"))),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Library, Library);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(Library.manifest().problems(), Vec::<String>::new());
    }

    #[test]
    fn its_screens_and_the_modules_they_import_are_served() {
        for module in ["library.js", "continue.js", "shelves.js", "items.js"] {
            assert!(Library.ui_file(module).is_some(), "{module}");
        }
    }

    #[test]
    fn it_offers_a_tv_frontend_of_its_library_in_large_type() {
        let m = Library.manifest();
        let tv = m.frontends.iter().find(|f| f.id == "tv").expect("a TV frontend");
        assert!(tv.large && tv.hide_sidebar && tv.allow_search, "{tv:?}");
        assert_eq!(tv.views, vec![FrontendViewRef { plugin: ID.into(), view: "library".into() }]);
    }
}
