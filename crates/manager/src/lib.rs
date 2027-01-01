//! Shared parts of palantarr's native media managers (movies, TV, games):
//! their store, history, catalogue lookups, releases and events. Each takes
//! the manager's media type; nothing here knows one.

pub mod after_import;
pub mod art;
pub mod assets;
pub mod assist;
pub mod blind;
pub mod broken;
pub mod copies;
pub mod coverless;
pub mod file_tags;
pub mod hash;
pub mod indexers;
pub mod path;
pub mod releases;
pub mod remote;
pub mod retry;
pub mod seed;
pub mod subtitles;
pub mod taken;

#[cfg(feature = "testing")]
pub mod testing;

mod arrivals;
mod asking;
mod catalogue;
mod collection;
mod config;
mod declare;
mod details;
mod downloading;
mod extras;
mod fetched;
mod files;
mod graded;
mod graded_manager;
mod history;
mod holding;
mod identify;
mod import;
mod inside;
mod jobs;
mod manager;
mod missing;
mod moved;
mod quality;
mod reading;
mod record;
mod request;
mod review;
mod serve;
mod title;
mod unidentified;
#[cfg(not(target_arch = "wasm32"))]
mod unpacked;
mod weighed;
mod whose;

pub use self::{
    arrivals::{Arrival, Choice, Downloads, OnHand, names_under},
    asking::{Asking, CALLS_PER_SCAN, Identifying},
    catalogue::{catalogue_image, catalogue_item, catalogue_lookup, catalogue_search, joined, titles_found},
    collection::{Collection, Held, Keyed, dated, served, unchanged},
    config::{Config, Configured, Own},
    copies::TitleCopy,
    declare::{Declared, Needs, bar_report, manifest},
    downloading::{
        EveryQueue, announce_arrived, arrived, arrived_here, download_for, download_import, downloads, downloads_need,
        every_queue_of, finished, gone_wrong, hand_off, in_media_root, indexer_search, queue_item, queued,
        release_names, subscriptions,
    },
    extras::{Extra, Extras, extras_brought, with_extras},
    fetched::{Blocked, Fetched, Finished, Grabs},
    files::{
        Folders, Placed, Placing, another_copy, check_storage, download_path, downloaded, downloaded_one, files_in,
        holder_of, off_runtime, size_of, sized,
    },
    graded::{COMING, Graded, OWNED, Shelves, needing_search, rejudged, standing, status_field, with_status},
    graded_manager::GradedManager,
    history::{History, store_indexes},
    identify::{
        Doubt, HINTS_PER_CALL, OnDisk, READS_AS, assist_need, doubts, hints_need, identify, identify_files, probed,
    },
    import::{Importable, fetch_export},
    jobs::{
        JOB_TIMEOUT_SECS, RssSyncSummary, ScanSummary, Scanned, Scanning, WantedSearch, concluded, jobs, rss_sync,
        run_job, search_each,
    },
    manager::{Identifies, Imported, Imports, Keeper, Manager, Scans, dataset_row, problem_report, searched_again},
    missing::{MISSING, Missing, Shelved},
    moved::{Read, of_these_bytes},
    quality::{FileSeen, Judge, file_quality, file_seen, quality_need},
    reading::{Bytes, OfBytes, Reader, Reading},
    request::{Opened, Opening, Requestable, profile_asked, request_statuses},
    review::{
        Scan, Waiting, ask_person, held, review_need, scan_files, take_back, unheld, wait_for_person, weigh_import,
    },
    subtitles::with_subtitles,
    title::{ALIASES_KEPT, Described, OTHER_NAMES_SEARCHED, Title, slug, title_id, with_file},
    unidentified::{IDENTIFY_TRIES, Unidentified, identified_again, identify_kept},
    weighed::{Named, Weighed, sidecar},
    whose::{Says, Whose, any_of, ask_which, names_of, picked_among},
};

/// What the macros ([`graded_record!`], [`serves!`]) reach for.
#[doc(hidden)]
pub mod __private {
    pub use chrono::Utc;
    pub use palantarr_sdk::plugin::AssetBytes;
    #[cfg(not(target_arch = "wasm32"))]
    pub use palantarr_sdk::plugin::AssetStream;
    pub use palantarr_sdk::runtime::{ImageResponse, PluginError, UiFile};
    pub use palantarr_sdk::{
        AppRequest, AssetsResponse, CalendarEntry, CalendarQuery, CheckOutcome, DatasetRows, ExportedTitle,
        FillContext, FillData, ImageSize, Item, ItemRef, ItemStatus, JobOutcome, LibraryQuery, PluginCheck,
        PluginEvent, Release, RequestOutcome, SearchQuery, SearchResult,
    };
    pub use serde_json::Value;

    /// A plugin method's answer, as `async_trait` writes it.
    pub type Answer<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, PluginError>> + Send + 'a>>;
}
