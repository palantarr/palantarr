//! Generic inter-plugin capability broker and admin grant policy.
//!
//! Plugins declare capabilities they `offers` and `needs` in their manifest.
//! When a plugin calls `POST /api/v1/broker/call` on the plugin port, the core:
//! 1. Verifies the calling plugin declared the capability in `manifest.needs`.
//! 2. Checks an admin approved it: a declared need is refused until then.
//! 3. Selects the plugins serving `(capability, media_type, tag)` ([`serving`]:
//!    offering it, switched on, in the admin's order), excluding the caller
//!    and every plugin answering further up its call, so a call never comes
//!    back round. One not set up is a failure, never called; one whose
//!    offer is `personal` is called only for the user whose account it's on
//!    (`accounts`).
//! 4. Dispatches in `merge`, `one` (fallback in priority order), or `all` mode,
//!    passing payloads through unread and reporting failures alongside answers,
//!    all within one deadline (`AppState::deadline`): a provider not answered
//!    by then is a failure.
//!
//! `GET /api/v1/broker/providers` answers steps 1-3 alone: who a call would
//! go to, none of them called.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures::future::join_all;
use palantarr_api::{BrokerGrantsView, PluginGrantView};
use palantarr_sdk::{
    API_VERSION, BrokerAnswer, BrokerRequest, BrokerResponse, DispatchMode, Failure, NeededCapability,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    api::{AppState, error},
    auth::{PluginCaller, User},
    media::PLUGIN_TIMEOUT,
    registry::Plugin,
    sent::Sent,
    users::{Can, ToManagePlugins},
};

/// The media types a plugin is picked for: every one, or any of some (and
/// so none, of none). "Every one" is said, never implied by an empty list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Types {
    #[default]
    All,
    Any(Vec<String>),
}

impl Types {
    /// `media_type` alone.
    pub fn one(media_type: &str) -> Self {
        Types::Any(vec![media_type.to_owned()])
    }

    /// What a request or a manifest lists, where none listed means every
    /// one (`media_types=`, a need's or an event's media types).
    pub fn listed(media_types: &[String]) -> Self {
        match media_types {
            [] => Types::All,
            some => Types::Any(some.to_vec()),
        }
    }

    /// `media_type`, or every one for none.
    pub fn of(media_type: Option<&str>) -> Self {
        media_type.map_or(Types::All, Types::one)
    }

    /// Those of them in `other` too.
    pub fn within(&self, other: &Types) -> Types {
        match (self, other) {
            (Types::All, all_of) | (all_of, Types::All) => all_of.clone(),
            (Types::Any(some), other) => Types::Any(some.iter().filter(|t| other.has(t)).cloned().collect()),
        }
    }

    /// Whether `media_type` is one of them.
    pub fn has(&self, media_type: &str) -> bool {
        match self {
            Types::All => true,
            Types::Any(types) => types.iter().any(|t| t == media_type),
        }
    }
}

/// The one rule for whether a plugin serves a capability: the priority
/// `manifest` offers `capability` at for any of `types` (an offer of no
/// media types of its own is for the plugin's own) and `tag` when given:
/// its best; none if it doesn't.
pub fn offered(manifest: &palantarr_sdk::Manifest, capability: &str, types: &Types, tag: Option<&str>) -> Option<i32> {
    match types {
        Types::All => manifest.offer(capability, None, tag),
        Types::Any(types) => types.iter().filter_map(|t| manifest.offer(capability, Some(t), tag)).min(),
    }
}

/// Selects live offering plugins matching `(capability, types, tag)`
/// ([`offered`]), excluding those in `chain` (the caller and whoever is
/// answering further up), ordered by `(best_priority, plugin_id)`. Set up
/// or not, switched on or off: [`serving`] is who's asked.
pub fn select_providers(
    live: Vec<Arc<Plugin>>,
    chain: &[&str],
    capability: &str,
    types: &Types,
    tag: Option<&str>,
) -> Vec<Arc<Plugin>> {
    let mut matched: Vec<(i32, Arc<Plugin>)> = live
        .into_iter()
        .filter(|p| !chain.contains(&p.manifest.id.as_str()))
        .filter_map(|p| {
            let best_priority = offered(&p.manifest, capability, types, tag)?;
            Some((best_priority, p))
        })
        .collect();
    matched.sort_by(|(pa, a), (pb, b)| pa.cmp(pb).then_with(|| a.manifest.id.cmp(&b.manifest.id)));
    matched.into_iter().map(|(_, p)| p).collect()
}

/// The live plugins [`select_providers`] finds that the admin hasn't
/// switched off, in the admin's order, set up or not. While the order
/// can't be read, none: each a failure saying so.
pub async fn switched_on(
    s: &AppState,
    chain: &[&str],
    capability: &str,
    types: &Types,
    tag: Option<&str>,
) -> Result<Vec<Arc<Plugin>>, Vec<Failure>> {
    let matched = select_providers(s.registry.live(), chain, capability, types, tag);
    crate::providers::ordered(s, capability, matched).await
}

/// Who serves a capability: [`switched_on`], split by whether each is set up.
#[derive(Debug, Default)]
pub struct Serving {
    /// Set up: these are asked, in this order.
    pub ready: Vec<Arc<Plugin>>,
    /// Not set up (see `Plugin::unconfigured`), each with why: never asked.
    pub unready: Vec<(Arc<Plugin>, String)>,
}

impl Serving {
    /// Those not set up, as failures.
    pub fn unready_failures(&self) -> Vec<Failure> {
        self.unready.iter().map(|(p, why)| Failure::not_set_up(p.manifest.id.clone(), why.clone())).collect()
    }
}

/// The plugins that serve `capability` for any of `types` (and `tag`):
/// every place that picks plugins to call picks them here. Live, offering
/// it ([`offered`]), not in `chain`, switched on, in the admin's order;
/// those not set up apart. While the order can't be read, none: each a
/// failure saying so.
pub async fn serving(
    s: &AppState,
    chain: &[&str],
    capability: &str,
    types: &Types,
    tag: Option<&str>,
) -> Result<Serving, Vec<Failure>> {
    let mut serving = Serving::default();
    for p in switched_on(s, chain, capability, types, tag).await? {
        match p.unconfigured() {
            Some(why) => serving.unready.push((p, why)),
            None => serving.ready.push(p),
        }
    }
    Ok(serving)
}

/// Whether `plugin` is one [`serving`] asks for `capability` (for any of
/// `types`): live, offering it, switched on and set up. Not while the
/// order can't be read.
pub async fn serves(s: &AppState, plugin: &str, capability: &str, types: &Types) -> bool {
    serving(s, &[], capability, types, None).await.is_ok_and(|on| on.ready.iter().any(|p| p.manifest.id == plugin))
}

/// The live plugins that are on ([`crate::switches`]). One off adds
/// nothing to the app and is never asked for it. Set up or not.
pub async fn on(s: &AppState) -> Vec<Arc<Plugin>> {
    crate::switches::all(s).await.into_iter().filter(|p| p.off.is_none()).map(|p| p.plugin).collect()
}

/// Whether `consumer` may use `capability` (for `media_type`) on its own
/// account: it declared the need, for that media type, and an admin
/// approved it. The need it declared.
pub async fn approved_need(
    s: &AppState,
    consumer: &Plugin,
    capability: &str,
    media_type: Option<&str>,
) -> Result<NeededCapability, Box<Response>> {
    let id = &consumer.manifest.id;
    let Some(need) = consumer.manifest.needs.iter().find(|n| n.capability == capability) else {
        tracing::warn!(consumer = %id, %capability, "call refused: undeclared need");
        return Err(Box::new(error(
            StatusCode::FORBIDDEN,
            format!("{id} did not declare capability {capability:?} in manifest.needs"),
        )));
    };
    if !need.media_types.is_empty() && !media_type.is_some_and(|mt| need.media_types.iter().any(|m| m == mt)) {
        return Err(Box::new(error(
            StatusCode::FORBIDDEN,
            format!("{id} only declared {capability:?} for media types {:?}, not {media_type:?}", need.media_types),
        )));
    }
    // Only what an admin approved.
    let decision = s.store.capability_grant(id, capability).await.map_err(|e| {
        tracing::error!(error = %e, "capability grant lookup");
        Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log"))
    })?;
    if decision == Some(true) {
        return Ok(need.clone());
    }
    let why = match decision {
        Some(false) => format!("an admin revoked {id}'s use of {capability:?}"),
        _ => format!("{id} isn't approved to use {capability:?}: an admin approves it on the Plugins page"),
    };
    tracing::warn!(consumer = %id, %capability, %why, "call refused: not approved");
    Err(Box::new(crate::api::refused(capability.to_owned(), why)))
}

/// The live plugins, other than `consumer`, offering what `need` asks for
/// (for any of its media types; every one, for none).
pub fn providers_of(live: &[Arc<Plugin>], consumer: &str, need: &NeededCapability) -> Vec<String> {
    let types = Types::listed(&need.media_types);
    select_providers(live.to_vec(), &[consumer], &need.capability, &types, None)
        .iter()
        .map(|p| p.manifest.id.clone())
        .collect()
}

/// One call: its answer read within `budget`, if it's one of several.
async fn invoke_one(
    s: &AppState,
    provider: &Plugin,
    capability: &str,
    payload: &Value,
    user: Option<&User>,
    chain: &str,
    budget: Option<&crate::body::Budget>,
) -> Result<Value, crate::body::CallFailed> {
    let url =
        format!("{}/{API_VERSION}/capabilities/{}", provider.url, palantarr_sdk::http::encode_component(capability));
    let req = match user {
        Some(user) => crate::media::Who { http: s.registry.http(), user, grants: &s.grants }.request_to(
            reqwest::Method::POST,
            provider,
            &url,
        ),
        None => provider.call(s.registry.http(), reqwest::Method::POST, &url).timeout(PLUGIN_TIMEOUT),
    }
    .header(palantarr_sdk::CHAIN_HEADER, chain)
    .json(payload);
    let label = crate::telemetry::capability_label(&provider.manifest, capability);
    crate::media::sent(provider.manifest.id.clone(), label, Some(capability.to_owned()), req, budget.cloned()).await
}

/// `POST /api/v1/broker/call` (plugin port): brokers a generic capability call
/// from one plugin to matching offering plugins.
pub async fn call(
    caller: PluginCaller,
    State(s): State<AppState>,
    headers: HeaderMap,
    user: Result<User, Response>,
    Json(req): Json<BrokerRequest>,
) -> Response {
    if !palantarr_sdk::is_capability_name(&req.capability) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("invalid capability {:?}", req.capability));
    }
    let consumer = match calling(&s, &caller) {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    // For a user, with a grant: who they are as the plugin may act for them
    // (`auth::User`), passed on as given.
    let acting_user = match crate::auth::acting_for(&headers, user) {
        Some(Ok(user)) => Some(user),
        Some(Err(refused)) => return refused,
        None => None,
    };

    let need = match approved_need(&s, &consumer, &req.capability, req.media_type.as_deref()).await {
        Ok(need) => need,
        Err(refused) => return *refused,
    };

    let sent = headers.get(palantarr_sdk::CHAIN_HEADER).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let chain: Vec<&str> =
        sent.split(',').map(str::trim).filter(|id| !id.is_empty()).chain([caller.plugin.as_str()]).collect();
    // A call names its media type, or is for every one.
    let types = Types::of(req.media_type.as_deref());
    let Ok(mut serving) = serving(&s, &chain, &req.capability, &types, req.tag.as_deref()).await else {
        return order_unreadable();
    };
    let chain = chain.join(",");
    // The one it named, if it named one.
    if let Some(want) = req.plugin.as_deref() {
        serving.ready.retain(|p| p.manifest.id == want);
        serving.unready.retain(|(p, _)| p.manifest.id == want);
    }
    let deadline = s.deadline();
    let mut answers = Vec::new();
    let mut failures = serving.unready_failures();
    let (providers, unread) =
        crate::accounts::asked_for(&s, &req.capability, acting_user.as_ref(), serving.ready).await;
    failures.extend(unread);

    match need.mode {
        DispatchMode::One => {
            for p in &providers {
                let asked = invoke_one(&s, p, &req.capability, &req.payload, acting_user.as_ref(), &chain, None);
                match deadline.within(asked).await {
                    Ok(payload) => {
                        answers.push(BrokerAnswer { plugin: p.manifest.id.clone(), payload });
                        break;
                    }
                    Err(e) => {
                        tracing::warn!(
                            consumer = %caller.plugin,
                            provider = %p.manifest.id,
                            capability = %req.capability,
                            error = %e,
                            "broker one-mode attempt failed; trying fallback"
                        );
                        failures.push(e.of(p.manifest.id.clone()));
                    }
                }
            }
        }
        DispatchMode::Merge | DispatchMode::All => {
            let ready = &providers;
            // Together, what one answer may be: the merged answer is one.
            let budget = crate::body::Budget::new(crate::body::PLUGIN_ANSWER_MAX);
            let user = acting_user.as_ref();
            let results = join_all(ready.iter().map(|p| {
                deadline.within(invoke_one(&s, p, &req.capability, &req.payload, user, &chain, Some(&budget)))
            }))
            .await;
            for (p, res) in ready.iter().zip(results) {
                match res {
                    Ok(payload) => answers.push(BrokerAnswer { plugin: p.manifest.id.clone(), payload }),
                    Err(e) => {
                        tracing::warn!(
                            consumer = %caller.plugin,
                            provider = %p.manifest.id,
                            capability = %req.capability,
                            error = %e,
                            "broker fan-out call failed"
                        );
                        failures.push(e.of(p.manifest.id.clone()));
                    }
                }
            }
        }
    }

    Json(BrokerResponse { answers, failures }).into_response()
}

#[derive(Deserialize)]
pub struct ProvidersQuery {
    capability: String,
    /// `media_types=a,b`, as the merged views take it: none, every one.
    #[serde(default, deserialize_with = "crate::media::comma_separated")]
    media_types: Vec<String>,
}

/// The live plugin a plugin-port call comes from: refused when it isn't
/// registered.
pub(crate) fn calling(s: &AppState, caller: &PluginCaller) -> Result<Arc<Plugin>, Box<Response>> {
    s.registry
        .find(&caller.plugin)
        .ok_or_else(|| Box::new(error(StatusCode::UNAUTHORIZED, "calling plugin is not registered")))
}

/// `GET /api/v1/broker/providers` (plugin port): the plugins a call of the
/// capability (for any of the media types) would go to, in the order
/// they'd be asked, none of them called; refused as the call would be,
/// for each media type.
pub async fn providers(
    caller: PluginCaller,
    State(s): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<ProvidersQuery>,
) -> Response {
    let consumer = match calling(&s, &caller) {
        Ok(p) => p,
        Err(refused) => return *refused,
    };
    let each: Vec<Option<&str>> = match q.media_types.as_slice() {
        [] => vec![None],
        types => types.iter().map(|t| Some(t.as_str())).collect(),
    };
    for t in each {
        if let Err(refused) = approved_need(&s, &consumer, &q.capability, t).await {
            return *refused;
        }
    }
    let types = Types::listed(&q.media_types);
    let Ok(serving) = serving(&s, &[caller.plugin.as_str()], &q.capability, &types, None).await else {
        return order_unreadable();
    };
    Json(serving.ready.iter().map(|p| p.manifest.id.clone()).collect::<Vec<_>>()).into_response()
}

/// The admin's provider order can't be read: no provider is asked.
pub(crate) fn order_unreadable() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "the provider order can't be read: see the server log")
}

// ── Admin approval endpoints (UI port) ───────────────────────────────

pub(crate) fn grant_routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/api/v1/broker/grants", axum::routing::get(list_grants))
        .route("/api/v1/broker/grants/{consumer}/{capability}", axum::routing::put(set_grant))
}

/// `GET /api/v1/broker/grants` (admins): every live plugin's declared
/// capability needs and acting permissions, with what's approved.
async fn list_grants(_: Can<ToManagePlugins>, State(s): State<AppState>) -> Response {
    let stored = match s.store.all_capability_grants().await {
        Ok(g) => g,
        Err(e) => {
            tracing::error!(error = %e, "list capability grants");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };
    let live = s.registry.live();
    let mut grants = Vec::new();
    for p in &live {
        for need in &p.manifest.needs {
            let approved = stored
                .iter()
                .find(|g| g.consumer == p.manifest.id && g.capability == need.capability)
                .map(|g| g.approved);
            grants.push(PluginGrantView {
                consumer: p.manifest.id.clone(),
                consumer_name: p.manifest.name.clone(),
                capability: need.capability.clone(),
                media_types: need.media_types.clone(),
                reason: need.reason.clone(),
                required: need.required,
                mode: need.mode,
                approved,
                effective_allowed: approved == Some(true),
                providers: providers_of(&live, &p.manifest.id, need),
                path: None,
                download: None,
                files: None,
                package: None,
            });
        }
    }
    // What each plugin asks to act with, beyond a user's everyday
    // permissions, the events it hears, its viewers' threads, the
    // programs it runs, and the files it needs.
    let apps = s.launcher.as_ref().is_some_and(crate::launcher::Launcher::starts_apps);
    for p in &live {
        let m = &p.manifest;
        let acts = m.acts_with.iter().map(|a| (crate::users::acts_with_grant(a), format!("acts for you with {a}")));
        let hears = m.subscriptions.iter().map(|pattern| {
            let what = if pattern == "*" { "every event".to_owned() } else { format!("{pattern} events") };
            (crate::events::hears_grant(pattern), format!("hears {what}, with what they carry"))
        });
        let threads = m.viewers.iter().filter(|v| v.threads).map(|v| {
            (crate::contributions::threads_grant(&v.id), format!("gives {} threads, {WITH_THREADS}", v.label))
        });
        grants.extend(
            acts.chain(hears).chain(threads).map(|(capability, reason)| asked_of(p, capability, reason, &stored)),
        );
        let (os, arch) = crate::program_downloads::this_machine();
        grants.extend(m.programs.iter().map(|x| PluginGrantView {
            download: x.source_for(os, arch).filter(|_| !apps).cloned(),
            package: x.android.as_ref().filter(|_| apps).map(|a| a.package.clone()),
            ..asked_of(p, crate::programs::runs_grant(&x.name), x.purpose.clone(), &stored)
        }));
        grants.extend(m.file_sets.iter().map(|x| {
            let grant = asked_of(p, crate::file_sets::fetches_grant(&x.name), x.purpose.clone(), &stored);
            crate::file_sets::shown(x, grant, &stored)
        }));
    }
    Json(BrokerGrantsView { grants, launcher: s.launcher.is_some(), apps }).into_response()
}

/// What an admin approves with a viewer's threads.
const WITH_THREADS: &str = "and with them a precise clock, which an attack on the browser itself could use; not all a \
                            framed screen sends can be blocked";

/// `p`'s approval `capability`, asked for `reason`, as `stored` has it.
fn asked_of(
    p: &Plugin,
    capability: String,
    reason: String,
    stored: &[palantarr_store::broker_grants::CapabilityGrant],
) -> PluginGrantView {
    let g = stored.iter().find(|g| g.consumer == p.manifest.id && g.capability == capability);
    let approved = g.map(|g| g.approved);
    PluginGrantView {
        consumer: p.manifest.id.clone(),
        consumer_name: p.manifest.name.clone(),
        capability,
        media_types: vec![],
        reason: Some(reason),
        required: false,
        mode: Default::default(),
        approved,
        effective_allowed: approved == Some(true),
        providers: vec![],
        path: g.and_then(|g| g.program.as_ref()).map(|a| a.path.clone()).filter(|at| !at.is_empty()),
        download: None,
        files: None,
        package: None,
    }
}

/// Every grant `manifest` asks an admin for: its acting permissions, the
/// capabilities it needs and the events it hears.
pub fn asked(manifest: &palantarr_sdk::Manifest) -> impl Iterator<Item = String> + '_ {
    manifest
        .acts_with
        .iter()
        .map(|p| crate::users::acts_with_grant(p))
        .chain(manifest.needs.iter().map(|n| n.capability.clone()))
        .chain(manifest.subscriptions.iter().map(|p| crate::events::hears_grant(p)))
}

/// A grant's name: a capability, or a subscription's (`hears.<pattern>`).
fn is_grant_name(name: &str) -> bool {
    palantarr_sdk::is_capability_name(name)
        || name.strip_prefix(palantarr_sdk::Manifest::HEARS_APPROVAL).is_some_and(palantarr_sdk::is_event_pattern)
}

#[derive(Deserialize)]
pub struct GrantBody {
    /// `Some(true)` approve, `Some(false)` revoke/deny, `None` clear override.
    #[serde(deserialize_with = "crate::sent::or_null")]
    pub approved: Option<bool>,
    /// Approving a program (`runs.<program>`): its path on this machine.
    #[serde(default)]
    pub path: Option<String>,
}

/// `PUT /api/v1/broker/grants/{consumer}/{capability}` (admins): approves,
/// revokes, or resets an inter-plugin capability grant.
async fn set_grant(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path((consumer, capability)): Path<(String, String)>,
    Sent(body): Sent<GrantBody>,
) -> Response {
    if !is_grant_name(&capability) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("invalid capability {:?}", capability));
    }
    if body.approved == Some(true) && !crate::users::may_approve(&admin, &capability) {
        return error(StatusCode::FORBIDDEN, format!("you can't approve {capability}: you don't hold it"));
    }
    let effective_allowed = body.approved == Some(true);
    let program = capability.strip_prefix(palantarr_sdk::Manifest::RUNS_APPROVAL).filter(|_| effective_allowed);
    let set = capability.strip_prefix(palantarr_sdk::Manifest::FETCHES_APPROVAL);
    let pinned = match (program, set.filter(|_| effective_allowed)) {
        (Some(program), _) => Some(crate::programs::approval(&s, &consumer, program, body.path.as_deref()).await),
        (_, Some(set)) => Some(crate::file_sets::approval(&s, &consumer, set).await),
        _ => None,
    };
    let saved = match pinned {
        Some(Ok(approval)) => {
            s.store.approve_program(&consumer, &capability, &approval).await.map(|()| Some(approval.path))
        }
        Some(Err(refused)) => return *refused,
        None => s.store.set_capability_grant(&consumer, &capability, body.approved).await.map(|()| None),
    };
    let path = match saved {
        Ok(path) => path,
        Err(e) => {
            tracing::error!(%consumer, %capability, error = %e, "save capability grant");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log");
        }
    };
    if let Some(set) = set.filter(|_| !effective_allowed) {
        s.file_sets.forget(&consumer, Some(set)).await;
    }
    crate::telemetry::audit(
        &admin.id,
        "broker.grant",
        "plugin",
        &format!("{consumer}:{capability}"),
        &format!("approved={:?} effective={effective_allowed} path={path:?}", body.approved),
    );
    Json(serde_json::json!({
        "consumer": consumer,
        "capability": capability,
        "approved": body.approved,
        "effective_allowed": effective_allowed,
        "path": path,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use palantarr_sdk::{Manifest, OfferedCapability};

    use super::*;

    fn plugin(id: &str, offers: Vec<OfferedCapability>) -> Arc<Plugin> {
        Arc::new(Plugin {
            url: format!("http://{id}:8080"),
            manifest: Manifest { id: id.into(), name: id.into(), version: "1".into(), offers, ..Default::default() },
            last_seen: Instant::now(),
            key: "k".into(),
            settings: Default::default(),
            install: None,
        })
    }

    #[test]
    fn selects_and_sorts_providers_by_priority_then_id_and_excludes_caller() {
        let live = vec![
            plugin("caller", vec![OfferedCapability::new("indexer.search").priority(-10)]),
            plugin(
                "idx-b",
                vec![OfferedCapability::new("indexer.search").media_type("movie").tag("torrent").priority(5)],
            ),
            plugin("idx-a", vec![OfferedCapability::new("indexer.search").tag("torrent").priority(5)]),
            plugin(
                "idx-fast",
                vec![OfferedCapability::new("indexer.search").media_type("movie").tag("nzb").priority(1)],
            ),
            plugin("idx-books", vec![OfferedCapability::new("indexer.search").media_type("book").priority(0)]),
        ];

        // Global movie search: idx-fast (prio 1), idx-a (prio 5, global media_type), idx-b (prio 5); caller and idx-books excluded.
        let ids = |types: &[&str], tag| -> Vec<String> {
            let types = match types {
                [] => Types::All,
                some => Types::Any(some.iter().map(|t| (*t).to_owned()).collect()),
            };
            select_providers(live.clone(), &["caller"], "indexer.search", &types, tag)
                .into_iter()
                .map(|p| p.manifest.id.clone())
                .collect()
        };
        assert_eq!(ids(&["movie"], None), vec!["idx-fast", "idx-a", "idx-b"]);

        // Tag-filtered movie search: only torrent providers
        assert_eq!(ids(&["movie"], Some("torrent")), vec!["idx-a", "idx-b"]);

        // Any of several media types, each at its best priority; all.
        assert_eq!(ids(&["book", "movie"], None), vec!["idx-books", "idx-fast", "idx-a", "idx-b"]);
        assert_eq!(ids(&["book"], None), vec!["idx-books", "idx-a"]);
        assert_eq!(ids(&[], None), vec!["idx-books", "idx-fast", "idx-a", "idx-b"]);
        // Any of none is none.
        let none = select_providers(live.clone(), &[], "indexer.search", &Types::Any(vec![]), None);
        assert!(none.is_empty());
    }
}
