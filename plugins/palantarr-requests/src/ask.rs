//! Asking for an item, and an approver's decision on it: whom a request is
//! for, where it goes, its access, quotas and claim; and the lists of
//! requests.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use chrono::{DateTime, Utc};
use palantarr_sdk::{
    AppRequest, ItemRef, Manifest,
    runtime::{Caller, Expect, Host, PluginError, settings},
    service,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::parts;
use crate::record::{Cover, Record, Shown, Status, key, shown};
use crate::refresh::{Sender, emit_status_events, refresh, send};
use crate::routes::body;
use crate::rules::{PortalConfig, RouteContext, check_quotas, evaluate_access, resolve_target_plugin};
use crate::store::{load, load_config, record_sent, the_host, undone, written};
use crate::{COLLECTION, CONFIG_COLLECTION, CONFIG_KEY, Requests};

#[derive(Deserialize)]
struct NewRequest {
    #[serde(default)]
    plugin: String,
    #[serde(flatten)]
    item: ItemRef,
    title: String,
    #[serde(default)]
    external_ids: BTreeMap<String, String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    on_behalf_of: Option<String>,
    #[serde(default)]
    on_behalf_of_name: Option<String>,
    #[serde(default)]
    on_behalf_of_group: Option<String>,
    #[serde(default)]
    fields: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
pub(crate) struct Act {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) reason: Option<String>,
}

#[derive(Deserialize)]
struct SaveConfig {
    #[serde(default)]
    version: Option<i64>,
    config: PortalConfig,
}

/// Whom a new request is for, and who asked for it when that's someone
/// else.
pub(crate) struct Requester {
    pub(crate) owner: String,
    pub(crate) owner_name: Option<String>,
    pub(crate) owner_group: String,
    pub(crate) requested_by: Option<String>,
}

impl Requester {
    /// `user`, asking for themselves, by their name and group as the server
    /// has them.
    pub(crate) fn themselves(user: &str, name: &str, group: &str) -> Self {
        Requester {
            owner: user.to_owned(),
            owner_name: Some(name.to_owned()).filter(|n| !n.is_empty()),
            owner_group: group.to_owned(),
            requested_by: None,
        }
    }
}

/// A request to open ([`open`]): whom it's for, the plugin asked for (none,
/// or `auto`, for whichever routing picks), the item, and what's shown of
/// it.
pub(crate) struct Opening {
    pub(crate) who: Requester,
    pub(crate) plugin: String,
    pub(crate) item: ItemRef,
    pub(crate) title: String,
    pub(crate) external_ids: BTreeMap<String, String>,
    pub(crate) cover: Option<Cover>,
    pub(crate) fields: BTreeMap<String, Value>,
    /// Said with it from the start: where it came from.
    pub(crate) message: Option<String>,
}

/// Who is opening a request: a user, in their own call (and whether they
/// approve requests), or a follow of theirs, in a job: following in the
/// request mode is its follower's approval.
pub(crate) enum Opener<'a> {
    Caller(&'a Caller),
    Follow,
}

impl Opener<'_> {
    /// The user whose call this is: none for a follow.
    fn caller(&self) -> Option<&Caller> {
        match self {
            Opener::Caller(c) => Some(c),
            Opener::Follow => None,
        }
    }

    /// Whether `owner` may ask for `item` from `plugin`, by their policies:
    /// in their own call, as them; for a follow, on Requests' own account.
    async fn allowed(&self, h: &Host, owner: &str, plugin: &str, item: &ItemRef) -> Result<bool, PluginError> {
        let allowed = match self {
            Opener::Caller(_) => h.request_allowed(plugin, item).await,
            Opener::Follow => h.request_allowed_for(owner, plugin, item).await,
        };
        allowed.map_err(PluginError::upstream)
    }
}

/// Whom `n` is for: caller `c`, or, delegated, the user an approver asks
/// on behalf of, their name and group filled in from the server's users
/// where `n` doesn't give them.
async fn requester(c: &Caller, n: &NewRequest, h: &Host, approver: bool) -> Result<Requester, PluginError> {
    let delegated_to = n.on_behalf_of.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != c.user);
    let Some(target_user) = delegated_to else {
        return Ok(Requester::themselves(&c.user, &c.name, &c.group));
    };
    if !approver {
        return Err(PluginError::Forbidden("only approvers may request on behalf of another user".into()));
    }
    let mut resolved_name = n.on_behalf_of_name.clone().filter(|s| !s.trim().is_empty());
    let mut resolved_group = n.on_behalf_of_group.clone().unwrap_or_default();
    if (resolved_name.is_none() || resolved_group.is_empty())
        && let Ok(list) = h.users().await
        && let Some(u) = list.users.iter().find(|u| u.id.eq_ignore_ascii_case(target_user))
    {
        if resolved_name.is_none() && !u.name.is_empty() {
            resolved_name = Some(u.name.clone());
        }
        if resolved_group.is_empty() {
            resolved_group = u.group.clone();
        }
    }
    Ok(Requester {
        owner: target_user.to_owned(),
        owner_name: resolved_name,
        owner_group: resolved_group,
        requested_by: Some(c.user.clone()),
    })
}

/// The plugin `o` goes to: the one it names, or, when routing rules are
/// set or it names none ("auto"), the one they pick among those the server
/// says take requests for its media type.
async fn target_plugin(h: &Host, config: &PortalConfig, o: &Opening) -> Result<String, PluginError> {
    let requested = o.plugin.trim();
    if config.routing_rules.is_empty() && !requested.is_empty() && !requested.eq_ignore_ascii_case("auto") {
        return Ok(o.plugin.clone());
    }
    let takers = h.providers(service::REQUEST, Some(&o.item.media_type)).await.map_err(PluginError::upstream)?;
    resolve_target_plugin(
        config,
        &takers,
        &RouteContext {
            requested_plugin: &o.plugin,
            media_type: &o.item.media_type,
            variant: o.item.variant.as_deref(),
            user: &o.who.owner,
            group: &o.who.owner_group,
            fields: &o.fields,
        },
    )
    .ok_or_else(|| PluginError::BadRequest(format!("no plugin takes requests for {}", o.item.media_type)))
}

/// The media types the live `plugins` have that someone takes requests
/// for, each with who does, in the admin's order.
async fn taken(h: &Host, plugins: &[Manifest]) -> Result<BTreeMap<String, Vec<String>>, PluginError> {
    let types: BTreeSet<&str> = plugins.iter().flat_map(|m| m.media_types.iter().map(|t| t.id.as_str())).collect();
    let mut taken = BTreeMap::new();
    for t in types {
        let ids = h.providers(service::REQUEST, Some(t)).await.map_err(PluginError::upstream)?;
        if !ids.is_empty() {
            taken.insert(t.to_owned(), ids);
        }
    }
    Ok(taken)
}

/// Who takes requests for part of a `media_type` title; no one, logged,
/// when the server didn't say (the need of it not approved, say): titles
/// are asked for whole.
async fn parts_takers(h: &Host, media_type: &str) -> Vec<String> {
    h.providers(service::REQUEST_PARTS, Some(media_type)).await.unwrap_or_else(|e| {
        palantarr_sdk::log::warn!(media_type = media_type; "titles are asked for whole: {e}");
        vec![]
    })
}

/// Refuses a request for `item` past the rolling-window quotas of `owner`
/// (who, and their group).
async fn within_quotas(
    h: &Host,
    config: &PortalConfig,
    (owner, group): (&str, &str),
    item: &ItemRef,
    now: DateTime<Utc>,
) -> Result<(), PluginError> {
    if config.quotas.is_empty() {
        return Ok(());
    }
    let docs = load(h, &format!("{owner}|")).await?;
    let records: Vec<Record> = docs.into_iter().map(|d| d.value).collect();
    check_quotas(config, &records, &item.media_type, item.variant.as_deref(), group, &item.parts, now)
        .map_err(PluginError::BadRequest)
}

/// Why `c` may not ask for what `r`, a request of theirs from another
/// server, is for: the rules for their group, their policies and their
/// quotas are what [`open`] holds one to.
pub(crate) async fn may_ask_again(h: &Host, c: &Caller, r: &Record) -> Result<(), PluginError> {
    let approver = c.may("approve_requests");
    let (_, config) = load_config(h).await?;
    evaluate_access(&config, &r.media_type, r.variant.as_deref(), &c.group, approver, false)
        .map_err(PluginError::Forbidden)?;
    let item = r.item_ref();
    if !h.request_allowed(&r.plugin, &item).await.map_err(PluginError::upstream)? {
        return Err(PluginError::Forbidden(format!("no {} {} here", r.media_type, r.item_id)));
    }
    match approver {
        true => Ok(()),
        false => within_quotas(h, &config, (&c.user, &c.group), &item, Utc::now()).await,
    }
}

/// Opens the request `o`, as `by` asks it, by the portal's rules: its
/// access and auto-approval by the owner's group, its routing, the owner's
/// policies, the quotas (an approver's own aside), and claimed before it's
/// sent, so it's sent once. One asked already, and not turned down or
/// failed, stands, as does one for more of the item. A follow's goes straight through, approved by its
/// follower, sent in their name; a policy refusing it is `Forbidden`.
pub(crate) async fn open(h: &Host, o: Opening, by: Opener<'_>) -> Result<Shown<Record>, PluginError> {
    let began = Instant::now();
    let caller = by.caller();
    let approver = caller.is_some_and(|c| c.may("approve_requests"));
    let (_, config) = load_config(h).await?;
    let auto = evaluate_access(
        &config,
        &o.item.media_type,
        o.item.variant.as_deref(),
        &o.who.owner_group,
        approver,
        auto_approve(),
    )
    .map_err(PluginError::Forbidden)?;
    let target_plugin = target_plugin(h, &config, &o).await?;

    // What the user couldn't see, they can't ask for (the policies, e.g.
    // age limits / content limits): as if it weren't there.
    if !by.allowed(h, &o.who.owner, &target_plugin, &o.item).await? {
        return Err(match by {
            Opener::Caller(_) => PluginError::BadRequest(format!("no {} {} here", o.item.media_type, o.item.item_id)),
            Opener::Follow => PluginError::Forbidden("not allowed for you, by the policies".into()),
        });
    }

    let picked = parts::picked(h, &target_plugin, &o.item).await?;
    let Opening { who: Requester { owner, owner_name, owner_group, requested_by }, mut item, .. } = o;
    item.parts = picked.ids();
    let k = key(&owner, &target_plugin, &item);
    let existing = h.store().get::<Record>(COLLECTION, &k).await.map_err(PluginError::upstream)?;
    if let Some(d) = parts::standing(h, existing.as_ref(), (&owner, &target_plugin, &item), &picked).await? {
        return Ok(Shown::new(d.key, d.value));
    }

    let now = Utc::now();
    if !approver {
        within_quotas(h, &config, (&owner, &owner_group), &item, now).await?;
    }

    let mut rec = Record {
        owner,
        owner_name,
        requested_by,
        plugin: target_plugin,
        media_type: item.media_type,
        item_id: item.item_id,
        external_ids: o.external_ids,
        variant: item.variant,
        parts: item.parts,
        part_names: picked.names(),
        title: o.title,
        cover: o.cover,
        status: Status::Waiting,
        progress: None,
        message: o.message,
        decided_by: None,
        created_at: now,
        updated_at: now,
    };
    let (sends, decider) = match caller {
        Some(c) if approver => (true, c.user.clone()),
        Some(_) => (auto, "auto".to_owned()),
        None => (true, rec.owner.clone()),
    };
    if sends {
        rec.status = Status::Requested;
        rec.decided_by = Some(decider.clone());
    }
    let expect = existing.as_ref().map_or(Expect::Absent, |d| Expect::Version(d.version));
    // Claim the slot in storage first so concurrent submissions can't
    // double-send the request upstream.
    let claimed = match h.store().put(COLLECTION, &k, &rec, expect).await.map_err(PluginError::upstream)? {
        Ok(v) => v,
        Err(_) => return Err(PluginError::BadRequest("asked twice at once: look again".into())),
    };
    let ms = began.elapsed().as_millis();
    palantarr_sdk::log::info!(request = k, ms = ms; "kept: {}", rec.status.label());
    if sends {
        let sender = if caller.is_some() { Sender::Caller } else { Sender::Owner };
        if let Err(e) = send(h, &k, &mut rec, &decider, sender).await {
            // Refused upstream: restore previous state so nothing is kept.
            let restored = match existing {
                Some(prev) => written(h.store().put(COLLECTION, &k, &prev.value, Expect::Version(claimed)).await),
                None => written(h.store().delete(COLLECTION, &k, Expect::Version(claimed)).await),
            };
            return Err(undone(e, restored));
        }
        record_sent(h, &k, claimed, &mut rec).await?;
    }
    emit_status_events(h, &k, &rec, None, true).await;
    Ok(Shown::new(k, rec))
}

impl Requests {
    pub(crate) async fn mine(&self) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let h = the_host()?;
        let mut docs = load(&h, &format!("{}|", c.user)).await?;
        let failures = refresh(&h, &mut docs).await;
        Ok(json!({
            "requests": shown(docs),
            "failures": failures,
            "can_approve": c.may("approve_requests"),
        }))
    }

    pub(crate) async fn all(&self) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("approve_requests")?;
        let h = the_host()?;
        let mut docs = load(&h, "").await?;
        let failures = refresh(&h, &mut docs).await;
        Ok(json!({ "requests": shown(docs), "failures": failures }))
    }

    /// The plugins taking requests: by id, their names, the media types the
    /// server says they take requests for, and those (`parts`) they take
    /// requests for part of a title of.
    pub(crate) async fn takers(&self) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let h = the_host()?;
        let plugins = h.plugins().await.map_err(PluginError::upstream)?;
        let (mut takers, mut of_parts) =
            (BTreeMap::<String, Vec<String>>::new(), BTreeMap::<String, Vec<String>>::new());
        for (t, ids) in taken(&h, &plugins).await? {
            for id in parts_takers(&h, &t).await {
                of_parts.entry(id).or_default().push(t.clone());
            }
            for id in ids {
                takers.entry(id).or_default().push(t.clone());
            }
        }
        let named: BTreeMap<String, Value> = plugins
            .into_iter()
            .filter_map(|m| {
                let types = takers.remove(&m.id)?;
                let parts = of_parts.remove(&m.id).unwrap_or_default();
                Some((m.id, json!({ "name": m.name, "media_types": types, "parts": parts })))
            })
            .collect();
        Ok(json!(named))
    }

    /// The media types someone takes requests for: what there is to ask for.
    pub(crate) async fn types(&self) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("request")?;
        let h = the_host()?;
        let plugins = h.plugins().await.map_err(PluginError::upstream)?;
        let types: Vec<String> = taken(&h, &plugins).await?.into_keys().collect();
        Ok(json!({ "media_types": types }))
    }

    pub(crate) async fn get_config(&self) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("approve_requests")?;
        let h = the_host()?;
        let (version, config) = load_config(&h).await?;
        Ok(json!({ "version": version, "config": config }))
    }

    pub(crate) async fn save_config(&self, r: &AppRequest) -> Result<Value, PluginError> {
        palantarr_sdk::runtime::require("approve_requests")?;
        let input: SaveConfig = body(r)?;
        let h = the_host()?;
        let expect = match input.version {
            Some(v) if v > 0 => Expect::Version(v),
            _ => Expect::Any,
        };
        match h
            .store()
            .put(CONFIG_COLLECTION, CONFIG_KEY, &input.config, expect)
            .await
            .map_err(PluginError::upstream)?
        {
            Ok(version) => Ok(json!({ "version": version, "config": input.config })),
            Err(_) => Err(PluginError::BadRequest("config changed while editing: reload and try again".into())),
        }
    }

    pub(crate) async fn ask(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let n: NewRequest = body(r)?;
        let h = the_host()?;
        let who = requester(&c, &n, &h, c.may("approve_requests")).await?;
        let opening = Opening {
            who,
            plugin: n.plugin,
            item: n.item,
            title: n.title,
            external_ids: n.external_ids,
            cover: n.image.as_deref().and_then(Cover::sent),
            fields: n.fields,
            message: None,
        };
        Ok(json!(open(&h, opening, Opener::Caller(&c)).await?))
    }

    /// An approver's decision on a waiting request.
    pub(crate) async fn decide(&self, r: &AppRequest, approve: bool) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("approve_requests")?;
        let a: Act = body(r)?;
        let h = the_host()?;
        let Some(d) = h.store().get::<Record>(COLLECTION, &a.key).await.map_err(PluginError::upstream)? else {
            return Err(PluginError::BadRequest("no such request".into()));
        };
        if d.value.status != Status::Waiting {
            return Err(PluginError::BadRequest(format!("already decided: {}", d.value.status.label())));
        }
        let original = d.value.clone();
        let mut rec = d.value;
        if approve {
            // Claim with an optimistic lock before calling upstream so two
            // concurrent approvers never submit the same request twice.
            rec.status = Status::Requested;
            rec.decided_by = Some(c.user.clone());
            rec.updated_at = Utc::now();
            let claimed = match h
                .store()
                .put(COLLECTION, &a.key, &rec, Expect::Version(d.version))
                .await
                .map_err(PluginError::upstream)?
            {
                Ok(v) => v,
                Err(_) => return Err(PluginError::BadRequest("someone else decided it first: look again".into())),
            };
            if let Err(e) = send(&h, &a.key, &mut rec, &c.user, Sender::Caller).await {
                // Upstream failed: roll back to Waiting so it can be retried.
                return Err(undone(
                    e,
                    written(h.store().put(COLLECTION, &a.key, &original, Expect::Version(claimed)).await),
                ));
            }
            record_sent(&h, &a.key, claimed, &mut rec).await?;
            palantarr_sdk::log::audit(
                &c.user,
                "request.approve",
                "request",
                &format!("{}:{}:{}", rec.plugin, rec.media_type, rec.item_id),
                &format!("status={:?}", rec.status),
            );
            emit_status_events(&h, &a.key, &rec, Some(Status::Waiting), true).await;
            return Ok(json!(Shown::new(a.key, rec)));
        }
        rec.status = Status::Declined;
        rec.message = a.reason.filter(|r| !r.trim().is_empty());
        rec.decided_by = Some(c.user.clone());
        rec.updated_at = Utc::now();
        match h
            .store()
            .put(COLLECTION, &a.key, &rec, Expect::Version(d.version))
            .await
            .map_err(PluginError::upstream)?
        {
            Ok(_) => {
                palantarr_sdk::log::audit(
                    &c.user,
                    "request.decline",
                    "request",
                    &format!("{}:{}:{}", rec.plugin, rec.media_type, rec.item_id),
                    "status=Declined",
                );
                emit_status_events(&h, &a.key, &rec, Some(Status::Waiting), false).await;
                Ok(json!(Shown::new(a.key, rec)))
            }
            Err(_) => Err(PluginError::BadRequest("someone else decided it first: look again".into())),
        }
    }

    /// The user takes back one of their own requests. Whatever the item's
    /// plugin already did stays done.
    pub(crate) async fn withdraw(&self, r: &AppRequest) -> Result<Value, PluginError> {
        let c = palantarr_sdk::runtime::require("request")?;
        let a: Act = body(r)?;
        if !a.key.starts_with(&format!("{}|", c.user)) {
            return Err(PluginError::BadRequest("no such request".into()));
        }
        let gone = the_host()?.store().delete(COLLECTION, &a.key, Expect::Any).await.map_err(PluginError::upstream)?;
        match gone {
            Ok(true) => Ok(json!({ "withdrawn": a.key })),
            _ => Err(PluginError::BadRequest("no such request".into())),
        }
    }
}

fn auto_approve() -> bool {
    settings().values.get("autoApprove").and_then(Value::as_bool).unwrap_or(false)
}
