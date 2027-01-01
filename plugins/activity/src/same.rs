//! One download, listed by several plugins (its client, the manager it's
//! for, another tool), told as one: by what they say of it, never its name.
//! Two are one when one names the other's row (`client` and `client_id`),
//! both name the same row, or they share one of their `external_ids`. A
//! plugin that can remove what it lists has that download itself, so two
//! such rows are two downloads whatever they share.

use std::collections::{BTreeMap, HashMap};

use palantarr_sdk::Download;

use crate::model::MergedQueueItem;

/// A row by who lists it and its id there.
type Row = (String, String);

fn row(of: &MergedQueueItem) -> Row {
    (of.plugin.clone(), of.item.id.clone())
}

/// The other plugin's row `of` says it is, if it says; one a plugin has
/// itself is no other's.
fn names(of: &MergedQueueItem) -> Option<Row> {
    if of.item.removable {
        return None;
    }
    let named = (of.item.client.clone()?, of.item.client_id.clone()?);
    (named != row(of)).then_some(named)
}

/// `items`, each download once, in the order they came.
pub fn once_each(items: Vec<MergedQueueItem>) -> Vec<MergedQueueItem> {
    let named: HashMap<Row, Row> = items.iter().filter_map(|i| Some((row(i), names(i)?))).collect();
    let mut groups: BTreeMap<usize, Vec<MergedQueueItem>> = BTreeMap::new();
    let mut at: HashMap<Row, usize> = HashMap::new();
    for item in items {
        let next = at.len();
        let group = *at.entry(end(&named, row(&item))).or_insert(next);
        groups.entry(group).or_default().push(item);
    }
    joined(groups.into_values().collect()).into_iter().map(one).collect()
}

/// The row that `from` leads to, each naming the next. Of some that lead
/// round to each other, the least.
fn end(named: &HashMap<Row, Row>, from: Row) -> Row {
    let mut path = vec![from];
    while let Some(next) = path.last().and_then(|last| named.get(last)) {
        if let Some(round) = path.iter().position(|r| r == next) {
            return path.drain(round..).min().expect("the row found is in it");
        }
        path.push(next.clone());
    }
    path.pop().expect("starts with one")
}

fn removable(group: &[MergedQueueItem]) -> bool {
    group.iter().any(|i| i.item.removable)
}

fn share(a: &[MergedQueueItem], b: &[MergedQueueItem]) -> bool {
    let ids = |of: &[MergedQueueItem]| of.iter().flat_map(|i| i.item.external_ids.clone()).collect::<Vec<_>>();
    let theirs = ids(b);
    ids(a).iter().any(|id| theirs.contains(id))
}

/// `groups`, those sharing an external id made one: with the one that can be
/// removed, else with each other. One that shares with several that can be
/// removed isn't known to be either.
fn joined(groups: Vec<Vec<MergedQueueItem>>) -> Vec<Vec<MergedQueueItem>> {
    let held: Vec<usize> = (0..groups.len()).filter(|i| removable(&groups[*i])).collect();
    let mut into: Vec<usize> = (0..groups.len()).collect();
    for i in 0..groups.len() {
        if held.contains(&i) {
            continue;
        }
        let with: Vec<usize> = held.iter().copied().filter(|h| share(&groups[i], &groups[*h])).collect();
        into[i] = match with[..] {
            [one] => one,
            [] => (0..i).find(|j| into[*j] == *j && !held.contains(j) && share(&groups[i], &groups[*j])).unwrap_or(i),
            _ => i,
        };
    }
    let mut out: BTreeMap<usize, Vec<MergedQueueItem>> = BTreeMap::new();
    for (group, to) in groups.into_iter().zip(into) {
        out.entry(to).or_default().extend(group);
    }
    out.into_values().collect()
}

/// The rows of one download as one: the row of the plugin that has it (it
/// can remove it, or another names it), titled, and said what it's for, by
/// the plugin it's for (one no other names). Its client is done with it once
/// it's fetched: from then on, how it's going in is the other's to say.
fn one(mut rows: Vec<MergedQueueItem>) -> MergedQueueItem {
    let named: Vec<Row> = rows.iter().filter_map(names).collect();
    let at = rows
        .iter()
        .position(|r| r.item.removable)
        .or_else(|| rows.iter().position(|r| named.contains(&row(r))))
        .unwrap_or(0);
    let mut has = rows.remove(at);
    let Some(teller) = rows.iter().find(|r| !named.contains(&row(r))).or(rows.first()) else {
        return has;
    };
    let tells: Vec<&Download> = rows.iter().filter(|r| r.plugin == teller.plugin).map(|r| &r.item).collect();
    // Named by no one, the first is as good as any: it keeps its own title.
    if has.item.removable || named.contains(&row(&has)) {
        let mut titles: Vec<&str> = vec![];
        for d in &tells {
            if !d.title.is_empty() && !titles.contains(&d.title.as_str()) {
                titles.push(&d.title);
            }
        }
        if !titles.is_empty() {
            has.item.title = titles.join(", ");
        }
        has.item.media_type = teller.item.media_type.clone().or(has.item.media_type);
        has.item.item_id = teller.item.item_id.clone().or(has.item.item_id);
    }
    let going_in =
        |d: &&&Download| has.item.status == "completed" && matches!(d.status.as_str(), "importing" | "failed");
    if let Some(d) = tells.iter().find(going_in) {
        has.item.status.clone_from(&d.status);
        has.item.error.clone_from(&d.error);
    }
    if has.item.note.is_none() {
        has.item.note = tells.iter().find_map(|d| d.note.clone());
    }
    for other in rows {
        if other.plugin != has.plugin && !has.listed_by.contains(&other.plugin) {
            has.listed_by.push(other.plugin);
        }
    }
    has
}
