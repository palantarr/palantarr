//! An item as the merged views work over it: the copies its plugins have,
//! where they're kept, read together as the one item they are. It's made
//! whole ([`Shared::whole`]) only to be shown.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use palantarr_sdk::{FromPlugin, Item, TAG};
use serde_json::Value;

use super::{held::HeldItem, merge::merge};

/// One plugin's copy.
#[derive(Clone, Copy)]
pub struct CopyOf<'a> {
    pub plugin: &'a str,
    pub item: &'a HeldItem,
}

/// An item: its primary copy, and the others merged into it.
#[derive(Clone)]
pub struct Shared<'a> {
    primary: CopyOf<'a>,
    others: Option<Arc<[CopyOf<'a>]>>,
    /// Its `tag` field for the user it's shown, where that isn't its plugins'.
    tags: Option<Arc<Value>>,
}

impl<'a> From<&'a FromPlugin<HeldItem>> for Shared<'a> {
    fn from(i: &'a FromPlugin<HeldItem>) -> Self {
        Shared::of(CopyOf { plugin: &i.plugin, item: &i.item }, vec![])
    }
}

impl<'a> Shared<'a> {
    /// `primary`, filled in from `others`.
    pub fn of(primary: CopyOf<'a>, others: Vec<CopyOf<'a>>) -> Self {
        Shared { primary, others: (!others.is_empty()).then(|| others.into()), tags: None }
    }

    fn copies(&self) -> impl Iterator<Item = &CopyOf<'a>> {
        std::iter::once(&self.primary).chain(self.others.iter().flat_map(|o| o.iter()))
    }

    pub fn plugin(&self) -> &'a str {
        self.primary.plugin
    }

    /// Its primary copy's.
    pub fn id(&self) -> &'a str {
        self.primary.item.id()
    }

    pub fn media_type(&self) -> &'a str {
        self.primary.item.media_type()
    }

    pub fn title(&self) -> &'a str {
        self.primary.item.title()
    }

    pub fn subtitle(&self) -> Option<&str> {
        self.copies().find_map(|c| c.item.subtitle())
    }

    pub fn overview(&self) -> Option<&str> {
        self.copies().find_map(|c| c.item.overview())
    }

    pub fn available(&self) -> bool {
        self.copies().any(|c| c.item.available())
    }

    /// When the first copy of it came in.
    pub fn arrived(&self) -> Option<DateTime<Utc>> {
        self.copies().filter_map(|c| c.item.arrived()).min()
    }

    /// Its value of the field `id`: the first copy's that has one.
    pub fn field(&self, id: &str) -> Option<&Value> {
        match &self.tags {
            Some(tags) if id == TAG => Some(tags),
            _ => self.copies().find_map(|c| c.item.field(id)),
        }
    }

    /// Gives it `tags`, whatever its plugins say.
    pub fn tag(&mut self, tags: Value) {
        self.tags = Some(Arc::new(tags));
    }

    /// Its external ids: of two of a scheme, the first copy's.
    pub fn external_ids(&self) -> impl Iterator<Item = (&str, &str)> {
        let had = |before: usize, scheme: &str| {
            self.copies().take(before).any(|c| c.item.external_ids().any(|(s, _)| s == scheme))
        };
        let each = self.copies().enumerate().flat_map(|(n, c)| c.item.external_ids().map(move |id| (n, id)));
        each.filter(move |(n, (scheme, _))| !had(*n, scheme)).map(|(_, id)| id)
    }

    /// Its other names.
    pub fn aliases(&self) -> impl Iterator<Item = &str> {
        self.copies().flat_map(|c| c.item.aliases())
    }

    /// Every copy of it, each once: its plugin, and that one's id for it.
    pub fn everywhere(&self) -> Vec<(&str, &str)> {
        let mut out = vec![];
        for c in self.copies() {
            let merged = c.item.sources().iter().map(|s| (s.plugin.as_str(), s.item_id.as_str()));
            for at in std::iter::once((c.plugin, c.item.id())).chain(merged) {
                if !out.contains(&at) {
                    out.push(at);
                }
            }
        }
        out
    }

    /// The plugins that have it, each once.
    pub fn plugins(&self) -> Vec<&str> {
        let mut out: Vec<&str> = vec![];
        for (plugin, _) in self.everywhere() {
            if !out.contains(&plugin) {
                out.push(plugin);
            }
        }
        out
    }

    /// The item, its copies merged.
    pub fn whole(&self) -> FromPlugin<Item> {
        let copies = self.copies().map(|c| FromPlugin { plugin: c.plugin.to_owned(), item: c.item.whole() });
        let mut whole = merge(copies.collect());
        if let Some(tags) = &self.tags {
            whole.item.fields.insert(TAG.into(), (**tags).clone());
        }
        whole
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{super::held, *};

    /// What's read of an item together is what it is once made whole.
    #[test]
    fn copies_read_together_are_the_item_they_merge_into() {
        let copy = |plugin: &str, item: Value| FromPlugin {
            plugin: plugin.into(),
            item: serde_json::from_value(item).unwrap(),
        };
        let copies = held(vec![
            copy(
                "a",
                json!({ "id": "1", "media_type": "gizmo", "title": "Orbit Line", "external_ids": { "ref": "7" },
                              "fields": { "year": 1999, "none": null }, "aliases": [{ "title": "Ligne" }],
                              "added_at": "2026-03-01T00:00:00Z" }),
            ),
            copy(
                "b",
                json!({ "id": "2", "media_type": "gizmo", "title": "Orbit line", "subtitle": "b's", "overview": "Round.",
                              "available": true, "external_ids": { "ref": "7", "other": "x" },
                              "fields": { "year": 2000, "none": 1, "genre": ["Odd"] }, "aliases": [{ "title": "Linie" }],
                              "added_at": "2026-02-01T00:00:00Z" }),
            ),
        ]);
        let of = |i: usize| CopyOf { plugin: &copies[i].plugin, item: &copies[i].item };
        let mut i = Shared::of(of(0), vec![of(1)]);
        i.tag(json!(["mine"]));
        let FromPlugin { plugin, item } = i.whole();
        assert_eq!((i.plugin(), i.id(), i.title()), (plugin.as_str(), item.id.as_str(), item.title.as_str()));
        assert_eq!((i.subtitle(), i.overview()), (item.subtitle.as_deref(), item.overview.as_deref()));
        assert_eq!((i.available(), i.arrived()), (item.available, item.arrived()));
        for field in ["year", "none", "genre", "tag", "absent"] {
            assert_eq!(i.field(field), item.fields.get(field), "{field}");
        }
        let ids = i.external_ids().map(|(s, v)| (s.to_owned(), v.to_owned()));
        assert_eq!(ids.collect::<std::collections::BTreeMap<_, _>>(), item.external_ids);
        assert_eq!(i.aliases().collect::<Vec<_>>(), item.aliases.iter().map(|a| a.title.as_str()).collect::<Vec<_>>());
        let sources: Vec<_> = item.sources.iter().map(|s| (s.plugin.as_str(), s.item_id.as_str())).collect();
        assert_eq!(i.everywhere(), sources);
        assert_eq!(i.plugins(), ["a", "b"]);
    }
}
