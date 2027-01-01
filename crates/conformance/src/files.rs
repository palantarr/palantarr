//! How a plugin hands a file on: to several who read slower than it comes,
//! and who go. What it holds of it can only be counted where it runs, so
//! whoever asks counts: a test's own process
//! (`palantarr_sdk::testing::memory`).

use std::time::Duration;

use palantarr_sdk::{AssetRole, Manifest, http::encode_component, service};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{AssetsResponse, Plugin};

/// How long a part may be waited for.
const PART_WAIT: Duration = Duration::from_secs(10);
/// How long the plugin is left to read ahead of its readers.
const AHEAD: Duration = Duration::from_millis(500);

/// Those reading one of a plugin's files, each with a part of it taken and
/// no more: dropped, they're gone.
pub struct Reading {
    /// The file: its asset's id.
    pub asset: String,
    pub readers: Vec<reqwest::Response>,
}

/// Has `readers` read, from its start, a file of a title the plugin at `url`
/// finds, by a `Range` as a player does; none when it serves no files, or
/// no title it finds has one.
pub async fn read_slowly(url: &str, key: Option<&str>, readers: usize) -> Result<Option<Reading>, String> {
    let plugin = Plugin::at(url, key);
    let manifest = plugin.answer::<Manifest>(Method::GET, "/v1/manifest", None).await?.ok_or("no manifest")?;
    if !manifest.offers(service::ASSETS) {
        return Ok(None);
    }
    let Some(asset) = a_file(&plugin, &manifest).await? else { return Ok(None) };
    let path = asset.split('/').map(encode_component).collect::<Vec<_>>().join("/");
    let mut reading = Reading { asset, readers: vec![] };
    for _ in 0..readers {
        let mut r = plugin.ranged(&format!("/v1/asset/{path}"), "bytes=0-").await?;
        if !r.status().is_success() {
            return Err(format!("the file {} it listed: answered {}", reading.asset, r.status()));
        }
        let part = tokio::time::timeout(PART_WAIT, r.chunk()).await;
        let part = part.map_err(|_| format!("the file {}: nothing in {PART_WAIT:?}", reading.asset))?;
        part.map_err(|e| format!("the file {}: a broken answer: {e}", reading.asset))?;
        reading.readers.push(r);
    }
    tokio::time::sleep(AHEAD).await;
    Ok(Some(reading))
}

/// The first file, a title's own before what comes with it, of the titles
/// the plugin finds or has.
async fn a_file(plugin: &Plugin<'_>, manifest: &Manifest) -> Result<Option<String>, String> {
    for (capability, asked) in [(service::SEARCH, json!({ "q": "a" })), (service::LIBRARY, json!({}))] {
        if !manifest.offers(capability) {
            continue;
        }
        let path = format!("/v1/capabilities/{capability}");
        let Some(found) = plugin.answer::<Value>(Method::POST, &path, Some(asked)).await? else { continue };
        let found = found.get("items").unwrap_or(&found).as_array().cloned().unwrap_or_default();
        for title in found.iter().take(5) {
            let (Some(of), Some(id)) = (title["media_type"].as_str(), title["id"].as_str()) else { continue };
            let path = format!("/v1/assets/{of}/{}", encode_component(id));
            let listed = plugin.answer::<AssetsResponse>(Method::GET, &path, None).await?.unwrap_or_default().assets;
            if let Some(own) = listed.into_iter().find(|a| a.role == AssetRole::Primary) {
                return Ok(Some(own.id));
            }
        }
    }
    Ok(None)
}
