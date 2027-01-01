//! A plugin's library as the server keeps it: each title once, whoever it
//! was answered to, in the form a page is worked out over. What no page
//! looks at (files, parts, artwork) stays the JSON it came as, and is read
//! only of the titles shown.

use std::{
    borrow::Borrow,
    collections::{BTreeMap, HashMap, HashSet},
    hash::Hash,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering},
    },
};

use chrono::{DateTime, Utc};
use palantarr_sdk::{ArtworkRole, FromPlugin, Item, ItemFile, ItemPart, ItemSource, PolicyItem, TitleAlias};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest text of a field's value kept once for every title that has
/// it: longer, it's one title's own (a path, a digest).
const SHARED_TEXT: usize = 24;

/// What the libraries kept may take together, and take now: counted as each
/// title is kept, and until the last request using it lets go.
#[derive(Debug)]
pub struct Room {
    limit: usize,
    held: AtomicUsize,
}

impl Room {
    pub fn new(limit: usize) -> Self {
        Room { limit, held: AtomicUsize::new(0) }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// About how many bytes are held.
    pub fn held(&self) -> usize {
        self.held.load(Ordering::Relaxed)
    }

    pub fn over(&self) -> bool {
        self.held() > self.limit
    }
}

/// What one title takes of the [`Room`], given back once it's dropped.
struct Taken {
    room: Arc<Room>,
    bytes: usize,
}

impl Taken {
    fn of(room: &Arc<Room>, bytes: usize) -> Self {
        room.held.fetch_add(bytes, Ordering::Relaxed);
        Taken { room: room.clone(), bytes }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.room.held.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// Values by name: the names once for every title with the same ones.
struct Named<T> {
    names: Arc<[Arc<str>]>,
    values: Box<[T]>,
}

impl<T> Named<T> {
    fn get(&self, name: &str) -> Option<&T> {
        self.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }

    fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.names.iter().map(|n| &**n).zip(&self.values)
    }
}

/// An [`Item`] as it's kept.
pub struct HeldItem {
    id: Box<str>,
    media_type: Arc<str>,
    title: Box<str>,
    subtitle: Option<Box<str>>,
    overview: Option<Box<str>>,
    available: bool,
    arrived: Option<DateTime<Utc>>,
    /// Its `content_rating`, as JSON.
    rating: Option<Arc<Value>>,
    fields: Named<Arc<Value>>,
    external_ids: Named<Box<str>>,
    aliases: Box<[TitleAlias]>,
    /// Copies merged before it came (a listing's of a server followed).
    sources: Box<[ItemSource]>,
    /// A [`Rest`], as JSON.
    rest: Box<str>,
    _taken: Option<Taken>,
}

/// What a page isn't worked out by.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Rest {
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    variants: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    available_variants: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<ItemFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<ItemPart>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    artwork: BTreeMap<ArtworkRole, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    asset_types: Vec<String>,
}

impl HeldItem {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn subtitle(&self) -> Option<&str> {
        self.subtitle.as_deref()
    }

    pub fn overview(&self) -> Option<&str> {
        self.overview.as_deref()
    }

    pub fn available(&self) -> bool {
        self.available
    }

    /// [`Item::arrived`].
    pub fn arrived(&self) -> Option<DateTime<Utc>> {
        self.arrived
    }

    pub fn field(&self, id: &str) -> Option<&Value> {
        self.fields.get(id).map(|v| &**v)
    }

    pub fn external_ids(&self) -> impl Iterator<Item = (&str, &str)> {
        self.external_ids.iter().map(|(scheme, value)| (scheme, &**value))
    }

    pub fn aliases(&self) -> impl Iterator<Item = &str> {
        self.aliases.iter().map(|a| a.title.as_str())
    }

    pub fn sources(&self) -> &[ItemSource] {
        &self.sources
    }

    /// It as the policies are asked about it, `plugin`'s.
    pub fn for_policy(&self, plugin: &str) -> PolicyItem {
        PolicyItem {
            plugin: plugin.to_owned(),
            media_type: self.media_type.to_string(),
            item_id: self.id.to_string(),
            content_rating: self.rating.as_ref().map(|r| read(r)),
            fields: self.whole_fields(),
        }
    }

    fn whole_fields(&self) -> BTreeMap<String, Value> {
        self.fields.iter().map(|(id, v)| (id.to_owned(), (**v).clone())).collect()
    }

    /// The item it was.
    pub fn whole(&self) -> Item {
        let rest: Rest = serde_json::from_str(&self.rest).expect("the rest is as it was written here");
        Item {
            id: self.id.to_string(),
            media_type: self.media_type.to_string(),
            title: self.title.to_string(),
            subtitle: self.subtitle.as_deref().map(str::to_owned),
            overview: self.overview.as_deref().map(str::to_owned),
            image: rest.image,
            link: rest.link,
            available: self.available,
            added_at: rest.added_at,
            fields: self.whole_fields(),
            content_rating: self.rating.as_ref().map(|r| read(r)),
            external_ids: self.external_ids().map(|(s, v)| (s.to_owned(), v.to_owned())).collect(),
            aliases: self.aliases.to_vec(),
            variants: rest.variants,
            available_variants: rest.available_variants,
            files: rest.files,
            parts: rest.parts,
            artwork: rest.artwork,
            sources: self.sources.to_vec(),
            asset_types: rest.asset_types,
        }
    }

    /// About how many bytes it takes, what it shares with others aside.
    fn weight(&self) -> usize {
        let text = |t: &Option<Box<str>>| t.as_ref().map_or(0, |t| t.len());
        let own = |v: &Arc<Value>| if shared(v) { 0 } else { size_of::<Value>() + text_of(v) };
        let ids = self.external_ids.values.iter().map(|v| size_of::<Box<str>>() + v.len());
        let aliases = self.aliases.iter().map(|a| size_of::<TitleAlias>() + a.title.len());
        size_of::<Self>()
            + self.id.len()
            + self.title.len()
            + text(&self.subtitle)
            + text(&self.overview)
            + self.fields.values.iter().map(|v| size_of::<usize>() + own(v)).sum::<usize>()
            + ids.chain(aliases).sum::<usize>()
            + size_of_val(&*self.sources)
            + self.rest.len()
    }
}

/// What was written as JSON here, read again.
fn read<T: serde::de::DeserializeOwned>(kept: &Value) -> T {
    T::deserialize(kept).expect("it's as it was written here")
}

/// About the bytes `v` takes beside itself.
fn text_of(v: &Value) -> usize {
    match v {
        Value::String(s) => s.len(),
        Value::Array(a) => a.iter().map(|v| size_of::<Value>() + text_of(v)).sum(),
        // Even of one entry, it has room for a node's eleven.
        Value::Object(o) => {
            let node = 11 * (size_of::<String>() + size_of::<Value>());
            o.len().div_ceil(11) * node + o.iter().map(|(k, v)| k.len() + text_of(v)).sum::<usize>()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => 0,
    }
}

/// Whether other titles are likely to have the very value `v`.
fn shared(v: &Value) -> bool {
    match v {
        Value::String(s) => s.len() <= SHARED_TEXT,
        Value::Array(a) => a.iter().all(shared),
        Value::Object(o) => o.values().all(shared),
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    }
}

/// Things kept once, whoever has them.
struct Once<T: ?Sized>(HashSet<Arc<T>>);

impl<T: ?Sized + Hash + Eq> Once<T> {
    fn of<Q: Into<Arc<T>> + Borrow<T>>(&mut self, thing: Q) -> Arc<T> {
        if let Some(had) = self.0.get(thing.borrow()) {
            return had.clone();
        }
        let thing: Arc<T> = thing.into();
        self.0.insert(thing.clone());
        thing
    }

    /// Lets go what no title has.
    fn sweep(&mut self) {
        self.0.retain(|t| Arc::strong_count(t) > 1);
        self.0.shrink_to(self.0.len() * 2);
    }
}

impl<T: ?Sized> Default for Once<T> {
    fn default() -> Self {
        Once(HashSet::new())
    }
}

/// What a title was read from: the same, it's the same title.
pub type Digest = (u64, u64);

/// One plugin's titles, each kept once whoever it was answered to, and what
/// they have in common.
#[derive(Default)]
pub struct Pool {
    titles: HashMap<Digest, Weak<HeldItem>>,
    texts: Once<str>,
    names: Once<[Arc<str>]>,
    values: Once<Value>,
}

impl Pool {
    /// The title kept from the same as `digest`, if one still is.
    pub fn kept(&self, digest: Digest) -> Option<Arc<HeldItem>> {
        self.titles.get(&digest)?.upgrade()
    }

    /// Keeps `item`, read from what `digest` is of, in `room`.
    pub fn keep(&mut self, digest: Digest, item: Item, room: &Arc<Room>) -> Arc<HeldItem> {
        let mut held = self.held(item);
        held._taken = Some(Taken::of(room, held.weight()));
        let held = Arc::new(held);
        self.titles.insert(digest, Arc::downgrade(&held));
        held
    }

    /// Lets go what nothing uses any more.
    pub fn sweep(&mut self) {
        self.titles.retain(|_, t| t.strong_count() > 0);
        self.titles.shrink_to(self.titles.len() * 2);
        self.values.sweep();
        self.names.sweep();
        self.texts.sweep();
    }

    fn named<K: AsRef<str>, T>(&mut self, pairs: impl Iterator<Item = (K, T)>) -> Named<T> {
        let (names, values): (Vec<Arc<str>>, Vec<T>) =
            pairs.map(|(name, value)| (self.texts.of(name.as_ref()), value)).unzip();
        Named { names: self.names.of(names), values: values.into() }
    }

    fn value(&mut self, v: Value) -> Arc<Value> {
        if shared(&v) { self.values.of(v) } else { Arc::new(v) }
    }

    /// `item` as it's kept. Every part of one is named, so a new one isn't
    /// lost here.
    fn held(&mut self, item: Item) -> HeldItem {
        let arrived = item.arrived();
        let Item {
            id,
            media_type,
            title,
            subtitle,
            overview,
            image,
            link,
            available,
            added_at,
            fields,
            content_rating,
            external_ids,
            aliases,
            variants,
            available_variants,
            files,
            parts,
            artwork,
            sources,
            asset_types,
        } = item;
        let rest = Rest { image, link, added_at, variants, available_variants, files, parts, artwork, asset_types };
        let json = |r: palantarr_sdk::ContentRating| serde_json::to_value(r).expect("a rating is JSON");
        let fields: Vec<(String, Arc<Value>)> = fields.into_iter().map(|(id, v)| (id, self.value(v))).collect();
        HeldItem {
            id: id.into(),
            media_type: self.texts.of(media_type.as_str()),
            title: title.into(),
            subtitle: subtitle.map(Into::into),
            overview: overview.map(Into::into),
            available,
            arrived,
            rating: content_rating.map(|r| self.value(json(r))),
            fields: self.named(fields.into_iter()),
            external_ids: self.named(external_ids.into_iter().map(|(s, v)| (s, v.into()))),
            aliases: aliases.into(),
            sources: sources.into(),
            rest: serde_json::to_string(&rest).expect("an item is JSON").into(),
            _taken: None,
        }
    }
}

/// `items`, not a plugin's library, in the form a page is worked out over.
pub fn held(items: Vec<FromPlugin<Item>>) -> Vec<FromPlugin<HeldItem>> {
    let mut pool = Pool::default();
    items.into_iter().map(|i| FromPlugin { plugin: i.plugin, item: pool.held(i.item) }).collect()
}

/// A plugin's library: its titles, in its order.
#[derive(Default)]
pub struct HeldLibrary(Vec<Arc<HeldItem>>);

impl HeldLibrary {
    pub fn new(mut titles: Vec<Arc<HeldItem>>) -> Self {
        titles.shrink_to_fit();
        HeldLibrary(titles)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Its title at `i`, one it has.
    pub fn at(&self, i: usize) -> &HeldItem {
        &self.0[i]
    }

    pub fn iter(&self) -> impl Iterator<Item = &HeldItem> {
        self.0.iter().map(|t| &**t)
    }

    /// Whether it's of the very titles `other` is, in the same order.
    pub fn same(&self, other: &HeldLibrary) -> bool {
        self.len() == other.len() && self.0.iter().zip(&other.0).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn whole() -> Item {
        serde_json::from_value(json!({
            "id": "1", "media_type": "gizmo", "title": "Orbit Line", "subtitle": "1999", "overview": "Round it goes.",
            "image": "plugin-image:1", "link": "http://gizmos.example/1", "available": true,
            "added_at": "2026-01-02T03:04:05Z",
            "fields": { "year": 1999, "genre": ["Odd"], "path": "a/much/longer/path/than/is/shared.bin", "none": null },
            "content_rating": { "min_age": 12, "label": "12" }, "external_ids": { "gizmoref": "1", "other": "x" },
            "aliases": [{ "title": "Ligne", "lang": "fr" }], "variants": ["a", "b"], "available_variants": ["a"],
            "files": [{ "name": "1.bin", "size_bytes": 5 }], "parts": [{ "id": "p1", "label": "One", "position": 1.5 }],
            "artwork": { "cover": "plugin-image:1c" }, "asset_types": ["application/x-gizmo"],
            "sources": [{ "plugin": "shelf", "item_id": "9" }],
        }))
        .unwrap()
    }

    #[test]
    fn an_item_kept_is_the_item_it_was() {
        assert_eq!(Pool::default().held(whole()).whole(), whole());
        assert_eq!(Pool::default().held(Item::default()).whole(), Item::default());
    }

    #[test]
    fn titles_share_what_they_have_in_common_and_give_back_what_they_took() {
        let (mut pool, room) = (Pool::default(), Arc::new(Room::new(1 << 20)));
        let one = pool.keep((1, 1), whole(), &room);
        let two = pool.keep((2, 2), Item { id: "2".into(), ..whole() }, &room);
        assert!(Arc::ptr_eq(&one.fields.names, &two.fields.names));
        assert!(Arc::ptr_eq(one.fields.get("genre").unwrap(), two.fields.get("genre").unwrap()));
        assert!(Arc::ptr_eq(&pool.kept((1, 1)).unwrap(), &one));
        assert!(room.held() > 0);
        drop((one, two));
        assert_eq!(room.held(), 0);
        pool.sweep();
        assert!(
            pool.titles.is_empty() && pool.values.0.is_empty() && pool.names.0.is_empty() && pool.texts.0.is_empty()
        );
    }
}
