//! A UI file a plugin makes as it's asked for, served as one it has is.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::Arc;

use palantarr_sdk::{
    Manifest,
    runtime::{self, Plugin, PluginError, UiFile},
};

struct Maker;

/// A tag known without making the file.
const KNOWN: &str = "\"v1\"";

#[async_trait::async_trait]
impl Plugin for Maker {
    fn manifest(&self) -> Manifest {
        Manifest { id: "maker".into(), ..Default::default() }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        (path == "had.js").then(|| UiFile::module("had"))
    }

    async fn made_ui_file(&self, path: &str) -> Result<Option<UiFile>, PluginError> {
        match path {
            "had.js" => panic!("one it has isn't made"),
            "a/made.js" => Ok(Some(UiFile::module("made"))),
            "known.js" => Ok(Some(UiFile { tag: Some(KNOWN.into()), ..UiFile::module("known") })),
            "kept.js" => panic!("one the caller kept isn't made again"),
            "late.js" => Err(PluginError::Upstream("not here yet".into())),
            _ => Ok(None),
        }
    }

    async fn made_ui_file_tag(&self, path: &str) -> Result<Option<String>, PluginError> {
        match path {
            "known.js" | "kept.js" => Ok(Some(KNOWN.into())),
            "late.js" => Err(PluginError::Upstream("not here yet".into())),
            _ => Ok(None),
        }
    }
}

#[tokio::test]
async fn a_file_a_plugin_has_not_is_made_when_asked_for() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}/v1/ui", listener.local_addr().unwrap());
    let plugin = runtime::router(Arc::new(Maker));
    tokio::spawn(async move { axum::serve(listener, plugin).await.unwrap() });
    let http = reqwest::Client::new();
    let get = async |path: &str| http.get(format!("{at}/{path}")).send().await.unwrap();
    assert_eq!(get("had.js").await.text().await.unwrap(), "had");
    let made = get("a/made.js").await;
    let etag = made.headers()["etag"].clone();
    assert_eq!(made.text().await.unwrap(), "made");
    let again = http.get(format!("{at}/a/made.js")).header("if-none-match", etag).send().await.unwrap();
    assert_eq!(again.status(), 304);
    assert_eq!(get("known.js").await.headers()["etag"], KNOWN);
    let kept = async |tag: &str, path: &str| {
        http.get(format!("{at}/{path}")).header("if-none-match", tag).send().await.unwrap().status()
    };
    assert_eq!(kept(KNOWN, "kept.js").await, 304, "and not made to say so");
    assert_eq!(kept("\"another\"", "known.js").await, 200);
    assert!(kept(KNOWN, "late.js").await.is_server_error(), "it may no longer be had");
    assert_eq!(get("none.js").await.status(), 404);
    let late = get("late.js").await;
    assert!(late.status().is_server_error());
    assert!(late.text().await.unwrap().contains("not here yet"));
}
