//! What a viewer needs beside an item's files, asked over the contract.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::Arc;

use palantarr_sdk::{
    Manifest, NeededFile, ViewedItem, ViewerNeeds,
    runtime::{self, Plugin, PluginError},
};
use serde_json::{Value, json};

struct Player;

#[async_trait::async_trait]
impl Plugin for Player {
    fn manifest(&self) -> Manifest {
        Manifest { id: "player".into(), ..Default::default() }
    }

    async fn viewer_needs(&self, viewer: &str, item: ViewedItem) -> Result<ViewerNeeds, PluginError> {
        let path = format!("{viewer}/{}/{}", item.types.join("+"), item.files[0].filename);
        Ok(ViewerNeeds { files: vec![NeededFile { set: "parts".into(), path }] })
    }
}

struct Plain;

#[async_trait::async_trait]
impl Plugin for Plain {
    fn manifest(&self) -> Manifest {
        Manifest { id: "plain".into(), ..Default::default() }
    }
}

async fn asked(plugin: impl Plugin) -> Value {
    let at = palantarr_sdk::testing::serve(runtime::router(Arc::new(plugin))).await;
    let item = json!({ "types": ["kind:a"], "files": [{ "filename": "one.bin" }] });
    let answer = reqwest::Client::new().post(format!("{at}/v1/viewers/a%20screen/needs")).json(&item).send().await;
    answer.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn a_viewer_says_which_of_its_plugins_files_an_item_needs() {
    assert_eq!(asked(Player).await, json!({ "files": [{ "set": "parts", "path": "a screen/kind:a/one.bin" }] }));
    assert_eq!(asked(Plain).await, json!({ "files": [] }), "none, unless it says");
}
