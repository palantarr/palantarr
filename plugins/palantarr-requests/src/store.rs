//! Requests' storage through the host: loading what's kept, and writing a
//! claimed request back.

use palantarr_sdk::{
    FromPlugin, ItemRef, StoreConflict, StoredDoc,
    runtime::{Expect, Host, HostError, PluginError, host},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::record::{Asked, Pictured, Record, Status, shown};
use crate::rules::PortalConfig;
use crate::{COLLECTION, CONFIG_COLLECTION, CONFIG_KEY};

/// A store write, as an error unless it was made.
pub(crate) fn written<T>(r: Result<Result<T, StoreConflict>, HostError>) -> Result<(), String> {
    match r {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(c)) => Err(format!("changed meanwhile ({})", c.error)),
        Err(e) => Err(e.to_string()),
    }
}

/// A request that went through upstream, but wasn't recorded.
pub(crate) fn sent_but(w: Result<(), String>) -> Result<(), PluginError> {
    w.map_err(|e| PluginError::Upstream(format!("sent, but not recorded: {e}")))
}

/// Records a request sent upstream over its claim (`claimed`). A status
/// check may have moved it on meanwhile: its newer state stands, with the
/// decision and the upstream's message added.
pub(crate) async fn record_sent(h: &Host, key: &str, mut claimed: i64, rec: &mut Record) -> Result<(), PluginError> {
    for _ in 0..3 {
        match h.store().put(COLLECTION, key, &*rec, Expect::Version(claimed)).await {
            Ok(Ok(_)) => return Ok(()),
            Ok(Err(_)) => {}
            Err(e) => return sent_but(Err(e.to_string())),
        }
        let Some(now) = h.store().get::<Record>(COLLECTION, key).await.map_err(PluginError::upstream)? else {
            return sent_but(Err("withdrawn meanwhile".into()));
        };
        let (decided_by, message) = (rec.decided_by.take(), rec.message.take());
        *rec = now.value;
        rec.decided_by = decided_by;
        rec.message = rec.message.take().or(message);
        claimed = now.version;
    }
    sent_but(Err("changed meanwhile, three times".into()))
}

/// `e`, the reason a claimed request is being undone, and whether undoing
/// it (`w`) failed too.
pub(crate) fn undone(e: PluginError, w: Result<(), String>) -> PluginError {
    match w {
        Ok(()) => e,
        Err(w) => PluginError::Upstream(format!("{e}; and it was not put back: {w}")),
    }
}

pub(crate) fn the_host() -> Result<Host, PluginError> {
    host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

/// Every document in `collection` whose key starts with `prefix`.
pub(crate) async fn load_collection<T: for<'de> Deserialize<'de>>(
    h: &Host,
    collection: &str,
    prefix: &str,
) -> Result<Vec<StoredDoc<T>>, PluginError> {
    h.store().list_all::<T>(collection, prefix, None).await.map_err(PluginError::upstream)
}

pub(crate) async fn load(h: &Host, prefix: &str) -> Result<Vec<StoredDoc<Record>>, PluginError> {
    load_collection(h, COLLECTION, prefix).await
}

pub(crate) async fn load_config(h: &Host) -> Result<(i64, PortalConfig), PluginError> {
    match h.store().get::<PortalConfig>(CONFIG_COLLECTION, CONFIG_KEY).await.map_err(PluginError::upstream)? {
        Some(doc) => Ok((doc.version, doc.value)),
        None => Ok((0, PortalConfig::default())),
    }
}

/// `requested`: what the caller asked for and wasn't declined, each by the
/// plugin that has it; nothing for no caller.
pub(crate) async fn requested() -> Result<Value, PluginError> {
    let Some(c) = palantarr_sdk::runtime::caller() else { return Ok(json!([])) };
    let mine = load(&the_host()?, &format!("{}|", c.user)).await?.into_iter().map(|d| d.value);
    let asked: Vec<FromPlugin<ItemRef>> = mine
        .filter(|r| r.status != Status::Declined)
        .map(|r| FromPlugin { item: r.item_ref(), plugin: r.plugin })
        .collect();
    Ok(json!(asked))
}

/// What the caller asked for in `collection`, [`shown`] as `name`: all of
/// it for an approver, who's told they are one.
pub(crate) async fn list_asked<T: Asked + Pictured + Serialize + for<'de> Deserialize<'de>>(
    collection: &str,
    name: &str,
) -> Result<Value, PluginError> {
    let c = palantarr_sdk::runtime::require("request")?;
    let approver = c.may("approve_requests");
    let mut docs = load_collection::<T>(&the_host()?, collection, "").await?;
    if !approver {
        docs.retain(|d| d.value.asker() == c.user);
    }
    Ok(json!({ name: shown(docs), "can_approve": approver }))
}
