//! The server API reference (`docs/developing/palantarr/server-api.md`),
//! generated from the types' JSON Schema like the contract's. Fails when the
//! page is out of date; regenerate it with
//!
//!   PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test reference

#![cfg(feature = "schema")]

use std::path::PathBuf;

use palantarr_api::{
    my_data::{BringLine, MyData, MyDataUpload},
    own_storage::{BringCopy, ChangeStorage, KeptCopies, LinkStorage, OwnStorages, StorageTrouble},
    *,
};
use schemars::generate::SchemaSettings;

#[test]
fn the_server_api_page_matches_the_types() {
    let mut g = SchemaSettings::draft2020_12().into_generator();
    macro_rules! roots { ($($t:ty),* $(,)?) => { $( g.subschema_for::<$t>(); )* }; }
    roots!(
        BrandingView,
        BrandingUpdate,
        CustomFrontend,
        CustomFrontendUpdate,
        GroupFrontendLock,
        MediaAddressView,
        MediaAddressUpdate,
        FollowedServer,
        FrontendBootstrap,
        JobsOverview,
        JobRunDetails,
        ProviderPref,
        ProviderView,
        PluginSwitch,
        BrokerGrantsView,
        ReplacedPlugins,
        SidebarGroupView,
        KeptItems,
        RequestedItems,
        NeedsServer,
        SyncChanges,
        SyncedSettings,
        SyncStatus,
        DeviceModules,
        SyncWrite,
        UserTags,
        TaggedItem,
        OpenSession,
        SessionOpened,
        MyData,
        MyDataUpload,
        BringLine,
        OwnStorages,
        LinkStorage,
        ChangeStorage,
        KeptCopies,
        BringCopy,
        StorageTrouble,
    );
    let defs = palantarr_sdk::reference::rename_generics(g.take_definitions(true));
    let header = [
        "# Server API reference\n\n",
        "Part of the [documentation](../../README.md). What the server sends its own\n",
        "UI and takes from it, beside the plugin contract: branding, frontends,\n",
        "jobs, providers and broker grants. Plugins never see these (their\n",
        "types are in the [contract reference](../plugins/reference.md)), so an\n",
        "admin screen can change without a contract version. Generated from\n",
        "`crates/api` (`tests/reference.rs`); a field that isn't required may be\n",
        "left out. A write with a field the server doesn't know is refused (422),\n",
        "naming it.\n\n",
        "Don't edit this page: change the types, then run\n",
        "`PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test reference`.\n\n",
    ]
    .concat();
    let page = palantarr_sdk::reference::page(&defs, &header);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/developing/palantarr/server-api.md");
    if std::env::var_os("PALANTARR_UPDATE_REFERENCE").is_some() {
        std::fs::write(&path, &page).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        on_disk == page,
        "docs/developing/palantarr/server-api.md is out of date: run\n  \
         PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-api --features schema --test reference"
    );
}
