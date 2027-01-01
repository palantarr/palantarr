//! The contract reference (`docs/developing/plugins/reference.md`), generated
//! from the types' JSON Schema, so the page can't drift from the code. Fails
//! when the page is out of date; regenerate it with
//!
//!   PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-sdk --features schema --test reference

#![cfg(feature = "schema")]
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use palantarr_sdk::*;
use schemars::{SchemaGenerator, generate::SchemaSettings};
use serde_json::{Map, Value};

/// Adds each type's schema to the generator, in order.
macro_rules! roots { ($g:ident; $($t:ty),* $(,)?) => { $( $g.subschema_for::<$t>(); )* }; }

/// Every type the contract sends or receives, plugin- or server-side.
fn definitions() -> Map<String, Value> {
    let mut g = SchemaSettings::draft2020_12().into_generator();
    plugin_types(&mut g);
    server_types(&mut g);
    capability_types(&mut g);
    event_types(&mut g);
    palantarr_sdk::reference::rename_generics(g.take_definitions(true))
}

/// A plugin's manifest and what its views, fills and checks exchange.
fn plugin_types(g: &mut SchemaGenerator) {
    roots!(
        g;
        Manifest,
        Dataset,
        DatasetRows,
        PluginReport,
        CalendarQuery,
        CalendarEntry,
        LibraryQuery,
        Item,
        SearchQuery,
        SearchResult,
        ItemRef,
        PolicyQuery,
        PolicyAnswer,
        UserList,
        Me,
        DoctorReport,
        DoctorLine,
        LivePlugin,
        HostStatus,
        CarriedIndex,
        HostInstallRequest,
        RequestFor,
        RequestOutcome,
        ItemStatus,
        AppRequest,
        FillContext,
        FillData,
        CheckOutcome,
        Registration,
        Registered,
        RegistrationRefused,
        BringForward,
        Viewer,
        ViewerVerb,
        ViewerInput,
        ViewerFit,
        Fit,
        ViewerOpen,
        ViewerOpenResponse,
        ViewedItem,
        ViewerNeeds,
        SessionRequest,
        SessionStart,
        SessionState,
        FromPlayer,
        ToPlayer,
        ProgressUpdate,
        MergeRequest,
        Merged,
        UserData,
        BringDoc,
        BroughtDoc,
        BringRecords,
        RecordsBrought,
        StorageKinds,
        StorageLink,
        StorageOpened,
        StoredFiles,
        StorageClosed,
    );
}

/// The server's merged views, its store and settings, and offers.
fn server_types(g: &mut SchemaGenerator) {
    roots!(
        g;
        MergedCalendar,
        LibraryPage,
        MergedSearch,
        MediaTypeView,
        LibrarySummary,
        StoredDoc,
        DocPage,
        DocQuery,
        QueryPage,
        Written,
        StoreConflict,
        StoreUsers,
        UserFile,
        UserFileState,
        SetFileState,
        ErrorBody,
        StoredSettings,
        SettingSource,
        OfferedCapability,
        NeededCapability,
        DispatchMode,
        LaunchRequest,
        Launch,
        KeptOffline,
        OfflineItem,
    );
}

/// What the brokered capabilities send and receive.
fn capability_types(g: &mut SchemaGenerator) {
    roots!(
        g;
        BrokerRequest,
        BrokerAnswer,
        BrokerResponse,
        IndexerSearchRequest,
        IndexerSearchResponse,
        Release,
        DownloadSubmitRequest,
        DownloadRemoveRequest,
        ReleaseScoreRequest,
        ReleaseScores,
        Download,
        DownloadQueue,
        QueueRequest,
        HistoryRequest,
        HistoryPage,
        RequestParts,
        MediaRemoveRequest,
        TitleRemoved,
        DiscoverRequest,
        Discovered,
        ProgressQuery,
        Progress,
        SidecarWriteRequest,
        SidecarsWritten,
        ProblemReportRequest,
        ProblemHandled,
        DashboardTilesRequest,
        DashboardTiles,
        CatalogueSearchRequest,
        CatalogueResults,
        CatalogueLookupRequest,
        CatalogueLookup,
        CatalogueTaggedRequest,
    );
}

/// Events, jobs, frontends, artwork, imports and identification.
fn event_types(g: &mut SchemaGenerator) {
    roots!(
        g;
        EmitEvent,
        PluginEvent,
        events::MediaAvailable,
        events::MediaRemoved,
        events::RequestUpdated,
        events::FollowAvailable,
        events::FollowTitled,
        events::ProblemUpdated,
        events::RemovalUpdated,
        events::OwnCopyFailed,
        ScheduledJob,
        JobOutcome,
        FrontendViewRef,
        FrontendWidgetRef,
        PremadeFrontend,
        AssetRole,
        MediaAsset,
        AssetParts,
        AssetsResponse,
        SidebarGroup,
        ArtworkResolveRequest,
        ArtworkMatch,
        ImageSize,
        ExpectedSigner,
        CatalogueExportRequest,
        LibraryImportRequest,
        LibraryImportReport,
        DownloadImported,
        DownloadReview,
        ReviewHeld,
        CatalogueExport,
        IdentifyRequest,
        Identified,
        IdentifyHints,
        IdentifyCase,
        FileTagsRequest,
        FileTags,
        LlmRequest,
        LlmAnswer,
    );
}

fn render() -> String {
    let header = [
        "# Contract reference\n\n",
        "Part of the [documentation](../../README.md). Every type in the plugin\n",
        "contract, generated from `crates/sdk` (`tests/reference.rs`): what the\n",
        "endpoints in [the contract](contract.md) send and receive, as JSON. A\n",
        "field that isn't required may be left out.\n\n",
        "Don't edit this page: change the types, then run\n",
        "`PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-sdk --features schema --test reference`.\n\n",
    ]
    .concat();
    palantarr_sdk::reference::page(&definitions(), &header)
}

#[test]
fn the_reference_page_matches_the_types() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/developing/plugins/reference.md");
    let want = render();
    if std::env::var_os("PALANTARR_UPDATE_REFERENCE").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        have == want,
        "docs/developing/plugins/reference.md is out of date: run\n  \
         PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-sdk --features schema --test reference"
    );
}

/// The same types as one JSON Schema document, for checking a plugin
/// written in any language.
fn schema() -> String {
    let doc = serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "The palantarr plugin contract, v1",
        "description": "Every type the endpoints in docs/developing/plugins/contract.md send and receive. Generated from crates/sdk.",
        "$defs": definitions(),
    });
    serde_json::to_string_pretty(&doc).unwrap() + "\n"
}

#[test]
fn the_published_schema_matches_the_types() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/developing/plugins/contract.schema.json");
    let want = schema();
    if std::env::var_os("PALANTARR_UPDATE_REFERENCE").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        have == want,
        "docs/developing/plugins/contract.schema.json is out of date: run\n  \
         PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-sdk --features schema --test reference"
    );
}

#[test]
fn the_schema_refers_only_to_what_it_defines() {
    let doc: Value = serde_json::from_str(&schema()).unwrap();
    let defs = doc["$defs"].as_object().unwrap();
    let text = schema();
    for r in text.split("\"$ref\": \"").skip(1) {
        let target = &r[..r.find('"').unwrap()];
        let name = target.strip_prefix("#/$defs/").unwrap_or_else(|| panic!("a ref outside $defs: {target}"));
        assert!(defs.contains_key(name), "{target} isn't defined");
    }
}
