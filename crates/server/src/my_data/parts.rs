//! What an archive is made of, each part to be left out if its user says
//! so: the server's own of them, and each collection a plugin keeps, by
//! what it's called to them.

use std::collections::{BTreeMap, BTreeSet};

use palantarr_api::my_data::{DataPart, LeftOut};
use palantarr_sdk::Manifest;
use palantarr_store::sync::Change;

use super::{
    format::{Thing, UNMATCHED, Waiting},
    take::Taken,
};

/// The server's own parts: no plugin's id starts so.
pub const SETTINGS: &str = "@settings";
pub const PLACES: &str = "@places";
pub const TAGS: &str = "@tags";
const OWN: [(&str, &str); 3] = [(SETTINGS, "Settings"), (PLACES, "Places you got to"), (TAGS, "Tags")];

/// The most parts one may name, and the longest a name may be.
const NAMED_MAX: usize = 500;
const NAME_MAX: usize = 200;

/// The parts a user leaves out, by id: one that's nothing here is kept, as
/// its plugin may be back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeaveOut(BTreeSet<String>);

impl LeaveOut {
    pub fn of(ids: impl IntoIterator<Item = String>) -> Self {
        let ids = ids.into_iter().map(|id| id.trim().to_owned());
        LeaveOut(ids.filter(|id| !id.is_empty() && id.len() <= NAME_MAX).take(NAMED_MAX).collect())
    }

    /// Whether `part` is: the server's own, or all of a plugin's.
    pub fn has(&self, part: &str) -> bool {
        self.0.contains(part)
    }

    pub fn collection(&self, plugin: &str, collection: &str) -> bool {
        self.has(plugin) || self.has(&id_of(plugin, collection))
    }

    /// Whether the document `c` is, or what waits in it for its title.
    pub fn document(&self, c: &Change) -> bool {
        if c.collection != UNMATCHED {
            return self.collection(&c.plugin, &c.collection);
        }
        let waits = c.body.as_deref().and_then(|b| serde_json::from_str::<Waiting>(b).ok());
        match waits.map(|w| w.thing) {
            Some(Thing::Document(d)) => self.collection(&c.plugin, &d.collection),
            Some(Thing::Record(r)) => self.collection(&c.plugin, &r.collection),
            Some(Thing::Place(_)) => self.has(PLACES),
            None => self.has(&c.plugin),
        }
    }

    /// Each as the archive says it isn't there.
    pub fn said(&self, manifests: &BTreeMap<String, Manifest>) -> Vec<LeftOut> {
        let said = |id: &String| {
            let (plugin, what) = match (OWN.iter().find(|(own, _)| own == id), id.split_once('/')) {
                (Some((_, label)), _) => (None, (*label).to_owned()),
                (None, None) => (Some(id.clone()), "all it keeps for you".to_owned()),
                (None, Some((plugin, collection))) => {
                    (Some(plugin.to_owned()), label(manifests.get(plugin), collection))
                }
            };
            LeftOut { plugin, what, why: "you left it out".into() }
        };
        self.0.iter().map(said).collect()
    }
}

impl From<LeaveOut> for BTreeSet<String> {
    fn from(leave_out: LeaveOut) -> Self {
        leave_out.0
    }
}

fn id_of(plugin: &str, collection: &str) -> String {
    format!("{plugin}/{collection}")
}

/// What a plugin's `collection` is called to its user.
pub fn label(manifest: Option<&Manifest>, collection: &str) -> String {
    let said = manifest.and_then(|m| {
        let kept = m.user_collections.iter().find(|c| c.collection == collection).map(|c| &c.label);
        let held = m.names_users.iter().find(|c| c.collection == collection).map(|c| &c.label);
        kept.into_iter().chain(held).find(|label| !label.trim().is_empty())
    });
    said.cloned().unwrap_or_else(|| in_words(collection))
}

/// An id as words: `tag_follows` is `Tag follows`.
pub fn in_words(id: &str) -> String {
    let words = id.split(['_', '-', '.']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The parts there are of `t`.
pub fn all(t: &Taken) -> Vec<DataPart> {
    let own = OWN.into_iter().zip([t.settings.settings.len(), t.places.len(), t.tags.len()]);
    let own = own.map(|((id, label), things)| DataPart {
        id: id.into(),
        label: label.into(),
        plugin: None,
        things: things as u64,
    });
    let mut things: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    for h in &t.held {
        *things.entry((&h.plugin, &h.collection)).or_default() += h.documents.unsigned_abs();
    }
    for (plugin, r) in t.records.iter().flat_map(|(plugin, all)| all.iter().map(move |r| (plugin, r))) {
        *things.entry((plugin, &r.collection)).or_default() += 1;
    }
    let kept = things.into_iter().map(|((plugin, collection), things)| {
        let manifest = t.manifests.get(plugin);
        DataPart {
            id: id_of(plugin, collection),
            label: label(manifest, collection),
            plugin: Some(manifest.map_or_else(|| plugin.to_owned(), |m| m.name.clone())),
            things,
        }
    });
    own.chain(kept).filter(|p| p.things > 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_left_out_leaves_out_what_it_keeps_later_too() {
        let out = LeaveOut::of(["arcade".into(), " notes/drafts ".into(), String::new(), "x".repeat(201)]);
        assert_eq!(out.0.len(), 2);
        assert!(out.collection("arcade", "saves") && out.collection("arcade", "added_later"));
        assert!(out.collection("notes", "drafts") && !out.collection("notes", "kept"));
        assert!(!out.has(PLACES));
    }

    #[test]
    fn an_id_with_no_label_is_said_in_words() {
        assert_eq!(in_words("tag_follows"), "Tag follows");
        assert_eq!(in_words("été-notes"), "Été notes");
        assert_eq!(in_words(""), "");
    }
}
