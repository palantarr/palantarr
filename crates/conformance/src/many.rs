//! What a plugin keeps of what it's asked: many titles, each new to it.
//! What it holds can only be counted where it runs, so whoever asks counts:
//! a test's own process (`palantarr_sdk::testing::memory`).

use futures::{StreamExt as _, TryStreamExt as _, stream};
use palantarr_sdk::{Manifest, http::encode_component, service};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{AssetsResponse, BTreeMap, Plugin, UNKNOWN, collect_images, served_image};

/// How many of a plugin's asks were answered with something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Many {
    pub asked: usize,
    pub answered: usize,
    /// The first ask of each service that wasn't, and what it said.
    pub refused: BTreeMap<String, String>,
}

/// How many titles are asked for at once.
const AT_ONCE: usize = 8;

impl Many {
    fn and(mut self, other: Many) -> Self {
        self.asked += other.asked;
        self.answered += other.answered;
        for (service, why) in other.refused {
            self.refused.entry(service).or_insert(why);
        }
        self
    }

    /// Counts `answer` to an ask of `service`.
    fn note<T>(&mut self, service: &str, answer: Result<T, String>) -> Option<T> {
        self.asked += 1;
        match answer {
            Ok(answer) => {
                self.answered += 1;
                Some(answer)
            }
            Err(why) => {
                self.refused.entry(service.to_owned()).or_insert(why);
                None
            }
        }
    }
}

/// Asks the plugin at `url` for each title of `titles`: searched for by a
/// name of its own, the first found looked up, its artwork and assets asked
/// for and one of its images read, of each of those services the plugin offers.
pub async fn many(url: &str, key: Option<&str>, titles: std::ops::Range<usize>) -> Result<Many, String> {
    let plugin = Plugin::at(url, key);
    let manifest = plugin.answer::<Manifest>(Method::GET, "/v1/manifest", None).await?;
    let manifest = manifest.ok_or("no manifest")?;
    stream::iter(titles)
        .map(|n| one(&plugin, &manifest, n))
        .buffer_unordered(AT_ONCE)
        .try_fold(Many::default(), async |done, more| Ok(done.and(more)))
        .await
}

async fn one(plugin: &Plugin<'_>, manifest: &Manifest, n: usize) -> Result<Many, String> {
    let mut done = Many::default();
    let name = format!("Made-up title {n}");
    let media_type = manifest.media_types.first().map_or(UNKNOWN, |m| m.id.as_str());
    for (search, asked, look_up) in [
        (service::SEARCH, json!({ "q": name }), service::LOOKUP),
        (service::CATALOGUE_SEARCH, json!({ "query": name }), service::CATALOGUE_LOOKUP),
        (service::INDEXER_SEARCH, json!({ "query": name }), ""),
    ] {
        let found = ask(plugin, manifest, search, asked, &mut done).await?;
        let first = found.get("items").unwrap_or(&found).get(0).cloned().unwrap_or_default();
        let id = first["id"].as_str().map_or_else(|| n.to_string(), str::to_owned);
        let of = first["media_type"].as_str().unwrap_or(media_type);
        let asked = json!({ "id": id, "item_id": id, "media_type": of });
        ask(plugin, manifest, look_up, asked, &mut done).await?;
        let item = json!({ "media_type": of, "title": name, "external_ids": first["external_ids"] });
        let item = if item["external_ids"].is_object() { item } else { json!({ "media_type": of, "title": name }) };
        ask(plugin, manifest, service::ARTWORK, json!({ "items": [item] }), &mut done).await?;
        if search == service::SEARCH && manifest.offers(service::ASSETS) {
            let held = plugin
                .answer::<AssetsResponse>(Method::GET, &format!("/v1/assets/{of}/{}", encode_component(&id)), None)
                .await;
            done.note(service::ASSETS, held);
        }
        let mut images = BTreeMap::new();
        collect_images(&first, search, &mut images);
        if let Some(image) = images.keys().next() {
            done.note("images", served_image(plugin, image).await);
        }
    }
    Ok(done)
}

/// The plugin's answer, if it offers `capability`: null for one it doesn't,
/// or an error.
async fn ask(
    plugin: &Plugin<'_>,
    manifest: &Manifest,
    capability: &str,
    asked: Value,
    done: &mut Many,
) -> Result<Value, String> {
    if !manifest.offers(capability) {
        return Ok(Value::Null);
    }
    let (status, text) = plugin.call(Method::POST, &format!("/v1/capabilities/{capability}"), Some(asked)).await?;
    let answer = if status.is_success() { serde_json::from_str(&text).ok() } else { None };
    let answer = answer.filter(|a: &Value| !a.is_null()).ok_or_else(|| format!("{status}: {text}"));
    Ok(done.note(capability, answer).unwrap_or_default())
}
