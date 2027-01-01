//! The merged views' routes: media types and search.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_sdk::{Item, MergedSearch, SearchQuery, SearchResult, service};
use serde::Deserialize;

use super::{
    FromPlugin, MediaTypeView, Shared, Who, comma_separated, fan_out, held, item_for_policy, media_types,
    visible_unmerged, with,
};
use crate::{
    accounts::Accounts,
    api::{AppState, error},
    auth::User,
    broker::Types,
    library_page::Needle,
    users::{Can, ToBrowse},
};

/// The media types a merged view is of (`media_types=a,b`; none: all).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct OfTypes {
    #[serde(default, deserialize_with = "listed_types")]
    pub media_types: Types,
}

impl OfTypes {
    /// The view of `media_types` (none: all).
    pub fn listed(media_types: &[String]) -> Self {
        OfTypes { media_types: Types::listed(media_types) }
    }

    /// The view as `user` is shown it: of their media types alone.
    pub fn shown_to(&self, user: &User) -> Self {
        OfTypes { media_types: self.media_types.within(&user.types) }
    }

    /// Whether `media_type` is in the view.
    pub fn has(&self, media_type: &str) -> bool {
        self.media_types.has(media_type)
    }
}

/// A query's `media_types=a,b`, as [`Types`]: none listed, all.
fn listed_types<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Types, D::Error> {
    Ok(Types::listed(&comma_separated(d)?))
}

/// What a merged search is for: `q`, in the media types asked (none: all).
#[derive(Debug, Deserialize)]
pub struct SearchParams {
    #[serde(default)]
    q: String,
    #[serde(flatten)]
    of: OfTypes,
}

/// The media types offered here, and the listing's of a server followed
/// (see `offline`).
pub async fn list_media_types(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Json<Vec<MediaTypeView>> {
    Json(media_types_shown(&s, &user).await.into_values().collect())
}

/// [`list_media_types`], by id.
pub(super) async fn media_types_shown(s: &AppState, user: &User) -> BTreeMap<String, MediaTypeView> {
    let mut views = media_types(s, user).await;
    crate::offline::add_media_types(s, &mut views);
    views.retain(|id, _| user.types.has(id));
    views
}

/// Every search-capable plugin's results, of the media types asked, each
/// plugin's in its own order, plugins in id order. A plugin is asked for
/// the one type when one is asked, and for any otherwise.
pub async fn search(Can(user, _): Can<ToBrowse>, State(s): State<AppState>, Query(p): Query<SearchParams>) -> Response {
    let of = p.of.shown_to(&user);
    let q = SearchQuery {
        q: p.q.trim().to_owned(),
        media_type: match &of.media_types {
            Types::Any(types) if types.len() == 1 => Some(types[0].clone()),
            _ => None,
        },
    };
    if q.q.is_empty() {
        return error(StatusCode::BAD_REQUEST, "nothing to search for");
    }
    let deadline = s.deadline();
    let plugins = with(&s, service::SEARCH, &of.media_types, &user).await;
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let here =
        fan_out(&plugins, deadline, |p| s.breaker.call::<Vec<SearchResult>, _>(who, p, service::SEARCH, &q, deadline));
    let theirs = crate::followed::search(&s, &user, &of, &q.q, followed_found(&s, &of, &q.q));
    let ((mut answers, mut failures), (theirs, unsearched)) = tokio::join!(here, theirs);
    let accounts = Accounts::read(&s, &user).await;
    for (plugin, results) in &mut answers {
        let Some(p) = plugins.ready.iter().find(|p| p.manifest.id == *plugin) else { continue };
        let withheld = accounts.withheld(&p.manifest);
        results.iter_mut().for_each(|r| withheld.strip(&mut r.item));
    }
    let results: Vec<FromPlugin<SearchResult>> = answers
        .into_iter()
        .flat_map(|(plugin, results)| results.into_iter().map(move |item| FromPlugin { plugin: plugin.clone(), item }))
        .filter(|r| of.has(&r.item.item.media_type))
        .collect();
    let mut results = visible_unmerged(
        &s,
        &user,
        deadline,
        results,
        &mut failures,
        |r| (r.plugin.as_str(), r.item.item.media_type.as_str(), &r.item.item.external_ids),
        |r| item_for_policy(&FromPlugin { plugin: r.plugin.clone(), item: &r.item.item }),
    )
    .await;
    results.extend(theirs);
    failures.extend(unsearched);
    // Enrich search results' images through the artwork proxy/resolver.
    let mut wrapped: Vec<FromPlugin<Item>> =
        results.iter().map(|r| FromPlugin { plugin: r.plugin.clone(), item: r.item.item.clone() }).collect();
    failures.extend(crate::artwork::enrich_items(&s, &user, deadline, &mut wrapped).await);
    for (r, enriched) in results.iter_mut().zip(wrapped) {
        r.item.item.image = enriched.item.image;
        r.item.item.artwork = enriched.item.artwork;
        r.item.item.parts = enriched.item.parts;
    }
    Json(MergedSearch { results, failures }).into_response()
}

/// A server followed: its listing's items, as last seen, that `q` finds as
/// the library's search does (available when kept here; see `offline`).
fn followed_found(s: &AppState, of: &OfTypes, q: &str) -> Vec<FromPlugin<SearchResult>> {
    let Some(listed) = crate::offline::listed(s, of) else { return vec![] };
    let needle = Needle::new(q, &listed.fields);
    let items = held(listed.items);
    let found = items.iter().map(Shared::from).filter(|i| needle.finds(i)).map(|i| i.whole());
    found.map(|i| FromPlugin { plugin: i.plugin, item: SearchResult { item: i.item, in_library: true } }).collect()
}
