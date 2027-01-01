//! The registry index a server's build carries, given to its plugins
//! (`GET /api/v1/host/index`): one hosted as a component has no files to
//! read it from.

// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

mod common;

use palantarr_sdk::{CarriedIndex, Manifest, runtime};
use palantarr_server::api::AppState;
use palantarr_store::Store;

async fn shelf(s: &common::Server) -> runtime::Served {
    let bound = runtime::bind().await.unwrap();
    let served = bound.serve(common::Fixed(Manifest::new("shelf", "Shelf", "1.0.0")), &s.plugins, None);
    served.host.register().await.unwrap();
    served
}

#[tokio::test]
async fn a_plugin_reads_the_index_the_servers_build_carries_and_which_build_it_is() {
    let carried = CarriedIndex { version: "1.2.0".into(), index: "version: 1\nplugins: []\n".into() };
    let store = Store::in_memory().await.unwrap();
    let state = AppState::new(palantarr_server::registry::Registry::new(), store, None, false);
    let s = common::Server::serve(state.with_carried_index(carried.clone())).await;
    let shelf = shelf(&s).await;
    assert_eq!(shelf.host.carried_index().await.unwrap(), Some(carried));

    let asked = |base: &str| reqwest::get(format!("{base}/api/v1/host/index"));
    assert_eq!(asked(&s.plugins).await.unwrap().status(), 401, "a plugin's key is asked for");
    assert_eq!(asked(&s.ui).await.unwrap().status(), 404, "and it's on the plugins' port alone");
}

#[tokio::test]
async fn a_build_that_carries_none_says_so() {
    let s = common::Server::start(None, false).await;
    let shelf = shelf(&s).await;
    assert_eq!(shelf.host.carried_index().await.unwrap(), None);
}
