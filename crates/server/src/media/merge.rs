//! Merging what the plugins answer: media types by id, items by
//! `external_ids`, and what the policies let a user see of them.

use std::{
    borrow::Borrow,
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use palantarr_sdk::{Field, Item, MediaType, PolicyItem};

use super::{
    Deadline, Failure, FromPlugin, MediaTypeView,
    held::HeldLibrary,
    shared::{CopyOf, Shared},
};
use crate::{
    accounts::Accounts,
    api::AppState,
    auth::User,
    broker::{Types, offered},
    policy::{Judged, Policies},
    registry::Plugin,
};

/// One plugin's copy of something, as `external_ids` link it: its plugin,
/// media type and ids.
pub type Copy<'a> = (&'a str, &'a str, &'a BTreeMap<String, String>);

/// Every media type the live plugins offer, merged by id. Plugins are taken
/// in id order: the first with a name, an icon or a field id wins it, and
/// fields from later plugins are added after (see [`merge_fields`]); it's
/// browsed by the field most of them name ([`Named`]). A
/// type's services are those
/// a plugin serves for it (as `broker::serving` picks: offering it for the
/// type, set up, and switched on). Without the fields that are another
/// user's (`accounts`).
pub async fn media_types(s: &AppState, user: &User) -> BTreeMap<String, MediaTypeView> {
    let accounts = Accounts::read(s, user).await;
    let live = s.registry.live();
    let on = switched_on(s, &live).await;
    let mut by_id: BTreeMap<String, MediaTypeView> = BTreeMap::new();
    let mut named: BTreeMap<String, Named> = BTreeMap::new();
    for p in live {
        for mt in &p.manifest.media_types {
            let view = by_id.entry(mt.id.clone()).or_insert_with(|| MediaTypeView {
                media_type: MediaType::new(&mt.id, &mt.name),
                plugins: vec![],
                services: vec![],
            });
            if view.media_type.icon.is_none() {
                view.media_type.icon = mt.icon.clone();
            }
            let shown: Vec<Field> = mt.fields.iter().filter(|f| accounts.shows(&p.manifest.id, f)).cloned().collect();
            if let Some(by) = mt.browse_by.as_ref().filter(|by| shown.iter().any(|f| f.id == **by)) {
                named.entry(mt.id.clone()).or_default().by(by);
            }
            merge_fields(&mut view.media_type.fields, &shown);
            for v in &mt.variants {
                if !view.media_type.variants.iter().any(|g| g.id == v.id) {
                    view.media_type.variants.push(v.clone());
                }
            }
            view.plugins.push(p.manifest.id.clone());
            if p.unconfigured().is_some() {
                continue;
            }
            let of_type = Types::one(&mt.id);
            for o in &p.manifest.offers {
                let serves = on.get(&o.capability).is_some_and(|ids| ids.contains(&p.manifest.id))
                    && offered(&p.manifest, &o.capability, &of_type, None).is_some();
                if serves && !view.services.contains(&o.capability) {
                    view.services.push(o.capability.clone());
                }
            }
        }
    }
    for (id, named) in named {
        if let Some(view) = by_id.get_mut(&id) {
            view.media_type.browse_by = named.most();
        }
    }
    by_id
}

/// The fields a media type's plugins would have it browsed by, those shown
/// to the user, each with how many name it, as first named.
#[derive(Default)]
struct Named(Vec<(String, usize)>);

impl Named {
    fn by(&mut self, field: &str) {
        match self.0.iter_mut().find(|(f, _)| f == field) {
            Some((_, plugins)) => *plugins += 1,
            None => self.0.push((field.to_owned(), 1)),
        }
    }

    /// The one most name; of as many, the first named.
    fn most(self) -> Option<String> {
        self.0.into_iter().rev().max_by_key(|(_, plugins)| *plugins).map(|(field, _)| field)
    }
}

/// Each service the `live` plugins offer, with those the admin hasn't
/// switched off for it: none, while its order can't be read.
async fn switched_on(s: &AppState, live: &[Arc<Plugin>]) -> HashMap<String, Vec<String>> {
    let mut on = HashMap::new();
    for p in live {
        for o in &p.manifest.offers {
            if on.contains_key(&o.capability) {
                continue;
            }
            let ids = crate::broker::switched_on(s, &[], &o.capability, &Types::All, None)
                .await
                .map(|ps| ps.iter().map(|p| p.manifest.id.clone()).collect())
                .unwrap_or_default(); // told: by broker::switched_on
            on.insert(o.capability.clone(), ids);
        }
    }
    on
}

/// `from`'s fields added to `into`'s: one already there is kept as it is
/// (`palantarr_sdk::field_conflicts` reports a difference), but for the
/// options it lacks, and its options' missing labels and icons.
pub fn merge_fields(into: &mut Vec<Field>, from: &[Field]) {
    for f in from {
        let Some(had) = into.iter_mut().find(|g| g.id == f.id) else {
            into.push(f.clone());
            continue;
        };
        for o in &f.options {
            let Some(known) = had.options.iter_mut().find(|k| k.value == o.value) else {
                had.options.push(o.clone());
                continue;
            };
            known.label = known.label.take().or_else(|| o.label.clone());
            known.icon = known.icon.take().or_else(|| o.icon.clone());
        }
    }
}

/// Every copy in some libraries, by its place in them, one library after
/// another.
struct Copies<'a> {
    libraries: &'a [(String, Arc<HeldLibrary>)],
    /// Where each library's begin; and, last, how many there are.
    from: Vec<usize>,
}

impl<'a> Copies<'a> {
    fn of(libraries: &'a [(String, Arc<HeldLibrary>)]) -> Self {
        let mut from = vec![0];
        for (_, l) in libraries {
            from.push(from[from.len() - 1] + l.len());
        }
        Copies { libraries, from }
    }

    fn at(&self, i: usize) -> CopyOf<'a> {
        let library = self.from.partition_point(|from| *from <= i) - 1;
        let (plugin, items) = &self.libraries[library];
        CopyOf { plugin, item: items.at(i - self.from[library]) }
    }

    fn iter(&self) -> impl Iterator<Item = CopyOf<'a>> {
        self.libraries.iter().flat_map(|(plugin, l)| l.iter().map(move |item| CopyOf { plugin, item }))
    }
}

impl Judged for Copies<'_> {
    fn count(&self) -> usize {
        self.from[self.libraries.len()]
    }

    fn media_type(&self, i: usize) -> &str {
        self.at(i).item.media_type()
    }

    fn described(&self, i: usize) -> PolicyItem {
        let CopyOf { plugin, item } = self.at(i);
        item.for_policy(plugin)
    }
}

/// Copies by which are one item: each group's places in the libraries, its
/// primary first.
#[derive(Debug, Default, PartialEq)]
pub struct Groups {
    places: Vec<u32>,
    /// Where each group ends in `places`.
    ends: Vec<u32>,
}

impl Groups {
    fn push(&mut self, group: impl IntoIterator<Item = usize>) {
        let place = |i| u32::try_from(i).expect("a library's bound is far below four billion copies");
        self.places.extend(group.into_iter().map(place));
        self.ends.push(place(self.places.len()));
    }

    fn iter(&self) -> impl Iterator<Item = &[u32]> {
        let starts = std::iter::once(&0).chain(&self.ends);
        starts.zip(&self.ends).map(|(from, to)| &self.places[*from as usize..*to as usize])
    }

    /// Those every copy of is `allowed`.
    fn allowed(&self, allowed: &[bool]) -> Groups {
        let mut out = Groups::default();
        for group in self.iter().filter(|g| g.iter().all(|i| allowed[*i as usize])) {
            out.push(group.iter().map(|i| *i as usize));
        }
        out.places.shrink_to_fit();
        out.ends.shrink_to_fit();
        out
    }
}

/// What the user may see of `libraries`, merged by `external_ids`. A
/// merged item stays only if the policies allow every copy that went into
/// it, so one plugin leaving a title unrated never shows another's rated
/// copy. What the policies decided is kept (see [`super::MediaCache::visible`]):
/// paging through a library asks them once, not on every page.
pub async fn visible_merged<'a>(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    libraries: &'a [(String, Arc<HeldLibrary>)],
    failures: &mut Vec<Failure>,
) -> Vec<Shared<'a>> {
    let policies = Policies::in_force(s).await;
    let (kept, failed) = decided(s, user, deadline, libraries, &policies).await;
    failures.extend(failed);
    let copies = Copies::of(libraries);
    let at = |i: &u32| copies.at(*i as usize);
    kept.iter().map(|group| Shared::of(at(&group[0]), group[1..].iter().map(at).collect())).collect()
}

/// The groups of copies in `libraries` that `policies` let the user see, as
/// they last decided or decide now; and the failure of each that couldn't.
async fn decided(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    libraries: &[(String, Arc<HeldLibrary>)],
    policies: &Policies,
) -> (Arc<Groups>, Vec<Failure>) {
    if let Some(kept) = s.media_cache.visible(user, libraries, &policies.on) {
        return (kept, vec![]);
    }
    let _guard = s.media_cache.deciding(user, deadline).await;
    if let Some(kept) = s.media_cache.visible(user, libraries, &policies.on) {
        return (kept, vec![]);
    }
    let groups = s.media_cache.linked(libraries);
    let verdicts = crate::policy::judge(policies, s, user, deadline, &Copies::of(libraries)).await;
    let kept = if verdicts.allowed.iter().all(|ok| *ok) { groups } else { groups.allowed(&verdicts.allowed).into() };
    // Kept only when every policy decided: one that failed is asked again.
    if verdicts.failures.is_empty() {
        s.media_cache.keep_visible(user, libraries, &policies.on, kept.clone());
    }
    (kept, verdicts.failures)
}

/// What the user may see of `items`, unmerged and in their order, by the
/// rule of [`visible_merged`]: an item linked by `external_ids` to another
/// plugin's copy that a policy refuses is dropped with it.
pub async fn visible_unmerged<T>(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    items: Vec<FromPlugin<T>>,
    failures: &mut Vec<Failure>,
    copy: impl Fn(&FromPlugin<T>) -> Copy<'_>,
    describe: impl Fn(&FromPlugin<T>) -> PolicyItem,
) -> Vec<FromPlugin<T>> {
    let copies: Vec<Copy<'_>> = items.iter().map(copy).collect();
    let ids = |i: usize| copies[i].2.iter().map(|(s, v)| (s.as_str(), v.as_str()));
    let groups = linked_by_external_ids(&copies.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(), ids);
    let kept = crate::policy::keep_whole(s, user, deadline, groups, failures, |&i| describe(&items[i])).await;
    let kept: std::collections::HashSet<usize> = kept.into_iter().flatten().collect();
    items.into_iter().enumerate().filter_map(|(i, item)| kept.contains(&i).then_some(item)).collect()
}

/// Groups the copies of `libraries` of the same `media_type` coming from
/// *different* plugins when they share at least one non-empty
/// `(scheme, value)` in `external_ids`, compared as opaque text: no value is
/// compared by what it means (principle 10). Each group's primary first.
///
/// Items from the same plugin are never grouped together (preserving e.g.
/// multi-variant items from one plugin).
pub(super) fn linked(libraries: &[(String, Arc<HeldLibrary>)]) -> Groups {
    let copies = Copies::of(libraries);
    let mut out = Groups::default();
    if libraries.iter().filter(|(_, l)| !l.is_empty()).count() < 2 {
        (0..copies.count()).for_each(|i| out.push([i]));
        return out;
    }
    let of: Vec<(&str, &str)> = copies.iter().map(|c| (c.plugin, c.item.media_type())).collect();
    for mut group in linked_by_external_ids(&of, |i| copies.at(i).item.external_ids()) {
        // Pick primary deterministically: prefer available, then having overview, then plugin id.
        group.sort_by(|&a, &b| {
            let (a, b) = (copies.at(a), copies.at(b));
            let best = |c: CopyOf<'_>| (c.item.available(), c.item.overview().is_some());
            best(b).cmp(&best(a)).then_with(|| (a.plugin, a.item.id()).cmp(&(b.plugin, b.item.id())))
        });
        out.push(group);
    }
    out
}

/// Which of some copies are one item, as groups of their places: each copy's
/// plugin and media type is in `copies`, and its external ids are `ids` of
/// its place.
fn linked_by_external_ids<'a, I>(copies: &[(&'a str, &'a str)], ids: impl Fn(usize) -> I) -> Vec<Vec<usize>>
where
    I: Iterator<Item = (&'a str, &'a str)>,
{
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }

    let n = copies.len();
    let mut parent: Vec<usize> = (0..n).collect();
    // The plugins of each group of more than one, by its root.
    let mut plugins: HashMap<usize, Vec<&str>> = HashMap::new();
    let mut by_key: HashMap<(&str, String, String), Vec<usize>> = HashMap::new();
    for (idx, &(_, media_type)) in copies.iter().enumerate() {
        for (s, v) in ids(idx).filter_map(|(scheme, val)| palantarr_sdk::external_id(scheme, val)) {
            let bucket = by_key.entry((media_type, s, v)).or_default();
            for &other in bucket.iter() {
                let ra = find(&mut parent, other);
                let rb = find(&mut parent, idx);
                if ra == rb {
                    continue;
                }
                let of = |root: usize| plugins.get(&root).cloned().unwrap_or_else(|| vec![copies[root].0]);
                let (mut together, others) = (of(ra), of(rb));
                // Only merge when the two components come from completely disjoint plugins,
                // so multi-variant items from the same plugin are never transitively collapsed.
                if !others.iter().any(|p| together.contains(p)) {
                    together.extend(others);
                    plugins.remove(&rb);
                    plugins.insert(ra, together);
                    parent[rb] = ra;
                }
            }
            bucket.push(idx);
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for idx in 0..n {
        let root = find(&mut parent, idx);
        groups.entry(root).or_default().push(idx);
    }
    groups.into_values().collect()
}

/// One group of copies as one item: its primary, filled in from the others.
/// When two or more plugins contribute, `item.sources` records every
/// contributing plugin. [`Shared`] reads one the same way without making it.
pub(super) fn merge(group: Vec<FromPlugin<Item>>) -> FromPlugin<Item> {
    let mut group = group.into_iter();
    let mut merged = group.next().expect("a group has a member");
    let Some(first_other) = group.next() else {
        return merged;
    };
    {
        let primary = &mut merged.item;
        let mut sources = vec![palantarr_sdk::ItemSource {
            plugin: merged.plugin.clone(),
            item_id: primary.id.clone(),
            available: primary.available,
            link: primary.link.clone(),
            asset_types: primary.asset_types.clone(),
        }];
        // It came with the first copy of it.
        primary.added_at = primary.arrived();
        for other in std::iter::once(first_other).chain(group) {
            let plugin = other.plugin;
            let mut other = other.item;
            // What it takes of another plugin's is served from that one.
            crate::artwork::serve_images(&plugin, &mut other);
            sources.push(palantarr_sdk::ItemSource {
                plugin,
                item_id: other.id.clone(),
                available: other.available,
                link: other.link.clone(),
                asset_types: other.asset_types.clone(),
            });
            primary.available |= other.available;
            primary.added_at = primary.added_at.into_iter().chain(other.arrived()).min();
            if primary.subtitle.is_none() {
                primary.subtitle = other.subtitle;
            }
            if primary.overview.is_none() {
                primary.overview = other.overview;
            }
            if primary.image.is_none() {
                primary.image = other.image;
            }
            if primary.link.is_none() {
                primary.link = other.link;
            }
            for (k, v) in other.fields {
                primary.fields.entry(k).or_insert(v);
            }
            for (k, v) in other.external_ids {
                primary.external_ids.entry(k).or_insert(v);
            }
            for alias in other.aliases {
                if !primary.aliases.iter().any(|a| a.title.eq_ignore_ascii_case(&alias.title)) {
                    primary.aliases.push(alias);
                }
            }
            for v in other.variants {
                if !primary.variants.contains(&v) {
                    primary.variants.push(v);
                }
            }
            for v in other.available_variants {
                if !primary.available_variants.contains(&v) {
                    primary.available_variants.push(v);
                }
            }
            for t in other.asset_types {
                if !primary.asset_types.contains(&t) {
                    primary.asset_types.push(t);
                }
            }
            if primary.parts.is_empty() {
                primary.parts = other.parts;
            }
            if primary.files.is_empty() {
                primary.files = other.files;
            }
            for (role, url) in other.artwork {
                primary.artwork.entry(role).or_insert(url);
            }
            if primary.content_rating.is_none() {
                primary.content_rating = other.content_rating;
            }
        }
        primary.sources = sources;
    }
    merged
}

/// A library item, as the policies are asked about it.
pub fn item_for_policy<I: Borrow<Item>>(i: &FromPlugin<I>) -> PolicyItem {
    let item = i.item.borrow();
    PolicyItem {
        plugin: i.plugin.clone(),
        media_type: item.media_type.clone(),
        item_id: item.id.clone(),
        content_rating: item.content_rating.clone(),
        fields: item.fields.clone(),
    }
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{ItemPart, image_ref};

    use super::*;

    fn copy(plugin: &str, item: Item) -> FromPlugin<Item> {
        FromPlugin { plugin: plugin.into(), item }
    }

    /// A viewer is offered whoever has the file, and told which copy that is.
    #[test]
    fn a_merged_item_says_what_each_copy_opens_as() {
        let of = |types: &[&str]| Item {
            asset_types: types.iter().map(|t| (*t).to_owned()).collect(),
            ..Default::default()
        };
        let film = of(&["video/*"]);
        let merged = merge(vec![copy("manager", of(&[])), copy("server-a", film.clone()), copy("server-b", film)]);
        assert_eq!(merged.item.asset_types, ["video/*"], "each type once");
        let types: Vec<_> = merged.item.sources.iter().map(|s| s.asset_types.len()).collect();
        assert_eq!(types, [0, 1, 1]);
    }

    #[test]
    fn what_a_merged_item_takes_of_another_plugins_images_is_served_from_that_one() {
        let first =
            Item { id: "1".into(), media_type: "movie".into(), title: "Orbit Line".into(), ..Default::default() };
        let second = Item {
            image: Some(image_ref("2/poster")),
            parts: vec![ItemPart { id: "s1".into(), image: Some(image_ref("2/s1")), ..Default::default() }],
            ..first.clone()
        };
        let merged = merge(vec![copy("first", first), copy("second", second)]);
        assert_eq!(merged.plugin, "first");
        assert_eq!(merged.item.image.as_deref(), Some("/api/v1/plugins/second/images/2/poster"));
        assert_eq!(merged.item.parts[0].image.as_deref(), Some("/api/v1/plugins/second/images/2/s1"));
    }
}
