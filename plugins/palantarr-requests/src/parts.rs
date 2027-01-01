//! Asking for part of a title: which parts there are, as the plugin asked
//! says (`request.parts`), those picked held to them and named for whoever
//! decides, and whether a request that stands covers them.

use palantarr_sdk::{
    AppRequest, BrokerRequest, ItemPart, ItemRef, RequestParts, StoredDoc,
    runtime::{Host, PluginError},
    service,
};
use serde_json::{Value, json};

use crate::Requests;
use crate::record::{Record, Status};
use crate::routes::ItemNamed;
use crate::store::{load, the_host};

/// A part of a title, by its id: the ids of the parts it's in, outermost
/// first, and its name with theirs (`Season 1, Episode 2`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    id: String,
    within: Vec<String>,
    name: String,
}

/// The parts picked of a title; none, all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Picked(Vec<Part>);

impl Picked {
    /// `asked`, held to the title's `parts`: each once, one within another
    /// asked for left out. One that isn't among them is said.
    fn of(parts: &[ItemPart], asked: &[String]) -> Result<Self, String> {
        let mut known = vec![];
        flatten(parts, None, &mut known);
        if let Some(unknown) = asked.iter().find(|a| !known.iter().any(|p| p.id == **a)) {
            return Err(format!("it has no part {unknown:?}"));
        }
        known.retain(|p| asked.contains(&p.id) && !p.within.iter().any(|w| asked.contains(w)));
        Ok(Picked(known))
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        self.0.iter().map(|p| p.id.clone()).collect()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.0.iter().map(|p| p.name.clone()).collect()
    }

    /// Whether a request for `parts` (none, all of the title) is for these
    /// too.
    fn covered_by(&self, parts: &[String]) -> bool {
        let covered = |p: &Part| parts.contains(&p.id) || p.within.iter().any(|w| parts.contains(w));
        parts.is_empty() || (!self.0.is_empty() && self.0.iter().all(covered))
    }
}

/// `parts` and those in them, in order, each after the one it's in.
fn flatten(parts: &[ItemPart], within: Option<&Part>, out: &mut Vec<Part>) {
    for p in parts {
        let part = Part {
            id: p.id.clone(),
            within: within.map(|w| w.within.iter().chain([&w.id]).cloned().collect()).unwrap_or_default(),
            name: within.map(|w| format!("{}, ", w.name)).unwrap_or_default() + &own_name(p),
        };
        out.push(part.clone());
        flatten(&p.parts, Some(&part), out);
    }
}

/// A part's name by its kind and number (`Season 1`), else as its plugin
/// labels it, else its id.
fn own_name(p: &ItemPart) -> String {
    let kind = p.kind.as_deref().map(str::trim).filter(|k| !k.is_empty());
    let numbered = p.number.map(|n| n.to_string()).or(p.position.map(|n| n.to_string()));
    if let (Some(kind), Some(n)) = (kind, numbered) {
        let (first, rest) = kind.split_at(kind.chars().next().map_or(0, char::len_utf8));
        return format!("{}{rest} {n}", first.to_uppercase());
    }
    if p.label.trim().is_empty() { p.id.clone() } else { p.label.trim().to_owned() }
}

/// The parts of `item` that `plugin` takes requests for by themselves;
/// refused by one that takes whole titles only.
async fn offered(h: &Host, plugin: &str, item: &ItemRef) -> Result<Vec<ItemPart>, PluginError> {
    let takers = h.providers(service::REQUEST_PARTS, Some(&item.media_type)).await.map_err(PluginError::upstream)?;
    if !takers.iter().any(|t| t == plugin) {
        return Err(PluginError::BadRequest(format!("{plugin} takes requests for whole titles only")));
    }
    let whole = ItemRef { parts: vec![], ..item.clone() };
    let asked =
        BrokerRequest::new(service::REQUEST_PARTS).plugin(plugin).media_type(&item.media_type).payload(json!(whole));
    let said = h.call_capability(&asked).await.map_err(PluginError::upstream)?;
    if let Some(f) = said.failures.first() {
        return Err(PluginError::Upstream(format!("{}: {}", f.plugin, f.error)));
    }
    let answer = said.answers.into_iter().next().map(|a| a.payload).unwrap_or_default();
    let known: RequestParts = serde_json::from_value(answer).map_err(PluginError::upstream)?;
    Ok(known.parts)
}

/// The parts `item` asks `plugin` for, held to those there are.
pub(crate) async fn picked(h: &Host, plugin: &str, item: &ItemRef) -> Result<Picked, PluginError> {
    if item.parts.is_empty() {
        return Ok(Picked::default());
    }
    Picked::of(&offered(h, plugin, item).await?, &item.parts).map_err(PluginError::BadRequest)
}

/// `owner`'s request that stands (not turned down or failed) for `item` of
/// `plugin`, or for more of it than `picked`: asked by `kept`'s key, or
/// another.
pub(crate) async fn standing(
    h: &Host,
    kept: Option<&StoredDoc<Record>>,
    (owner, plugin, item): (&str, &str, &ItemRef),
    picked: &Picked,
) -> Result<Option<StoredDoc<Record>>, PluginError> {
    let stands = |r: &Record| !matches!(r.status, Status::Declined | Status::Failed);
    if let Some(d) = kept.filter(|d| stands(&d.value)) {
        return Ok(Some(d.clone()));
    }
    if item.parts.is_empty() {
        return Ok(None);
    }
    let theirs = load(h, &format!("{owner}|{plugin}|")).await?;
    Ok(theirs.into_iter().find(|d| {
        let r = &d.value;
        r.item_id == item.item_id && r.variant == item.variant && stands(r) && picked.covered_by(&r.parts)
    }))
}

impl Requests {
    /// The parts of the item its query names that the user may ask for by
    /// themselves.
    pub(crate) async fn parts(&self, r: &AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let named = |k: &str| r.query.get(k).cloned().unwrap_or_default();
        let of = ItemNamed { plugin: named("plugin"), media_type: named("media_type"), item_id: named("item_id") };
        of.given()?;
        let item = ItemRef::new(of.media_type, of.item_id);
        let h = the_host()?;
        if !h.request_allowed(&of.plugin, &item).await.map_err(PluginError::upstream)? {
            return Err(PluginError::BadRequest(format!("no {} {} here", item.media_type, item.item_id)));
        }
        Ok(json!(RequestParts { parts: offered(&h, &of.plugin, &item).await? }))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn part(id: &str, kind: &str, number: Option<u32>, parts: Vec<ItemPart>) -> ItemPart {
        ItemPart {
            id: id.into(),
            label: format!("{id}'s"),
            kind: Some(kind.into()),
            number,
            parts,
            ..Default::default()
        }
    }

    fn known() -> Vec<ItemPart> {
        vec![
            part("a", "volume", Some(1), vec![part("a1", "issue", Some(1), vec![]), part("a2", "", Some(2), vec![])]),
            part("b", "volume", None, vec![]),
        ]
    }

    fn of(asked: &[&str]) -> Result<Picked, String> {
        Picked::of(&known(), &asked.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn those_picked_are_named_once_each_without_what_is_in_another() {
        let picked = of(&["b", "a1", "a1"]).unwrap();
        assert_eq!(
            (picked.ids(), picked.names()),
            (vec!["a1".into(), "b".into()], vec!["Volume 1, Issue 1".into(), "b's".into()])
        );
        assert_eq!(of(&["a2"]).unwrap().names(), ["Volume 1, a2's"]);
        assert_eq!(of(&["a", "a1"]).unwrap().ids(), ["a"]);
        assert!(of(&["a", "z"]).unwrap_err().contains("\"z\""));
    }

    #[test]
    fn a_request_covers_what_it_asks_for_and_what_is_in_it() {
        let covered = |asked: &[&str], by: &[&str]| {
            of(asked).unwrap().covered_by(&by.iter().map(|b| (*b).to_owned()).collect::<Vec<_>>())
        };
        assert!(covered(&["a1"], &[]) && covered(&["a1"], &["a"]) && covered(&["a1", "b"], &["b", "a"]));
        assert!(!covered(&["a"], &["a1"]) && !covered(&["a1", "b"], &["a"]));
        assert!(covered(&[], &[]) && !covered(&[], &["a"]), "all of it only by all of it");
    }
}
