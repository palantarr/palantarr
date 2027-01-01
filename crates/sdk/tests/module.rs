//! A plugin for devices serves its own module, by its digest and size.
#![cfg(feature = "plugin")]
#![allow(clippy::unwrap_used)]

use std::{path::PathBuf, sync::Arc};

use palantarr_sdk::{Manifest, OnDevices, runtime::Plugin, testing::TempDir};
use reqwest::{Client, StatusCode, header};

struct Shelf {
    on_devices: OnDevices,
    module: PathBuf,
}

impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest { on_devices: self.on_devices, ..Manifest::new("shelf", "Shelf", "1") }
    }

    fn module(&self) -> Option<PathBuf> {
        Some(self.module.clone())
    }
}

/// `plugin` served; where its module is.
async fn served(plugin: Shelf) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/module", listener.local_addr().unwrap());
    let router = palantarr_sdk::runtime::router(Arc::new(plugin));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

#[tokio::test]
async fn a_plugin_for_devices_serves_its_module_and_no_other_does() {
    let tmp = TempDir::new("module");
    let module = tmp.path().join("module.wasm");
    std::fs::write(&module, b"a module").unwrap();

    let url = served(Shelf { on_devices: OnDevices::Always, module: module.clone() }).await;
    let tag = palantarr_sdk::http::digest_tag(b"a module");
    assert!(tag.starts_with("\"sha256:") && tag.len() == 73, "{tag}");
    for r in [Client::new().get(&url), Client::new().head(&url)] {
        let r = r.send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::ETAG], tag.as_str());
        assert_eq!(r.headers()[header::CONTENT_LENGTH], "8");
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/wasm");
    }
    assert_eq!(reqwest::get(&url).await.unwrap().bytes().await.unwrap(), "a module");

    for (on_devices, module) in [(OnDevices::No, module), (OnDevices::Always, tmp.path().join("no.wasm"))] {
        let url = served(Shelf { on_devices, module }).await;
        assert_eq!(reqwest::get(&url).await.unwrap().status(), StatusCode::NOT_FOUND);
    }
}
