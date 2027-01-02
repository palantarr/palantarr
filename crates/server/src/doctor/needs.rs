//! What a plugin needs of others (its manifest's required `needs`), as one
//! check a plugin: what's missing, what it's for, and where each is found,
//! set up or turned on.

use std::sync::Arc;

use async_trait::async_trait;
use palantarr_doctor::{Check, CheckResult, Place, Severity};
use palantarr_sdk::NeededCapability;

use crate::{
    api::AppState,
    broker::{Types, select_providers, serving},
    registry::Plugin,
};

/// A plugin's required needs: for each of a need's media types (or for any,
/// if it names none), some plugin serves it (`broker::serving`: offering it,
/// set up and switched on).
pub(super) struct Needs {
    pub plugin: Arc<Plugin>,
    pub state: AppState,
}

impl Needs {
    /// `plugin`'s check, if it has a required need.
    pub fn of(plugin: &Arc<Plugin>, state: &AppState) -> Option<Arc<dyn Check>> {
        let some = plugin.manifest.needs.iter().any(|n| n.required);
        some.then(|| Arc::new(Needs { plugin: plugin.clone(), state: state.clone() }) as Arc<dyn Check>)
    }
}

#[async_trait]
impl Check for Needs {
    fn id(&self) -> String {
        format!("needs:{}", self.plugin.manifest.id)
    }
    fn label(&self) -> String {
        format!("{} needs", self.plugin.manifest.name)
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    async fn run(&self) -> CheckResult {
        let id = self.plugin.manifest.id.as_str();
        let (mut met, mut unmet, mut waiting, mut places) = (vec![], vec![], vec![], vec![]);
        for need in self.plugin.manifest.needs.iter().filter(|n| n.required) {
            let Ok(found) = Found::of(&self.state, id, need).await else {
                return CheckResult::failed("The provider order can't be read: see the server log.");
            };
            match found.missing_for.as_slice() {
                [] => met.push(format!("{}: offered by {}", need.capability, found.ready.join(", "))),
                _ => {
                    unmet.push(found.said(need));
                    places.extend(found.places(need));
                }
            }
            // told: by the store's own check; unread, it isn't said to wait.
            if matches!(self.state.store.capability_grant(id, &need.capability).await, Ok(None)) {
                waiting.push(need.capability.as_str());
            }
        }
        let mut lines = vec![];
        if !unmet.is_empty() {
            lines.push(format!(
                "What {} uses these for doesn't work until a plugin offers them:",
                self.plugin.manifest.name
            ));
        }
        let ok = unmet.is_empty();
        lines.extend(if ok { met } else { unmet });
        if !waiting.is_empty() {
            lines.push(format!("It may not use {} until an admin approves it.", waiting.join(", ")));
            places.push(Place::Permissions { plugin: id.to_owned() });
        }
        let said = lines.join("\n");
        let result = if ok { CheckResult::ok(said) } else { CheckResult::failed(said) };
        let mut once = vec![];
        for place in places {
            if !once.contains(&place) {
                once.push(place);
            }
        }
        result.resolved_at(once)
    }
}

/// Who offers a need, and for which of its media types nobody serves it.
#[derive(Default)]
struct Found {
    /// The names of those serving it.
    ready: Vec<String>,
    /// Its media types nobody serves it for; one empty name for a need of none.
    missing_for: Vec<String>,
    /// For those: who offers it and isn't set up, and who is switched off.
    unready: Vec<Arc<Plugin>>,
    off: Vec<Arc<Plugin>>,
}

impl Found {
    async fn of(s: &AppState, id: &str, need: &NeededCapability) -> Result<Found, ()> {
        // Each media type it names is met on its own; with none, any is.
        let each: Vec<(Types, &str)> = match need.media_types.as_slice() {
            [] => vec![(Types::All, "")],
            types => types.iter().map(|t| (Types::one(t), t.as_str())).collect(),
        };
        let mut found = Found::default();
        for (types, named) in each {
            let serving = serving(s, &[id], &need.capability, &types, None).await.map_err(|_| ())?;
            if serving.ready.is_empty() {
                found.missing_for.push(named.to_owned());
                let offering = select_providers(s.registry.live(), &[id], &need.capability, &types, None);
                for p in offering {
                    let unready = serving.unready.iter().any(|(u, _)| u.manifest.id == p.manifest.id);
                    let list = if unready { &mut found.unready } else { &mut found.off };
                    if !list.iter().any(|had| had.manifest.id == p.manifest.id) {
                        list.push(p);
                    }
                }
            }
            for p in serving.ready.iter().map(|p| &p.manifest.name) {
                if !found.ready.contains(p) {
                    found.ready.push(p.clone());
                }
            }
        }
        Ok(found)
    }

    /// What's missing of `need`, and what the plugin says it's for.
    fn said(&self, need: &NeededCapability) -> String {
        let types = match self.missing_for.as_slice() {
            [none] if none.is_empty() => String::new(),
            types => format!(" for {}", types.join(", ")),
        };
        let named = |ps: &[Arc<Plugin>]| ps.iter().map(|p| p.manifest.name.as_str()).collect::<Vec<_>>().join(", ");
        let why = match (self.unready.as_slice(), self.off.as_slice()) {
            ([], []) => "no plugin here offers it".to_owned(),
            ([], off) => format!("switched off: {}", named(off)),
            (unready, []) => format!("not set up: {}", named(unready)),
            (unready, off) => format!("not set up: {}; switched off: {}", named(unready), named(off)),
        };
        let for_what = need.reason.as_ref().map(|r| format!(" ({r})")).unwrap_or_default();
        format!("{}{types}{for_what}: {why}", need.capability)
    }

    /// Where it's resolved: who offers it, or else the store.
    fn places(&self, need: &NeededCapability) -> Vec<Place> {
        if self.unready.is_empty() && self.off.is_empty() {
            return vec![Place::Store { capability: need.capability.clone() }];
        }
        let settings = self.unready.iter().map(|p| Place::Settings { plugin: p.manifest.id.clone() });
        settings.chain(self.off.iter().map(|p| Place::Plugin { plugin: p.manifest.id.clone() })).collect()
    }
}
