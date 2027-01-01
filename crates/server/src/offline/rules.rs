//! The user's rules on a device: what's kept without asking, and what may
//! go again. Decided here, with nothing fetched or removed
//! ([`super::tending`] does that): which listed items a rule matches, and
//! what makes room for one.
//!
//! Nothing here reads a media type, a tag's meaning or who took a request:
//! an item matches by being one the user asked for (as the server says,
//! `GET /api/v1/requested`) or by carrying a tag, compared as text.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use palantarr_api::KeepRules;
use palantarr_sdk::TAG;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ItemKey;
use crate::media::Shared;

/// The rule that keeps an item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum KeptBy {
    /// The user asked for it.
    Requested,
    /// It has this tag.
    Tag(String),
}

impl KeptBy {
    /// Why it's kept, in words.
    pub(super) fn words(&self) -> String {
        match self {
            KeptBy::Requested => "you asked for it".into(),
            KeptBy::Tag(tag) => format!("it's tagged \u{201c}{tag}\u{201d}"),
        }
    }

    /// Whether `rules` still has it.
    pub(super) fn on(&self, rules: &KeepRules) -> bool {
        match self {
            KeptBy::Requested => rules.requested,
            KeptBy::Tag(tag) => rules.tags.iter().any(|t| same(t, tag)),
        }
    }
}

/// Whether they're one word, in any case.
pub(super) fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The rule of `rules` that matches an item of these `copies`, tagged as
/// `tagged` says, if any: asked for first.
fn matching(rules: &KeepRules, tagged: Option<&Value>, copies: &[ItemKey], asked: &HashSet<ItemKey>) -> Option<KeptBy> {
    if rules.requested && copies.iter().any(|k| asked.contains(k)) {
        return Some(KeptBy::Requested);
    }
    let has = |tag: &str| match tagged {
        Some(Value::Array(tags)) => tags.iter().filter_map(Value::as_str).any(|t| same(t, tag)),
        Some(Value::String(t)) => same(t, tag),
        _ => false,
    };
    rules.tags.iter().find(|t| has(t)).map(|t| KeptBy::Tag(t.clone()))
}

/// A listed item a rule matches, on hand at the server.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Match {
    /// As it's listed: the copy to keep.
    pub key: ItemKey,
    pub copies: Vec<ItemKey>,
    pub title: String,
    pub by: KeptBy,
}

/// What the listing says of the rules: the items they match and the server
/// has; and every copy of an item listed, whether a rule matches it.
#[derive(Default)]
pub(super) struct Matches {
    pub there: Vec<Match>,
    listed: HashMap<ItemKey, bool>,
}

impl Matches {
    /// `rules` over the listed `items`, with what the user `asked` for.
    pub(super) fn of(rules: &KeepRules, items: &[Shared<'_>], asked: &HashSet<ItemKey>) -> Self {
        let mut out = Matches::default();
        for i in items {
            let copies = i.everywhere().into_iter().map(|(plugin, id)| ItemKey::new(plugin, i.media_type(), id));
            let copies: Vec<ItemKey> = copies.collect();
            let by = matching(rules, i.field(TAG), &copies, asked);
            for key in &copies {
                out.listed.insert(key.clone(), by.is_some());
            }
            if let Some(by) = by.filter(|_| i.available()) {
                out.there.push(Match { key: copies[0].clone(), title: i.title().to_owned(), copies, by });
            }
        }
        out
    }

    /// Whether `key` is listed and no rule matches it. One not listed isn't
    /// known: the server may only have lost sight of it.
    pub(super) fn left_out(&self, key: &ItemKey) -> bool {
        self.listed.get(key) == Some(&false)
    }
}

/// An item a rule kept, as one that may go to make room.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spare {
    pub key: ItemKey,
    pub size: u64,
    /// When it was last opened; kept and never opened, when it was kept.
    pub opened: DateTime<Utc>,
}

/// Which of `spare` go for `short` bytes more, those opened least lately
/// first: none when all of them together aren't enough.
pub(super) fn making_room(mut spare: Vec<Spare>, short: u64) -> Option<Vec<ItemKey>> {
    spare.sort_by(|a, b| a.opened.cmp(&b.opened).then_with(|| a.key.cmp(&b.key)));
    let (mut going, mut freed) = (vec![], 0u64);
    for s in spare {
        if freed >= short {
            break;
        }
        freed = freed.saturating_add(s.size);
        going.push(s.key);
    }
    (freed >= short).then_some(going)
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{FromPlugin, Item, ItemSource};
    use serde_json::json;

    use super::*;
    use crate::media::held;

    fn key(id: &str) -> ItemKey {
        ItemKey::new("vault", "film", id)
    }

    fn listed(id: &str, available: bool, tags: Value) -> FromPlugin<Item> {
        let item = Item {
            id: id.into(),
            media_type: "film".into(),
            title: format!("Film {id}"),
            available,
            fields: [(TAG.to_owned(), tags)].into(),
            ..Default::default()
        };
        FromPlugin { plugin: "vault".into(), item }
    }

    fn rules(requested: bool, tags: &[&str]) -> KeepRules {
        KeepRules { requested, tags: tags.iter().map(|t| (*t).to_owned()).collect(), ..KeepRules::default() }
    }

    fn matches(rules: &KeepRules, items: &[FromPlugin<Item>], asked: &[ItemKey]) -> Matches {
        let items = held(items.to_vec());
        Matches::of(rules, &items.iter().map(Shared::from).collect::<Vec<_>>(), &asked.iter().cloned().collect())
    }

    fn matched(rules: &KeepRules, items: &[FromPlugin<Item>], asked: &[ItemKey]) -> Vec<(String, KeptBy)> {
        let m = matches(rules, items, asked);
        m.there.into_iter().map(|m| (m.key.item_id, m.by)).collect()
    }

    #[test]
    fn a_rule_matches_what_was_asked_for_or_tagged_once_the_server_has_it() {
        let items = [
            listed("1", true, json!([])),
            listed("2", false, json!([])),
            listed("3", true, json!(["Noir", "other"])),
            listed("4", true, json!("noir")),
        ];
        let asked = [key("1"), key("2")];
        assert_eq!(matched(&rules(false, &[]), &items, &asked), [], "off: nothing");
        assert_eq!(matched(&rules(true, &[]), &items, &asked), [("1".into(), KeptBy::Requested)], "2 hasn't arrived");
        let tag = |id: &str| (id.to_owned(), KeptBy::Tag("noir".into()));
        assert_eq!(matched(&rules(false, &["noir"]), &items, &asked), [tag("3"), tag("4")], "in any case");
    }

    #[test]
    fn an_item_asked_of_one_plugin_is_matched_as_another_lists_it() {
        let mut merged = listed("1", true, json!([]));
        let source =
            |plugin: &str, id: &str| ItemSource { plugin: plugin.into(), item_id: id.into(), ..Default::default() };
        merged.item.sources = vec![source("vault", "1"), source("manager", "m7")];
        let asked = ItemKey::new("manager", "film", "m7");
        let m = matches(&rules(true, &[]), &[merged], std::slice::from_ref(&asked));
        assert_eq!(m.there[0].key, key("1"), "kept as it's listed");
        assert_eq!(m.there[0].copies, [key("1"), asked.clone()]);
        assert!(!m.left_out(&asked));
    }

    #[test]
    fn an_item_not_listed_is_not_taken_for_one_no_rule_matches() {
        let m = matches(&rules(false, &["noir"]), &[listed("1", true, json!([]))], &[]);
        assert!(m.left_out(&key("1")));
        assert!(!m.left_out(&key("gone")));
    }

    #[test]
    fn room_is_made_by_the_least_lately_opened_and_only_when_it_is_enough() {
        let spare = |id: &str, size, day: i64| Spare {
            key: key(id),
            size,
            opened: DateTime::from_timestamp(day * 86_400, 0).unwrap_or_default(),
        };
        let all = || vec![spare("new", 5, 9), spare("old", 5, 1), spare("mid", 5, 4)];
        assert_eq!(making_room(all(), 0), Some(vec![]));
        assert_eq!(making_room(all(), 4), Some(vec![key("old")]));
        assert_eq!(making_room(all(), 6), Some(vec![key("old"), key("mid")]));
        assert_eq!(making_room(all(), 16), None, "none go for nothing");
    }
}
