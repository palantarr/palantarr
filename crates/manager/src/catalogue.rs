//! The catalogue, through the plugins offering it.

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    BrokerRequest, BrokerResponse, CatalogueLookup, CatalogueLookupRequest, CatalogueResults, CatalogueSearchRequest,
    CatalogueTitle, Failure, FailureKind, ImageSize, Item, ItemPart, Why,
    relay::{self, Relayed},
    runtime::{ImageResponse, PluginError},
    service,
};
use serde_json::json;

use crate::served;

/// Why the plugins offering a capability gave no answer ([`heard`]).
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// Every one asked failed.
    Failed(Vec<Failure>),
    /// None could be asked: why.
    Unasked(String),
    /// None offers it: as good as not set up.
    Unoffered,
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unanswered::Failed(failures) => f.write_str(&joined(failures)),
            Unanswered::Unasked(why) => f.write_str(why),
            Unanswered::Unoffered => f.write_str("no plugin offers it"),
        }
    }
}

impl Unanswered {
    /// How the catalogue went unanswered, as identifying acts on it: none
    /// offering it, not set up; those not set up aside, all refusing
    /// palantarr's key; all limiting (or refusing) it, until the first of
    /// them said to ask again; or waiting, for anything else.
    pub(crate) fn heard(&self) -> Heard {
        let failures = match self {
            Unanswered::Failed(failures) => failures,
            Unanswered::Unoffered => return Heard::NotSetUp,
            Unanswered::Unasked(_) => return Heard::Waiting,
        };
        let kinds: Vec<&Why> = set_up(failures).map(|f| &f.why).collect();
        let limited = || kinds.iter().filter(|w| w.kind == FailureKind::Limited);
        if kinds.is_empty() {
            Heard::NotSetUp
        } else if kinds.iter().all(|w| w.kind == FailureKind::Refused) {
            Heard::Refused
        } else if kinds.iter().all(|w| matches!(w.kind, FailureKind::Refused | FailureKind::Limited)) {
            // Each said when, or not known.
            Heard::Limited(
                limited().map(|w| w.retry_after).collect::<Option<Vec<_>>>().and_then(|at| at.into_iter().min()),
            )
        } else {
            Heard::Waiting
        }
    }
}

/// How the catalogue went unanswered ([`Unanswered::heard`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// Not set up: no answer, nothing to wait for.
    NotSetUp,
    /// It refused palantarr's key: an admin sets a working one.
    Refused,
    /// It's limiting palantarr: ask again after when it said, if it did.
    Limited(Option<DateTime<Utc>>),
    /// It didn't answer: ask again next scan.
    Waiting,
}

/// Those of `failures` that are one: a plugin not set up isn't asked, so
/// it didn't fail.
pub(crate) fn set_up(failures: &[Failure]) -> impl Iterator<Item = &Failure> {
    failures.iter().filter(|f| f.why.kind != FailureKind::NotSetUp)
}

pub fn joined(failures: &[Failure]) -> String {
    failures.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// Titles called `query` from every plugin offering `catalogue.search`
/// for `media_type`; why not when none could be asked or every one asked
/// failed ([`answered`]).
pub async fn catalogue_search(media_type: &str, query: &str, limit: usize) -> Result<Vec<Item>, PluginError> {
    let found = search_titles(media_type, query, limit).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
    Ok(found.into_iter().filter_map(|t| catalogue_item(t, media_type)).collect())
}

pub(crate) async fn search_titles(
    media_type: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<CatalogueTitle>, Unanswered> {
    let asked = CatalogueSearchRequest { query: query.into(), media_type: Some(media_type.into()), limit: Some(limit) };
    let resp =
        heard(BrokerRequest::new(service::CATALOGUE_SEARCH).media_type(media_type).payload(json!(asked))).await?;
    Ok(titles_found(resp, media_type).into_iter().map(|(_, t)| t).collect())
}

/// The titles `resp`, what a `catalogue.search` for `media_type` was
/// answered, names, each with the catalogue that has it, its images as this
/// plugin's own ([`catalogue_image`] serves them).
pub fn titles_found(resp: BrokerResponse, media_type: &str) -> Vec<(String, CatalogueTitle)> {
    let mut found = vec![];
    for a in resp.answers {
        let Ok(results) = serde_json::from_value::<CatalogueResults>(a.payload) else { continue };
        found.extend(results.items.into_iter().map(|t| {
            let title = passed_on(t, service::CATALOGUE_SEARCH, Some(media_type), &a.plugin);
            (a.plugin.clone(), title)
        }));
    }
    found
}

/// Title `t` as this plugin hands it on: the images catalogue `plugin`
/// named in its answer to `capability` (for `media_type`), its own, each as
/// one of this plugin's ([`catalogue_image`]).
fn passed_on(mut t: CatalogueTitle, capability: &str, media_type: Option<&str>, plugin: &str) -> CatalogueTitle {
    let relayed = |image: &mut String| *image = Relayed::image_ref(capability, media_type, plugin, image);
    [&mut t.image, &mut t.backdrop, &mut t.logo].into_iter().flatten().for_each(relayed);
    let mut parts: Vec<&mut ItemPart> = t.parts.iter_mut().collect();
    while let Some(part) = parts.pop() {
        part.image.iter_mut().for_each(relayed);
        parts.extend(&mut part.parts);
    }
    t
}

/// `GET /v1/images/{reference}` for a catalogue's image handed on as this
/// plugin's: read from the catalogue that has it. None for any other
/// reference, or one the catalogue hasn't.
pub async fn catalogue_image(reference: &str, size: ImageSize) -> Result<Option<ImageResponse>, PluginError> {
    relay::image(reference, size, &[service::CATALOGUE_SEARCH, service::CATALOGUE_LOOKUP]).await
}

/// What the plugins offering `asked` answered: why not, in words, when none
/// could be asked or every one asked failed. None offering it is no answer,
/// not a failure.
pub(crate) async fn answered(asked: BrokerRequest) -> Result<BrokerResponse, String> {
    heard(asked).await.map_err(|e| e.to_string())
}

/// [`answered`], why not as it was heard.
async fn heard(asked: BrokerRequest) -> Result<BrokerResponse, Unanswered> {
    let host = served().map_err(|e| Unanswered::Unasked(e.to_string()))?;
    let resp = host.call_capability(&asked).await.map_err(|e| Unanswered::Unasked(e.to_string()))?;
    if resp.answers.is_empty() && !resp.failures.is_empty() {
        return Err(Unanswered::Failed(resp.failures));
    }
    Ok(resp)
}

/// A title from whichever plugin offers `catalogue.lookup` for `media_type`:
/// none when the catalogues answered without it, or none offers it, and
/// why not when none could be asked or every one asked failed (see
/// [`History::lookup_failed`](crate::History::lookup_failed)).
pub async fn catalogue_lookup(media_type: &str, id: &str) -> Result<Option<CatalogueTitle>, String> {
    let asked =
        CatalogueLookupRequest { id: Some(id.into()), media_type: Some(media_type.into()), ..Default::default() };
    match lookup(asked).await {
        Err(Unanswered::Unoffered) => Ok(None),
        looked_up => looked_up.map_err(|e| e.to_string()),
    }
}

/// The question [`lookup_ids`] asks, as a scan's
/// [`Asking`](crate::Asking) keeps its answer.
pub(crate) fn ids_question(media_type: &str, ids: &std::collections::BTreeMap<String, String>) -> String {
    format!("{media_type} ids {ids:?}")
}

/// The catalogue's `media_type` title its `ids` name, as a request's
/// lookup answers it.
pub(crate) async fn lookup_ids(
    media_type: &str,
    ids: &std::collections::BTreeMap<String, String>,
) -> Result<Option<CatalogueTitle>, Unanswered> {
    lookup(CatalogueLookupRequest {
        media_type: Some(media_type.into()),
        external_ids: ids.clone(),
        ..Default::default()
    })
    .await
}

/// The title the plugins offering `catalogue.lookup` answer `asked` with:
/// none when they answered without it, and why not when none offers it
/// ([`Unanswered::Unoffered`]), none could be asked, or every one asked
/// failed.
async fn lookup(asked: CatalogueLookupRequest) -> Result<Option<CatalogueTitle>, Unanswered> {
    let resp =
        heard(BrokerRequest::new(service::CATALOGUE_LOOKUP).media_type(asked.media_type.clone()).payload(json!(asked)))
            .await?;
    if resp.answers.is_empty() {
        return Err(Unanswered::Unoffered);
    }
    Ok(resp.answers.into_iter().find_map(|a| {
        let title = serde_json::from_value::<CatalogueLookup>(a.payload).ok()?.item?;
        Some(passed_on(title, service::CATALOGUE_LOOKUP, asked.media_type.as_deref(), &a.plugin))
    }))
}

/// A catalogue's title as an item of `media_type`, if it has an id and title.
pub fn catalogue_item(t: CatalogueTitle, media_type: &str) -> Option<Item> {
    let (id, title) = (t.id.trim().to_owned(), t.title.trim().to_owned());
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Item { id, title, media_type: media_type.into(), ..Item::from(t) })
}
