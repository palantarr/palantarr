//! Which live plugins are on, and why one isn't. A plugin offering services
//! is on while it's on for any of them ([`crate::providers`]); one offering
//! none has a switch of its own, kept as theirs are. Until an admin says,
//! either is on if it has the deployment's word or was installed here (see
//! `AppState::admitted`), and off otherwise.

use std::{collections::HashMap, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_api::{PluginSwitch, ProviderPref};
use palantarr_store::Store;

use crate::{
    api::{AppState, error},
    registry::Plugin,
    sent::Sent,
    users::{Can, ToManagePlugins},
};

/// The switches of the plugins offering no service, those an admin set.
const KEY: &str = "plugins:switched";

/// Where a plugin that offers services is switched.
const PROVIDERS: &str = "under Settings → Providers";

/// Where one that offers none is.
const DETAILS: &str = "in its details on Plugins";

/// Why a plugin is off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Off {
    /// Why, and where it's turned on.
    pub why: String,
    /// It waits for an admin's word: none has switched it.
    pub waiting: bool,
}

/// A live plugin, and whether it's on.
pub struct Switched {
    pub plugin: Arc<Plugin>,
    /// None: it's on.
    pub off: Option<Off>,
}

impl Switched {
    /// Its own switch, if it has one: it offers no service.
    pub fn switch(&self) -> Option<bool> {
        self.plugin.manifest.offers.is_empty().then_some(self.off.is_none())
    }
}

/// What an admin said of plugins, for a service or of those offering none:
/// none while it can't be read, which is logged.
type Said = Option<Vec<ProviderPref>>;

fn read(prefs: palantarr_store::Result<Vec<ProviderPref>>, of: &str) -> Said {
    prefs.inspect_err(|e| tracing::error!(error = %e, %of, "which plugins are on can't be read: none is")).ok()
}

/// Every live plugin, each on or off, and why.
pub async fn all(s: &AppState) -> Vec<Switched> {
    let live = s.registry.live();
    let own = match live.iter().any(|p| p.manifest.offers.is_empty()) {
        true => read(s.store.instance_setting_as(KEY).await.map(Option::unwrap_or_default), "plugins"),
        false => Some(vec![]),
    };
    let mut services: HashMap<String, Said> = HashMap::new();
    for offer in live.iter().flat_map(|p| &p.manifest.offers) {
        if !services.contains_key(&offer.capability) {
            let said = read(crate::providers::prefs(s, &offer.capability).await, &offer.capability);
            services.insert(offer.capability.clone(), said);
        }
    }
    live.into_iter()
        .map(|plugin| {
            let offers = &plugin.manifest.offers;
            let off = match offers.is_empty() {
                true => off(&plugin, &[&own], s.admitted(&plugin), DETAILS),
                false => {
                    let of: Vec<&Said> = offers.iter().map(|o| &services[&o.capability]).collect();
                    off(&plugin, &of, s.admitted(&plugin), PROVIDERS)
                }
            };
            Switched { plugin, off }
        })
        .collect()
}

/// Why `p` is off, by what's said of it for each thing it's switched for:
/// on if it is for any. What nobody has said is as it's `admitted`.
fn off(p: &Plugin, said: &[&Said], admitted: bool, turned_on: &str) -> Option<Off> {
    let of = |prefs: &Vec<ProviderPref>| prefs.iter().find(|x| x.plugin == p.manifest.id).map(|x| x.enabled);
    let answers: Vec<Option<bool>> = said.iter().filter_map(|s| s.as_ref().map(of)).collect();
    if answers.iter().any(|on| on.unwrap_or(admitted)) {
        return None;
    }
    if answers.len() < said.len() {
        return Some(Off { why: "Off: whether it's on can't be read (see the server log).".into(), waiting: false });
    }
    let waiting = !admitted && answers.iter().all(Option::is_none);
    let why = match (waiting, p.taken()) {
        // Its one user turns it on: there's no admin to ask.
        (true, true) => format!(
            "Off on this device until you turn it on {turned_on}. It came from your server and offers something to \
             other plugins, which starts off."
        ),
        (false, true) => format!("It's switched off on this device. Turn it on again {turned_on}."),
        (true, false) => format!(
            "Off until an admin turns it on {turned_on}. One the deployment doesn't run, and that wasn't installed \
             from palantarr, starts off."
        ),
        (false, false) => format!("An admin switched it off. It's turned on again {turned_on}."),
    };
    Some(Off { why, waiting })
}

/// `PUT /api/v1/plugins/{id}/switch` (admins): turns a live plugin that
/// offers no service on or off.
pub async fn put(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(id): Path<String>,
    Sent(PluginSwitch { enabled }): Sent<PluginSwitch>,
) -> Response {
    let Some(p) = s.registry.find(&id) else {
        return error(StatusCode::NOT_FOUND, format!("no live plugin {id}"));
    };
    if !p.manifest.offers.is_empty() {
        return error(StatusCode::CONFLICT, format!("{id} is switched for each service it offers, {PROVIDERS}"));
    }
    let kept = change(&s.store, |said| {
        said.retain(|x| x.plugin != id);
        said.push(ProviderPref { plugin: id.clone(), enabled });
    });
    if let Err(e) = kept.await {
        tracing::error!(plugin = %id, error = %e, "couldn't save whether a plugin is on");
        return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
    }
    crate::telemetry::audit(&admin.id, "plugin.switch", "plugin", &id, &format!("enabled={enabled}"));
    Json(PluginSwitch { enabled }).into_response()
}

/// Forgets what was said of `id`: whoever registers by it next isn't the
/// one an admin turned on.
pub(crate) async fn forget(store: &Store, id: &str) -> palantarr_store::Result<()> {
    change(store, |said| said.retain(|x| x.plugin != id)).await
}

async fn change(store: &Store, change: impl FnOnce(&mut Vec<ProviderPref>)) -> palantarr_store::Result<()> {
    let changed = |said: &mut Vec<ProviderPref>| {
        change(said);
        Ok::<_, std::convert::Infallible>(())
    };
    store.update_instance_setting_as(KEY, changed).await.map(|Ok(())| ())
}
