//! Moving requests on: sending one to its item's plugin, asking the
//! plugins where in-flight ones stand, and the events their changes emit.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use chrono::Utc;
use palantarr_sdk::{
    Failure, ItemRef, StoredDoc, announce,
    events::{FOLLOW_AVAILABLE, FollowAvailable, MEDIA_AVAILABLE, MediaAvailable, REQUEST_UPDATED, RequestUpdated},
    runtime::{Expect, Host, PluginError},
};

use crate::COLLECTION;
use crate::follows::followers;
use crate::record::{Record, Status, named};

/// Emits `request.updated` and, once it's available, `follow.available`
/// (with `emit_follows`) to the item's followers.
pub(crate) async fn emit_status_events(
    h: &Host,
    key: &str,
    rec: &Record,
    previous: Option<Status>,
    emit_follows: bool,
) {
    let update = RequestUpdated {
        key: key.into(),
        owner: rec.owner.clone(),
        requested_by: rec.requested_by.clone(),
        plugin: rec.plugin.clone(),
        title: rec.title.clone(),
        variant: rec.variant.clone(),
        status: named(&rec.status),
        previous_status: previous.as_ref().map(named),
        message: rec.message.clone(),
    };
    announce::emit(REQUEST_UPDATED, &rec.media_type, &rec.item_id, &update).await;
    if rec.status == Status::Available && previous != Some(Status::Available) && emit_follows {
        let followers = followers(h, rec).await.unwrap_or_else(|e| {
            palantarr_sdk::log::warn!(title = rec.title; "its followers aren't told it's here: {e}");
            vec![]
        });
        if followers.is_empty() {
            return;
        }
        let followed = FollowAvailable { plugin: rec.plugin.clone(), title: rec.title.clone(), followers };
        announce::emit(FOLLOW_AVAILABLE, &rec.media_type, &rec.item_id, &followed).await;
    }
}

/// Emits `media.available` for `rec`'s title, so a media server picks it
/// up whoever filed it. Its folder isn't known here.
async fn say_arrived(rec: &Record) {
    let arrived = MediaAvailable { title: rec.title.clone(), ..Default::default() };
    announce::emit(MEDIA_AVAILABLE, &rec.media_type, &rec.item_id, &arrived).await;
}

/// Asks each item's plugin where its in-flight requests stand, once per
/// plugin, keeps what changed, and emits events for transitions: a title's
/// arrival too, unless its plugin says it ([`ItemStatus::announces`](palantarr_sdk::ItemStatus)).
pub(crate) async fn refresh_with_count(h: &Host, docs: &mut [StoredDoc<Record>]) -> (Vec<Failure>, usize) {
    let mut by_plugin: BTreeMap<String, Vec<ItemRef>> = BTreeMap::new();
    for d in docs.iter().filter(|d| d.value.status.in_flight()) {
        let item = d.value.item_ref();
        let list = by_plugin.entry(d.value.plugin.clone()).or_default();
        if !list.contains(&item) {
            list.push(item);
        }
    }
    let mut failures = vec![];
    let mut changed = 0usize;
    let mut told: BTreeSet<(String, String)> = BTreeSet::new();
    for (plugin, items) in by_plugin {
        let said = match h.request_status(&plugin, &items).await {
            Ok(s) => s,
            Err(e) => {
                failures.push(Failure::new(plugin, e.to_string()));
                continue;
            }
        };
        for d in docs.iter_mut().filter(|d| d.value.plugin == plugin && d.value.status.in_flight()) {
            // Left out: still just requested.
            let found = said.iter().find(|s| {
                s.item.item_id == d.value.item_id
                    && s.item.media_type == d.value.media_type
                    && s.item.variant == d.value.variant
                    && s.item.parts == d.value.parts
            });
            let now = found.map_or(Status::Requested, |s| Status::from_plugin(s.status));
            let progress = found.and_then(|s| s.progress);
            let message = found.and_then(|s| s.message.clone()).or_else(|| d.value.message.clone());
            if now == d.value.status && progress == d.value.progress && message == d.value.message {
                continue;
            }
            let prev_status = d.value.status;
            let mut moved = d.value.clone();
            moved.status = now;
            moved.progress = progress;
            moved.message = message;
            moved.updated_at = Utc::now();
            // Someone else moved it first: theirs stands, shown next time.
            if let Ok(Ok(version)) = h.store().put(COLLECTION, &d.key, &moved, Expect::Version(d.version)).await {
                let status_changed = moved.status != prev_status;
                d.value = moved;
                d.version = version;
                changed += 1;
                if status_changed {
                    let first = d.value.status == Status::Available
                        && told.insert((d.value.plugin.clone(), d.value.item_id.clone()));
                    emit_status_events(h, &d.key, &d.value, Some(prev_status), first).await;
                    if first && !found.is_some_and(|s| s.announces) {
                        say_arrived(&d.value).await;
                    }
                }
            }
        }
    }
    (failures, changed)
}

pub(crate) async fn refresh(h: &Host, docs: &mut [StoredDoc<Record>]) -> Vec<Failure> {
    refresh_with_count(h, docs).await.0
}

/// Whom a request is sent to its item's plugin as.
#[derive(Clone, Copy)]
pub(crate) enum Sender {
    /// The user whose call this is.
    Caller,
    /// Its owner, named on Requests' own account: from a job, with no one's
    /// call to send it in.
    Owner,
}

/// Sends `r` (kept at `key`) to its item's plugin, as `sender` says, and
/// moves it on with what that plugin says: each step logged by `key`, with
/// how long the plugin took.
pub(crate) async fn send(h: &Host, key: &str, r: &mut Record, by: &str, sender: Sender) -> Result<(), PluginError> {
    let began = Instant::now();
    palantarr_sdk::log::info!(request = key; "asking {} for it", r.plugin);
    let item = r.item_ref();
    let sent = match sender {
        Sender::Caller => h.request(&r.plugin, &item).await,
        Sender::Owner => h.request_for(&r.owner, &r.plugin, &item).await,
    };
    let outcome = match sent {
        Ok(outcome) => outcome,
        Err(e) => {
            let ms = began.elapsed().as_millis();
            palantarr_sdk::log::warn!(request = key, ms = ms; "{} didn't take it: {e}", r.plugin);
            return Err(PluginError::upstream(e));
        }
    };
    let ms = began.elapsed().as_millis();
    palantarr_sdk::log::info!(request = key, ms = ms; "{} answered: {}", r.plugin, named(&outcome.status));
    r.status = Status::from_plugin(outcome.status);
    r.message = outcome.message;
    r.decided_by = Some(by.into());
    r.updated_at = Utc::now();
    Ok(())
}
