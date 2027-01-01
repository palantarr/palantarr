//! For a media server's tests: the queries they ask, and what an answer says.

use std::collections::BTreeMap;

use palantarr_sdk::{ArtworkLookup, ArtworkResolveRequest, ArtworkRole, Manifest};
use palantarr_titles::scheme;
use serde_json::Value;

/// Artwork in `roles` for the `media_type` title TMDB knows as `tmdb`.
pub fn tmdb_artwork(media_type: &str, tmdb: &str, roles: &[ArtworkRole]) -> ArtworkResolveRequest {
    ArtworkResolveRequest {
        items: vec![ArtworkLookup {
            media_type: media_type.into(),
            external_ids: BTreeMap::from([(scheme::TMDB.into(), tmdb.into())]),
            roles: roles.to_vec(),
            ..Default::default()
        }],
    }
}

/// A `discover` answer's lists: each one's id, and its titles in order.
pub fn lists(discovered: &Value) -> Vec<(String, Vec<String>)> {
    let lists = discovered["lists"].as_array().map(Vec::as_slice).unwrap_or_default();
    lists
        .iter()
        .map(|l| {
            let items = l["items"].as_array().map(Vec::as_slice).unwrap_or_default();
            let titles = items.iter().filter_map(|i| i["title"].as_str().map(str::to_owned)).collect();
            (l["id"].as_str().unwrap_or_default().to_owned(), titles)
        })
        .collect()
}

/// What the server `p` lists to discover, asked for every list: `recent`
/// alone for whoever asks, and `recommended` alone for the user whose
/// account it is, their titles held to these. Both answers.
pub async fn discovered<P>(p: &P, c: &P::Config, recent: &[&str], recommended: &[&str]) -> (Value, Value)
where
    P: palantarr_sdk::integration::Watching,
{
    let list = |id: &str, titles: &[&str]| vec![(id.to_owned(), titles.iter().map(|t| (*t).to_owned()).collect())];
    let anyones = p.discover(c, Value::Null).await.expect("a discover answer");
    assert_eq!(lists(&anyones), list("recent", recent));
    let its = p.discover_personal(c, Value::Null).await.expect("a discover.personal answer");
    assert_eq!(lists(&its), list("recommended", recommended));
    (anyones, its)
}

/// The capabilities `manifest` offers for some media types, and those types.
pub fn scoped(manifest: &Manifest) -> Vec<(&str, Vec<&str>)> {
    let scoped = manifest.offers.iter().filter(|o| !o.media_types.is_empty());
    scoped.map(|o| (o.capability.as_str(), o.media_types.iter().map(String::as_str).collect())).collect()
}

/// What the server `p` answers a corpus case's call with, with the
/// settings `c`: [`palantarr_corpus::answered`]'s, and for
/// `media.available` the libraries it rescans (`media_root` in the case's
/// input being where it sees the managers' media root).
pub async fn answered<P>(p: &P, c: &P::Config, case: &palantarr_corpus::Case) -> Value
where
    P: crate::rescan::Rescans
        + palantarr_sdk::integration::Arrivals
        + palantarr_sdk::integration::Integration
        + palantarr_sdk::integration::Views
        + palantarr_sdk::integration::Requests
        + palantarr_sdk::integration::Datasets
        + palantarr_sdk::integration::Artwork
        + palantarr_sdk::integration::Watching
        + palantarr_sdk::integration::Brokered,
{
    if case.call != palantarr_sdk::events::MEDIA_AVAILABLE {
        return palantarr_corpus::answered(p, c, case).await;
    }
    let event = palantarr_corpus::arrival(&case.input);
    palantarr_corpus::outcome(match event.arrived(&p.manifest()) {
        Some((arrived, media_type)) => p.rescan(c, case.input["media_root"].as_str(), &arrived, media_type).await,
        None => Ok(vec![]),
    })
}

/// The text of `part` of the converted title `p` lists as `id`.
pub async fn part<P>(p: &P, c: &P::Config, id: &str, part: &str) -> String
where
    P: palantarr_sdk::integration::Assets,
{
    let bytes = palantarr_sdk::testing::asset_bytes(p, c, &format!("{id}/{part}")).await;
    String::from_utf8_lossy(&bytes).into_owned()
}
