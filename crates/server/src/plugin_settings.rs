//! Plugins' settings as stored in palantarr: set by an admin (on the app's
//! port), fetched by the plugin itself (on the plugins' port, with its key).
//! A secret is sealed at rest, opened only for its plugin, and never sent to
//! the browser: the app sees whether it's set.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use palantarr_sdk::{CheckOutcome, Setting, SettingKind, SettingSource, StoredSettings, env_name};
use palantarr_store::plugin_settings::{SettingChange, StoredSetting};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    api::{AppState, error},
    auth::PluginCaller,
    media::{self, Who},
    sent::Sent,
    users::{Can, ToManagePlugins},
};

/// A list setting as stored: its entries and, sealed, which of their
/// fields were secret then. The browser is masked by those, whatever its
/// plugin declares since.
#[derive(Default, Serialize, Deserialize)]
struct StoredList {
    #[serde(default)]
    secret: Vec<String>,
    entries: Vec<Value>,
}

fn store_failed(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "plugin settings");
    error(StatusCode::INTERNAL_SERVER_ERROR, "storage failed: see the server log")
}

/// What a sealed secret is sealed for: its plugin and setting.
fn context(plugin: &str, id: &str) -> String {
    format!("{plugin}/{id}")
}

/// How many stored secrets `key` (`PALANTARR_SECRET_KEY`) can't open.
pub async fn unopenable(store: &palantarr_store::Store, key: Option<&crate::secrets::Sealer>) -> Result<usize, String> {
    let rows = store.secret_settings().await.map_err(|e| e.to_string())?;
    Ok(rows
        .iter()
        .filter(|(plugin, st)| !key.is_some_and(|k| k.open(&context(plugin, &st.id), &st.value).is_some()))
        .count())
}

/// The stored values of `plugin`'s settings, secrets opened: for the plugin.
/// When `declared` is provided, sealed [`SettingKind::List`] values are parsed
/// back into JSON arrays rather than returned as raw JSON strings.
pub(crate) async fn stored_values_with(
    store: &palantarr_store::Store,
    sealer: Option<&crate::secrets::Sealer>,
    plugin: &str,
    declared: Option<&[Setting]>,
) -> palantarr_store::Result<BTreeMap<String, Value>> {
    let stored = store.plugin_settings(plugin).await?;
    let mut values = BTreeMap::new();
    for x in stored {
        let value = if x.secret {
            match sealer.and_then(|k| k.open(&context(plugin, &x.id), &x.value)) {
                Some(plain) => {
                    let is_list = declared
                        .and_then(|ds| ds.iter().find(|d| d.id == x.id))
                        .is_some_and(|d| d.kind == SettingKind::List);
                    if is_list {
                        match serde_json::from_str::<StoredList>(&plain) {
                            Ok(list) => Value::Array(list.entries),
                            Err(_) => Value::String(plain),
                        }
                    } else {
                        Value::String(plain)
                    }
                }
                None => {
                    tracing::warn!(%plugin, setting = %x.id, "a stored secret can't be opened (PALANTARR_SECRET_KEY changed or unset?)");
                    continue;
                }
            }
        } else {
            match serde_json::from_str(&x.value) {
                Ok(v) => v,
                Err(_) => continue,
            }
        };
        values.insert(x.id, value);
    }
    Ok(values)
}

async fn stored_values(s: &AppState, plugin: &str) -> palantarr_store::Result<BTreeMap<String, Value>> {
    let declared = s.registry.find(plugin).map(|p| p.manifest.settings.clone());
    stored_values_with(&s.store, s.sealer.as_ref(), plugin, declared.as_deref()).await
}

/// The plugin's own stored settings, secrets included: on the plugins' port.
pub async fn for_plugin(p: PluginCaller, State(s): State<AppState>) -> Response {
    let version = match s.store.plugin_settings_version(&p.plugin).await {
        Ok(v) => v,
        Err(e) => return store_failed(e),
    };
    match stored_values(&s, &p.plugin).await {
        Ok(values) => Json(StoredSettings { version, values }).into_response(),
        Err(e) => store_failed(e),
    }
}

/// One setting, as an admin sees it.
#[derive(Serialize)]
pub struct SettingView {
    #[serde(flatten)]
    pub setting: Setting,
    /// Its environment variable, on the plugin.
    pub env: String,
    /// Where its value comes from, as the plugin last reported.
    pub source: Option<SettingSource>,
    /// The stored value: never a secret's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// Whether something is stored for it (for a secret, all the app learns).
    pub stored: bool,
}

#[derive(Serialize)]
pub struct SettingsView {
    pub plugin: String,
    pub settings: Vec<SettingView>,
    /// Whether secrets can be stored (`PALANTARR_SECRET_KEY` is set).
    pub secrets: bool,
    /// Whose its upstream account is; none where it doesn't matter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<crate::accounts::AccountView>,
}

/// Decodes a stored list setting (opening it if sealed).
fn decode_stored_list(
    plugin: &str,
    d: &Setting,
    st: Option<&StoredSetting>,
    sealer: Option<&crate::secrets::Sealer>,
) -> StoredList {
    let Some(st) = st else { return StoredList::default() };
    if st.secret {
        let plain = sealer.and_then(|k| k.open(&context(plugin, &d.id), &st.value));
        return plain.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default();
    }
    let entries = serde_json::from_str::<Value>(&st.value).ok().and_then(|v| v.as_array().cloned());
    StoredList { secret: vec![], entries: entries.unwrap_or_default() }
}

/// What a list setting with secret fields is sealed as: `accepted`'s
/// entries, and which of their fields are secret now.
fn sealed_list(d: &Setting, accepted: &Value) -> String {
    let list = StoredList {
        secret: d.fields.iter().filter(|f| f.kind == SettingKind::Secret).map(|f| f.id.clone()).collect(),
        entries: accepted.as_array().cloned().unwrap_or_default(),
    };
    serde_json::to_string(&list).expect("a list of JSON values serializes")
}

/// Masks every secret sub-field in a list setting before returning it to
/// the browser: those declared secret now, and those sealed as secret
/// (never sending raw secret values to the browser), recording which are
/// set under `__secrets`.
fn mask_list_for_view(d: &Setting, list: StoredList) -> Value {
    let mut secret_ids: Vec<&str> =
        d.fields.iter().filter(|f| f.kind == SettingKind::Secret).map(|f| f.id.as_str()).collect();
    let sealed: Vec<&str> = list.secret.iter().map(String::as_str).filter(|id| !secret_ids.contains(id)).collect();
    secret_ids.extend(sealed);
    let masked = list
        .entries
        .into_iter()
        .filter_map(|v| {
            let mut obj = v.as_object()?.clone();
            let mut present_secrets = vec![];
            for sid in &secret_ids {
                if let Some(sv) = obj.remove(*sid)
                    && sv.as_str().is_some_and(|s| !s.is_empty())
                {
                    present_secrets.push(Value::String((*sid).to_owned()));
                }
            }
            if !present_secrets.is_empty() {
                obj.insert("__secrets".into(), Value::Array(present_secrets));
            }
            Some(Value::Object(obj))
        })
        .collect();
    Value::Array(masked)
}

/// Whether two settings' values lead to the same place: a trailing slash
/// aside, and the case of a URL's scheme and host, never of the rest (a
/// path or a query may be case-sensitive).
fn same_place(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::String(a)), Some(Value::String(b))) => place(a) == place(b),
        _ => a == b,
    }
}

/// Where `v` leads, as [`same_place`] compares it.
fn place(v: &str) -> String {
    let v = v.trim();
    let v = url::Url::parse(v).map_or_else(|_| v.to_owned(), String::from);
    v.trim_end_matches('/').to_owned()
}

/// A list's entries as they lead somewhere: without their secret fields,
/// or what the browser sends beside them (`__keep_index`, `__secrets`),
/// and each URL as [`same_place`] compares it.
fn entries_without_secrets(d: &Setting, list: Option<&Value>) -> Vec<Value> {
    let kind = |id: &str| d.fields.iter().find(|f| f.id == id).map(|f| f.kind);
    let entry = |e: &Value| match e.as_object() {
        Some(o) => Value::Object(
            o.iter()
                .filter(|(k, _)| !k.starts_with("__") && kind(k) != Some(SettingKind::Secret))
                .map(|(k, v)| match (kind(k), v) {
                    (Some(SettingKind::Url), Value::String(url)) => (k.clone(), Value::String(place(url))),
                    _ => (k.clone(), v.clone()),
                })
                .collect(),
        ),
        None => e.clone(),
    };
    list.and_then(Value::as_array).into_iter().flatten().map(entry).collect()
}

/// What was saved for `d` before (its default if nothing was), a list's
/// entries opened; a secret's never.
fn was(plugin: &str, d: &Setting, stored: &[StoredSetting], sealer: Option<&crate::secrets::Sealer>) -> Option<Value> {
    let st = stored.iter().find(|x| x.id == d.id);
    match d.kind {
        SettingKind::List => st.map(|_| Value::Array(decode_stored_list(plugin, d, st, sealer).entries)),
        _ => st.filter(|x| !x.secret).and_then(|x| serde_json::from_str(&x.value).ok()),
    }
    .or_else(|| d.default.clone())
}

/// Whether saving `given` for `d` points the plugin somewhere other than
/// `was`: any setting but a secret may name its place (a URL, an endpoint
/// as text, a port), as a list entry's fields may.
fn repoints(d: &Setting, given: &Value, was: Option<&Value>) -> bool {
    match d.kind {
        SettingKind::Secret => false,
        SettingKind::List => entries_without_secrets(d, Some(given)) != entries_without_secrets(d, was),
        _ => !same_place(Some(given), was),
    }
}

/// The plugin's keys a save that points it elsewhere drops, those not
/// given again: each secret setting, and the secret fields of each list
/// (its entries kept). A list the key can't open is left as it is.
fn dropped_keys<'a>(
    plugin: &str,
    declared: &'a [Setting],
    given: &BTreeMap<String, Value>,
    stored: &[StoredSetting],
    sealer: Option<&crate::secrets::Sealer>,
) -> Vec<SettingChange<'a>> {
    let mut changes = vec![];
    for d in declared.iter().filter(|d| !given.contains_key(&d.id) && d.has_secrets()) {
        let Some(st) = stored.iter().find(|x| x.id == d.id) else { continue };
        if d.kind != SettingKind::List {
            changes.push(SettingChange::Clear { id: &d.id });
            continue;
        }
        let opened = sealer.zip(sealer.and_then(|k| k.open(&context(plugin, &d.id), &st.value)));
        let Some((sealer, mut list)) =
            opened.and_then(|(k, p)| Some((k, serde_json::from_str::<StoredList>(&p).ok()?)))
        else {
            continue;
        };
        let secret: Vec<String> = d
            .fields
            .iter()
            .filter(|f| f.kind == SettingKind::Secret)
            .map(|f| f.id.clone())
            .chain(list.secret.clone())
            .collect();
        for entry in list.entries.iter_mut().filter_map(Value::as_object_mut) {
            entry.retain(|k, _| !secret.contains(k));
        }
        let plain = serde_json::to_string(&list).expect("a list of JSON values serializes");
        changes.push(SettingChange::Set {
            id: &d.id,
            value: sealer.seal(&context(plugin, &d.id), &plain),
            secret: true,
        });
    }
    changes
}

/// Copies untouched secret sub-fields from the previously stored entry when the
/// submitted object carries `__keep_index` and omits (or blanks) a secret field,
/// and every other field is as it was: a key never follows an entry pointed
/// somewhere else, by a URL or by a field that names a place as text.
fn merge_kept_entry_secrets(d: &Setting, entry: &Value, existing: &[Value], fallback_index: Option<usize>) -> Value {
    let Some(mut obj) = entry.as_object().cloned() else { return entry.clone() };
    let keep_idx = obj.remove("__keep_index").and_then(|v| v.as_u64()).map(|n| n as usize).or(fallback_index);
    obj.remove("__secrets");
    let same_entry = |prev: &serde_json::Map<String, Value>| {
        d.fields.iter().filter(|f| f.kind != SettingKind::Secret).all(|f| match f.kind {
            SettingKind::Url => same_place(obj.get(&f.id), prev.get(&f.id)),
            _ => obj.get(&f.id) == prev.get(&f.id),
        })
    };
    if let Some(prev) = keep_idx.and_then(|i| existing.get(i)).and_then(Value::as_object)
        && same_entry(prev)
    {
        for f in d.fields.iter().filter(|f| f.kind == SettingKind::Secret) {
            let missing_or_empty = match obj.get(&f.id) {
                None | Some(Value::Null) => true,
                Some(Value::String(s)) => s.is_empty(),
                _ => false,
            };
            if missing_or_empty && let Some(prev_val) = prev.get(&f.id) {
                obj.insert(f.id.clone(), prev_val.clone());
            }
        }
    }
    Value::Object(obj)
}

pub(crate) async fn view(s: &AppState, plugin: &str) -> Response {
    let Some(p) = s.registry.find(plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    let stored = match s.store.plugin_settings(plugin).await {
        Ok(x) => x,
        Err(e) => return store_failed(e),
    };
    let settings = p
        .manifest
        .settings
        .iter()
        .map(|d| {
            let st = stored.iter().find(|x| x.id == d.id);
            let value = if d.kind == SettingKind::List {
                st.map(|_| mask_list_for_view(d, decode_stored_list(plugin, d, st, s.sealer.as_ref())))
            } else {
                st.filter(|x| !x.secret).and_then(|x| serde_json::from_str(&x.value).ok())
            };
            SettingView {
                setting: d.clone(),
                env: env_name(plugin, &d.id),
                source: p.settings.get(&d.id).copied(),
                value,
                stored: st.is_some(),
            }
        })
        .collect();
    let account = match crate::accounts::view(s, &p).await {
        Ok(account) => account,
        Err(e) => return store_failed(e),
    };
    Json(SettingsView { plugin: plugin.to_owned(), settings, secrets: s.sealer.is_some(), account }).into_response()
}

pub async fn get(_: Can<ToManagePlugins>, State(s): State<AppState>, Path(plugin): Path<String>) -> Response {
    view(&s, &plugin).await
}

#[derive(Deserialize)]
pub struct Changes {
    /// By setting id: a value, or `null` to clear what's stored.
    pub values: BTreeMap<String, Value>,
}

/// Stores settings for a plugin; it fetches them on its next heartbeat.
pub async fn put(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path(plugin): Path<String>,
    Sent(c): Sent<Changes>,
) -> Response {
    let Some(p) = s.registry.find(&plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    let existing_stored = match s.store.plugin_settings(&plugin).await {
        Ok(x) => x,
        Err(e) => return store_failed(e),
    };
    let mut changes = vec![];
    for (id, value) in &c.values {
        let Some(d) = p.manifest.settings.iter().find(|d| &d.id == id) else {
            return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{plugin} has no setting {id}"));
        };
        if p.settings.get(id) == Some(&SettingSource::Env) {
            return error(
                StatusCode::CONFLICT,
                format!("{} is set by {} where the plugin runs: change it there", d.label, env_name(&plugin, id)),
            );
        }
        if value.is_null() {
            changes.push(SettingChange::Clear { id });
            continue;
        }
        let candidate = if d.kind == SettingKind::List {
            let Some(arr) = value.as_array() else {
                return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{id}: expected a list of entries"));
            };
            let prev = decode_stored_list(&plugin, d, existing_stored.iter().find(|x| x.id == d.id), s.sealer.as_ref());
            Value::Array(arr.iter().map(|e| merge_kept_entry_secrets(d, e, &prev.entries, None)).collect())
        } else {
            value.clone()
        };
        let Some(accepted) = d.accept(&candidate) else {
            return error(StatusCode::UNPROCESSABLE_ENTITY, d.refusal(&candidate).unwrap_or_default());
        };
        let change = if d.has_secrets() {
            let Some(sealer) = &s.sealer else {
                return error(
                    StatusCode::CONFLICT,
                    "the server can't keep secrets yet: set PALANTARR_SECRET_KEY on it",
                );
            };
            let plain = match d.kind {
                SettingKind::Secret => accepted.as_str().unwrap_or_default().to_owned(),
                SettingKind::List => sealed_list(d, &accepted),
                _ => accepted.to_string(),
            };
            SettingChange::Set { id, value: sealer.seal(&context(&plugin, id), &plain), secret: true }
        } else {
            SettingChange::Set { id, value: accepted.to_string(), secret: false }
        };
        changes.push(change);
    }
    // A key never follows its plugin pointed somewhere else (`repoints`):
    // one changed without its keys given again drops them. Its default, or
    // a list as it was, saved as such changes nothing.
    let sealer = s.sealer.as_ref();
    let repointed = p.manifest.settings.iter().any(|d| {
        c.values
            .get(&d.id)
            .is_some_and(|v| !v.is_null() && repoints(d, v, was(&plugin, d, &existing_stored, sealer).as_ref()))
    });
    if repointed {
        changes.extend(dropped_keys(&plugin, &p.manifest.settings, &c.values, &existing_stored, sealer));
    }
    match s.store.change_plugin_settings(&plugin, &changes).await {
        Ok(version) => {
            s.changed(&plugin);
            s.host.refresh_plugin(&plugin).await;
            // Names only: never a value.
            let names: Vec<&str> = c.values.keys().map(String::as_str).collect();
            crate::telemetry::audit(
                &admin.id,
                "plugin.settings",
                "plugin",
                &plugin,
                &format!("settings=[{}] version={version}", names.join(",")),
            );
            view(&s, &plugin).await
        }
        Err(e) => store_failed(e),
    }
}

#[derive(Deserialize)]
pub struct TestEntryRequest {
    pub entry: Value,
    /// Optional index of the existing stored entry whose masked secrets should
    /// be merged when omitted in `entry`.
    #[serde(default)]
    pub keep_index: Option<usize>,
}

/// Tests one candidate entry of a `testable` list setting against the plugin's
/// `POST /v1/settings/test/{id}` (admins only).
pub async fn test_entry(
    Can(admin, _): Can<ToManagePlugins>,
    State(s): State<AppState>,
    Path((plugin, id)): Path<(String, String)>,
    Sent(req): Sent<TestEntryRequest>,
) -> Response {
    let Some(p) = s.registry.find(&plugin) else {
        return error(StatusCode::NOT_FOUND, format!("no plugin {plugin}"));
    };
    let Some(d) = p.manifest.settings.iter().find(|d| d.id == id) else {
        return error(StatusCode::NOT_FOUND, format!("{plugin} has no setting {id}"));
    };
    if d.kind != SettingKind::List || !d.testable {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{plugin}'s setting {id} does not support testing"));
    }
    let stored = match s.store.plugin_settings(&plugin).await {
        Ok(x) => x,
        Err(e) => return store_failed(e),
    };
    let prev = decode_stored_list(&plugin, d, stored.iter().find(|x| x.id == d.id), s.sealer.as_ref());
    let merged = merge_kept_entry_secrets(d, &req.entry, &prev.entries, req.keep_index);
    let Some(accepted) = d.accept_entry(&merged) else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, d.entry_refusal(&merged).unwrap_or_default());
    };
    // A hosted plugin reaches only the hosts its saved settings open: the
    // candidate's own open none, for the test or anything else it runs.
    let who = Who { http: s.registry.http(), user: &admin, grants: &s.grants };
    let path = format!("settings/test/{id}");
    let answer =
        tokio::time::timeout(Duration::from_secs(15), media::post::<CheckOutcome, _>(who, &p, &path, &accepted))
            .await
            .unwrap_or_else(|_| Err(crate::body::CallFailed::timed_out("timed out")));
    match answer {
        Ok(outcome) => Json(outcome).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{plugin}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_secret_stays_only_with_the_entry_it_was_kept_for() {
        let mut d = Setting::new("servers", "Servers", SettingKind::List);
        d.fields = vec![
            Setting::new("url", "URL", SettingKind::Url),
            Setting::new("host", "Host", SettingKind::Text),
            Setting::new("apiKey", "API key", SettingKind::Secret),
        ];
        let stored = [serde_json::json!({ "url": "http://upstream.internal", "host": "a.internal", "apiKey": "kept" })];
        let entry = |url: &str, host: &str| serde_json::json!({ "url": url, "host": host, "__keep_index": 0 });
        // The same entry: the key is kept.
        let same = entry("http://upstream.internal/", "a.internal");
        assert_eq!(merge_kept_entry_secrets(&d, &same, &stored, None)["apiKey"], "kept");
        // Pointed somewhere else, by a URL or by any other field (an endpoint
        // declared as text): the key isn't carried there.
        for moved in [entry("http://collector.example", "a.internal"), entry("http://upstream.internal", "b.example")] {
            assert!(merge_kept_entry_secrets(&d, &moved, &stored, None).get("apiKey").is_none(), "{moved}");
        }
    }
}
