//! Payloads of the capabilities plugins broker between themselves: what a
//! release and a download hand-off are. The server routes these calls
//! without reading them; offering and calling plugins share these shapes.
//!
//! | Capability | Payload | Answer |
//! |---|---|---|
//! | `indexer.search` | [`IndexerSearchRequest`] | [`IndexerSearchResponse`] |
//! | `download.submit` | [`DownloadSubmitRequest`] | the client's receipt |
//! | `download.remove` | [`DownloadRemoveRequest`] | the client's receipt |
//! | `release.score` | [`ReleaseScoreRequest`] | [`ReleaseScores`] |
//! | `queue` | [`QueueRequest`] | [`DownloadQueue`] |
//! | `history` | [`HistoryRequest`] | [`HistoryPage`] |
//! | `request.parts` | [`ItemRef`](crate::ItemRef) | [`RequestParts`] |
//! | `media.remove` | [`MediaRemoveRequest`] | [`TitleRemoved`] |
//! | `discover` | [`DiscoverRequest`] | [`Discovered`] |
//! | `progress` | [`ProgressQuery`] | [`Progress`] |
//! | `sidecar.write` | [`SidecarWriteRequest`] | [`SidecarsWritten`] |
//! | `problem.report` | [`ProblemReportRequest`] | [`ProblemHandled`] |
//! | `dashboard.tiles` | [`DashboardTilesRequest`] | [`DashboardTiles`] |
//! | `catalogue.search` | [`CatalogueSearchRequest`] | [`CatalogueResults`] |
//! | `catalogue.lookup` | [`CatalogueLookupRequest`] | [`CatalogueLookup`] |
//! | `catalogue.tagged` | [`CatalogueTaggedRequest`] | [`CatalogueResults`] |
//! | `catalogue.export` | [`CatalogueExportRequest`] | [`CatalogueExport`] |
//! | `library.import` | [`LibraryImportRequest`] | [`LibraryImportReport`] |
//! | `download.import` | [`Download`] | [`DownloadImported`] |
//! | `identify` | [`IdentifyRequest`] | [`Identified`] |
//! | `file.tags` | [`FileTagsRequest`] | [`FileTags`] |
//! | `llm` | [`LlmRequest`] | [`LlmAnswer`] |

mod catalogue;
mod dashboard;
mod download;
mod file_tags;
mod identify;
mod library;
mod llm;
mod problem;
mod release;

pub use catalogue::*;
pub use dashboard::*;
pub use download::*;
pub use file_tags::*;
pub use identify::*;
pub use library::*;
pub use llm::*;
pub use problem::*;
pub use release::*;

/// `$t` as an [`AboutTitle`] for `$capability`, by its `item_id`, `part`
/// and `plugin`.
macro_rules! about_title {
    ($t:ty, $capability:expr) => {
        impl super::AboutTitle for $t {
            const CAPABILITY: &'static str = $capability;

            fn target(&mut self) -> (&mut String, &mut Option<String>, &mut Option<String>) {
                (&mut self.item_id, &mut self.part, &mut self.plugin)
            }

            fn plugin(&self) -> Option<&str> {
                self.plugin.as_deref()
            }
        }
    };
}
use about_title;

/// Whether an ask for `asked` (none or blank: any) takes `media_type`.
pub(crate) fn asks_for(asked: Option<&str>, media_type: Option<&str>) -> bool {
    asked.map(str::trim).filter(|a| !a.is_empty()).is_none_or(|a| media_type == Some(a))
}

/// A call about one title ([`MediaRemoveRequest`], [`ProblemReportRequest`]):
/// its title, the part and the plugin it names.
pub trait AboutTitle: serde::de::DeserializeOwned {
    /// The capability, as an unreadable payload's error names it.
    const CAPABILITY: &'static str;

    /// Its `item_id`, `part` and `plugin`.
    fn target(&mut self) -> (&mut String, &mut Option<String>, &mut Option<String>);

    /// The plugin it names, if any.
    fn plugin(&self) -> Option<&str>;

    /// Whether it's for the plugin `me`: it names none, or `me`.
    fn is_for(&self, me: &str) -> bool {
        self.plugin().is_none_or(|p| p == me)
    }

    /// Read from a call's payload, trimmed (a blank part or plugin is
    /// none): it names a title.
    fn from_payload(payload: serde_json::Value) -> Result<Self, String> {
        let mut req: Self =
            serde_json::from_value(payload).map_err(|e| format!("bad {} payload: {e}", Self::CAPABILITY))?;
        let (item_id, part, plugin) = req.target();
        *item_id = item_id.trim().to_owned();
        for named in [part, plugin] {
            *named = named.take().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
        }
        if item_id.is_empty() {
            return Err("item_id is required".into());
        }
        Ok(req)
    }
}
