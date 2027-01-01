//! Shelves: the merged library cut to what its user is partway through,
//! what they've finished, or what came in lately (`shelf=` on the library
//! page). A shelf is a filter of that page, so it shows only what the page
//! would; where the user got to is what's saved here ([`crate::places`])
//! and what the plugins offering `service::PROGRESS` on their account say, each title once,
//! by the latest.

use std::collections::HashMap;

use palantarr_sdk::{Failure, FromPlugin, Item, ProgressItem, external_id, service};

use crate::{
    api::AppState,
    auth::User,
    media::{self, OfTypes, Shared, Who, held},
    places, viewers,
};

/// What a failure to read the places saved here is said of.
const SAVED: &str = "places";

/// A shelf every library has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    /// Started and not finished.
    InProgress,
    Finished,
    /// What says when it came in.
    Added,
}

impl Shelf {
    pub const NAMES: [&str; 3] = ["in_progress", "finished", "added"];

    /// The shelf `name` is, if it's one.
    pub fn named(name: &str) -> Option<Shelf> {
        match name {
            "in_progress" => Some(Shelf::InProgress),
            "finished" => Some(Shelf::Finished),
            "added" => Some(Shelf::Added),
            _ => None,
        }
    }

    /// Those of `items` on it, the latest first (undated last), then by title.
    pub fn of<'a>(self, items: Vec<Shared<'a>>, places: &Places<'_>) -> Vec<Shared<'a>> {
        let since = |i: &Shared<'a>| match self {
            Shelf::Added => i.arrived().map(Some),
            Shelf::InProgress => places.of(i).filter(|p| p.in_progress()).map(|p| p.last_at),
            Shelf::Finished => places.of(i).filter(|p| p.finished).map(|p| p.last_at),
        };
        let mut on: Vec<_> =
            items.into_iter().filter_map(|i| Some((since(&i)?, i.title().to_lowercase(), i))).collect();
        on.sort_by(|(a, x, i), (b, y, j)| {
            b.cmp(a).then_with(|| x.cmp(y)).then_with(|| (i.plugin(), i.id()).cmp(&(j.plugin(), j.id())))
        });
        on.into_iter().map(|(_, _, i)| i).collect()
    }
}

/// Places, found by the item they're in: by a plugin's own id for it, or an
/// external id they share.
#[derive(Default)]
pub struct Places<'p> {
    /// By plugin, media type and the plugin's id.
    by_item: HashMap<(&'p str, &'p str, &'p str), &'p ProgressItem>,
    /// By media type, scheme and value.
    by_ref: HashMap<(&'p str, String, String), &'p ProgressItem>,
}

/// The one of two places in a title that stands: the later; none dated,
/// one finished.
fn later<'p>(a: &'p ProgressItem, b: &'p ProgressItem) -> &'p ProgressItem {
    let rank = |p: &ProgressItem| (p.last_at, p.finished, p.in_progress());
    if rank(b) > rank(a) { b } else { a }
}

impl<'p> Places<'p> {
    pub fn new(places: &'p [FromPlugin<ProgressItem>]) -> Places<'p> {
        let mut found = Places::default();
        for FromPlugin { plugin, item: p } in places {
            let of = p.media_type.as_str();
            found.by_item.entry((plugin, of, &p.item_id)).and_modify(|had| *had = later(had, p)).or_insert(p);
            for (scheme, value) in p.external_ids.iter().filter_map(|(s, v)| external_id(s, v)) {
                found.by_ref.entry((of, scheme, value)).and_modify(|had| *had = later(had, p)).or_insert(p);
            }
        }
        found
    }

    /// The latest in `i`, whichever of its copies it's in.
    fn of(&self, i: &Shared<'_>) -> Option<&'p ProgressItem> {
        self.latest(i.media_type(), i.everywhere().into_iter(), i.external_ids())
    }

    /// The latest in the item of the media type `of` that `copies` are of (each
    /// a plugin, and its id for it), or that has one of `ids`.
    fn latest<'i>(
        &self,
        of: &'i str,
        copies: impl Iterator<Item = (&'i str, &'i str)>,
        ids: impl Iterator<Item = (&'i str, &'i str)>,
    ) -> Option<&'p ProgressItem> {
        let by_item = copies.filter_map(|(plugin, id)| self.by_item.get(&(plugin, of, id)));
        let refs = ids.filter_map(|(s, v)| external_id(s, v));
        let by_ref = refs.filter_map(|(s, v)| self.by_ref.get(&(of, s, v)));
        by_item.chain(by_ref).copied().reduce(later)
    }

    /// The latest in `i`, as its row says it: `i`'s own id and title.
    pub fn shown(&self, i: &FromPlugin<Item>) -> Option<ProgressItem> {
        let own = std::iter::once((i.plugin.as_str(), i.item.id.as_str()));
        let copies = own.chain(i.item.sources.iter().map(|s| (s.plugin.as_str(), s.item_id.as_str())));
        let ids = i.item.external_ids.iter().map(|(s, v)| (s.as_str(), v.as_str()));
        let place = self.latest(&i.item.media_type, copies, ids)?.clone();
        Some(ProgressItem { item_id: i.item.id.clone(), title: i.item.title.clone(), ..place })
    }
}

/// The latest of `user`'s places in the title that `plugin`'s `item_id` is a
/// copy of, saved in any copy of it, as a place in this one: a viewer opens
/// where they got to, whichever plugin's copy that was in. None in another
/// copy, and libraries that can't say, leave the one saved in this copy.
pub async fn place_in(
    s: &AppState,
    user: &User,
    of: (&str, &str, &str),
) -> palantarr_store::Result<Option<ProgressItem>> {
    let (plugin, media_type, item_id) = of;
    let saved = places::saved(s, user, of).await?;
    let mut others = places::all(s, user).await?;
    others.retain(|p| p.item.media_type == media_type && (p.plugin != plugin || p.item.item_id != item_id));
    if others.is_empty() {
        return Ok(saved);
    }
    let types = OfTypes::listed(&[media_type.to_owned()]).shown_to(user);
    let deadline = s.deadline();
    let plugins = media::with(s, service::LIBRARY, &types.media_types, user).await;
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let (answers, mut failures) = media::libraries(s, who, &plugins, deadline).await;
    let mut items = media::visible_merged(s, user, deadline, &answers, &mut failures).await;
    for f in &failures {
        tracing::warn!(plugin = f.plugin, error = f.error, "places: whether it has a copy of the title isn't known");
    }
    let listed = held(crate::offline::listed(s, &types).map_or_else(Vec::new, |l| l.items));
    items.extend(listed.iter().map(Shared::from));
    let title = items.iter().find(|i| i.media_type() == media_type && i.everywhere().contains(&(plugin, item_id)));
    let places = Places::new(&others);
    let elsewhere = title.and_then(|i| places.of(i)).cloned();
    let latest = match (saved, elsewhere) {
        (Some(a), Some(b)) => Some(later(&a, &b).clone()),
        (a, b) => a.or(b),
    };
    Ok(latest.map(|p| ProgressItem { item_id: item_id.to_owned(), ..p }))
}

/// `user`'s places in items of `of`, for `shelf` (none, if it isn't by
/// them): one that can't be read is said in `failures`, and the rest shown.
pub async fn places(
    s: &AppState,
    user: &User,
    shelf: Shelf,
    of: &OfTypes,
    failures: &mut Vec<Failure>,
) -> Vec<FromPlugin<ProgressItem>> {
    if shelf == Shelf::Added {
        return vec![];
    }
    let mut all = places::all(s, user).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, user = %user.id, "shelves: couldn't read the user's places");
        failures.push(Failure::new(SAVED, "where you got to couldn't be read: see the server log"));
        vec![]
    });
    let (answers, failed) = viewers::taken_up(s, user, &of.media_types).await;
    failures.extend(failed);
    let said = answers
        .iter()
        .flat_map(|(plugin, said)| said.items.iter().map(|i| FromPlugin { plugin: plugin.clone(), item: i.clone() }));
    all.extend(said);
    all
}
