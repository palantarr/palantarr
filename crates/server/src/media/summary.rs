//! The library's summary: how many items each media type has, and the
//! values of the field it's browsed by.

use std::collections::{BTreeMap, HashSet};

use axum::{Json, extract::State};
use palantarr_sdk::{BrowseValue, BrowseValues, Field, service};

use super::{
    LibraryCount, LibrarySummary, OfTypes, Shared, Who, held, libraries, media_types_shown, visible_merged, with,
};
use crate::{
    api::AppState,
    broker::{Types, offered},
    library_page::values,
    registry::Plugin,
    users::{Can, ToBrowse},
};

/// The most values listed of a field browsed by, far past the short, settled
/// set one has: the library itself has the rest.
pub const BROWSE_VALUES: usize = 500;

/// One media type's count, as its items are gone through.
#[derive(Default)]
struct Tally {
    total: usize,
    available: usize,
    /// The id of the field it's browsed by.
    browse_by: Option<String>,
    /// That field's values, by their lowercase (a filter ignores case): each
    /// as first spelled, and how many items have it.
    values: BTreeMap<String, (String, usize)>,
}

impl Tally {
    fn add(&mut self, i: &Shared<'_>) {
        self.total += 1;
        self.available += usize::from(i.available());
        let Some(field) = &self.browse_by else { return };
        let mut had = HashSet::new();
        for v in values(i, field) {
            let key = v.to_lowercase();
            if had.insert(key.clone()) {
                self.values.entry(key).or_insert_with(|| (v.into_owned(), 0)).1 += 1;
            }
        }
    }

    fn counted(self, media_type: String) -> LibraryCount {
        let browse = self.browse_by.filter(|_| self.values.len() > 1).map(|field| {
            let mut values: Vec<BrowseValue> =
                self.values.into_values().map(|(value, total)| BrowseValue { value, total }).collect();
            // Of as many items, by value: the sort is stable.
            values.sort_by_key(|v| std::cmp::Reverse(v.total));
            let more = values.len().saturating_sub(BROWSE_VALUES);
            values.truncate(BROWSE_VALUES);
            BrowseValues { field, values, more }
        });
        LibraryCount { media_type, total: self.total, available: self.available, browse }
    }
}

/// Counts per media type, for an overview. The contract has no counting
/// call yet, so the plugins' libraries are fetched whole and counted here;
/// the browser gets the numbers only.
pub async fn library_summary(Can(user, _): Can<ToBrowse>, State(s): State<AppState>) -> Json<LibrarySummary> {
    let deadline = s.deadline();
    let plugins = with(&s, service::LIBRARY, &Types::All, &user).await;
    let who = Who { http: s.registry.http(), user: &user, grants: &s.grants };
    let (answers, mut failures) = libraries(&s, who, &plugins, deadline).await;
    let browse_by: BTreeMap<String, String> = media_types_shown(&s, &user)
        .await
        .into_iter()
        .filter_map(|(id, view)| Some((id, view.media_type.browse_by?)))
        .collect();
    // Counted after the policies: a user's counts are of what they can see.
    let mut items = visible_merged(&s, &user, deadline, &answers, &mut failures).await;
    // Only what a plugin said it offers: an item of another type is the
    // plugin's mistake, not a new media type.
    let libraries_of = |p: &Plugin, t: &str| offered(&p.manifest, service::LIBRARY, &Types::one(t), None).is_some();
    let offering: HashSet<(&str, &str)> = plugins
        .ready
        .iter()
        .flat_map(|p| p.manifest.media_types.iter().map(move |t| (p, t.id.as_str())))
        .filter(|(p, t)| libraries_of(p, t))
        .map(|(p, t)| (p.manifest.id.as_str(), t))
        .collect();
    items.retain(|i| offering.contains(&(i.plugin(), i.media_type())));
    // A server followed: its listing as last seen, available when kept here.
    let listed = crate::offline::listed(&s, &OfTypes::default().shown_to(&user)).map(|l| l.items).unwrap_or_default();
    let listed = held(listed);
    items.extend(listed.iter().map(Shared::from));
    let own_tags = Field::tag().id;
    if browse_by.values().any(|by| *by == own_tags) {
        crate::tags::fill(&s, &user, &mut items, &mut failures).await;
    }
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    let tally = |t: &str| Tally { browse_by: browse_by.get(t).cloned(), ..Tally::default() };
    // Each type a plugin asked offers a library of, counted from none.
    for (_, t) in offering.iter().filter(|(_, t)| user.types.has(t)) {
        tallies.entry((*t).to_owned()).or_insert_with(|| tally(t));
    }
    for i in &items {
        let t = i.media_type();
        tallies.entry(t.to_owned()).or_insert_with(|| tally(t)).add(i);
    }
    Json(LibrarySummary { counts: tallies.into_iter().map(|(id, t)| t.counted(id)).collect(), failures })
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::testing::item;
    use serde_json::{Value, json};

    use super::*;

    /// What's counted of items whose `kind` is each of `kinds`.
    fn browsed(kinds: Vec<Value>) -> Option<BrowseValues> {
        let mut tally = Tally { browse_by: Some("kind".into()), ..Tally::default() };
        let items = kinds.into_iter().map(|kind| item("p", "zine", "A Zine", true, json!({ "kind": kind })));
        held(items.collect()).iter().for_each(|i| tally.add(&i.into()));
        tally.counted("zine".into()).browse
    }

    fn listed(b: &BrowseValues) -> Vec<(&str, usize)> {
        b.values.iter().map(|v| (v.value.as_str(), v.total)).collect()
    }

    #[test]
    fn values_are_listed_by_how_many_items_have_each_whatever_their_case() {
        let b = browsed(vec![json!("b"), json!(["C", "a", "c"]), json!("c"), json!(null), json!(7)]).unwrap();
        assert_eq!(listed(&b), [("C", 2), ("7", 1), ("a", 1), ("b", 1)]);
        assert_eq!((b.field.as_str(), b.more), ("kind", 0));
    }

    #[test]
    fn fewer_than_two_values_split_nothing() {
        assert_eq!(browsed(vec![json!(null)]), None);
        assert_eq!(browsed(vec![json!("a"), json!("A")]), None);
    }

    #[test]
    fn the_most_common_are_listed_and_the_rest_counted() {
        let mut kinds: Vec<Value> = (0..BROWSE_VALUES + 3).map(|n| json!(format!("k{n:03}"))).collect();
        kinds.push(json!("k012"));
        let b = browsed(kinds).unwrap();
        assert_eq!((b.values.len(), b.more), (BROWSE_VALUES, 3));
        assert_eq!(listed(&b)[..2], [("k012", 2), ("k000", 1)]);
    }
}
