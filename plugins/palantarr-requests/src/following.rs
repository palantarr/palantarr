//! The `follows` job: asks the catalogues (`catalogue.tagged`) for each
//! followed tag's titles, and acts on a title new to a follow as its mode
//! says, once. Bounded: at most [`FOLLOWS_PER_RUN`] follows a run, each
//! asked again only after [`CHECK_EVERY`], and a catalogue that's limiting
//! palantarr (or refused its key) isn't asked before it said, or before
//! [`RESTED`] when it didn't.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use palantarr_sdk::{
    BrokerRequest, CatalogueResults, CatalogueTaggedRequest, EmitEvent, Failure, FailureKind, ItemRef, JobOutcome,
    announce,
    events::{FOLLOW_TITLED, FollowTitled},
    runtime::{Expect, Host, PluginError},
    service,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::ask::{Opener, Opening, Requester, open};
use crate::tags::{Checked, FollowMode, FoundTitle, TITLES_KEPT, TagFollow, followed};
use crate::{CATALOGUE_REST_COLLECTION, TAG_CHECKS_COLLECTION, TAG_FOLLOWS_COLLECTION};

/// The most followed tags one run asks about: those checked longest ago.
pub(crate) const FOLLOWS_PER_RUN: usize = 25;
/// How long a follow's titles stand before it's asked about again.
pub(crate) const CHECK_EVERY: Duration = Duration::hours(12);
/// How long a catalogue that limits palantarr without saying until when,
/// or refuses its key, isn't asked.
pub(crate) const RESTED: Duration = Duration::hours(1);
/// The most titles a follow remembers having seen.
const SEEN_KEPT: usize = 2_000;

/// Until when a catalogue isn't asked (kept in the plugin's store by its
/// id).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Resting {
    until: DateTime<Utc>,
}

/// A follow due to be asked about: its follower, key, the follow, and its
/// last check.
struct Due {
    user: String,
    key: String,
    follow: TagFollow,
    checked: Checked,
}

/// What a run did.
#[derive(Default)]
struct Ran {
    asked: usize,
    new: usize,
    failures: Vec<String>,
}

/// Runs the job: see the module.
pub(crate) async fn check_follows(h: &Host) -> Result<JobOutcome, PluginError> {
    let mut due = due(h).await?;
    let waiting = due.len().saturating_sub(FOLLOWS_PER_RUN);
    due.truncate(FOLLOWS_PER_RUN);
    let mut resting = resting(h).await?;
    let mut ran = Ran::default();
    for d in due {
        let (found, failures) = ask(h, &d.follow, &resting).await;
        rest(h, &mut resting, &failures).await;
        ran.asked += 1;
        let said: Vec<String> = failures.iter().map(ToString::to_string).collect();
        ran.failures.extend(said.iter().map(|f| format!("{}: {f}", d.follow.tag())));
        let (new, unsent) = checked(h, d, found, said).await;
        ran.new += new;
        ran.failures.extend(unsent);
    }
    let summary = format!("asked about {} followed tag(s), {} new title(s); {waiting} waiting", ran.asked, ran.new);
    Ok(match ran.failures.is_empty() {
        true => JobOutcome::ok(summary),
        false => JobOutcome::failed(format!("{summary}; {}", ran.failures.join("; "))),
    })
}

/// Every user's follows due to be asked about, those checked longest ago
/// (or never) first.
async fn due(h: &Host) -> Result<Vec<Due>, PluginError> {
    let lapsed = Utc::now() - CHECK_EVERY;
    let mut due = vec![];
    for user in h.store_users(TAG_FOLLOWS_COLLECTION).await.map_err(PluginError::upstream)? {
        for (key, follow, checked) in followed(&h.store_of(&user)).await? {
            if checked.checked_at.is_none_or(|at| at <= lapsed) {
                due.push(Due { user: user.clone(), key, follow, checked });
            }
        }
    }
    due.sort_by_key(|d| d.checked.checked_at);
    Ok(due)
}

/// The catalogues not to be asked yet, until when.
async fn resting(h: &Host) -> Result<BTreeMap<String, DateTime<Utc>>, PluginError> {
    let kept = h.store().list_all::<Resting>(CATALOGUE_REST_COLLECTION, "", None).await;
    let now = Utc::now();
    Ok(kept
        .map_err(PluginError::upstream)?
        .into_iter()
        .filter(|d| d.value.until > now)
        .map(|d| (d.key, d.value.until))
        .collect())
}

/// Keeps the catalogues among `failures` that limit palantarr or refused
/// its key as `resting`, until when they said (else [`RESTED`]).
async fn rest(h: &Host, resting: &mut BTreeMap<String, DateTime<Utc>>, failures: &[Failure]) {
    for f in failures.iter().filter(|f| matches!(f.why.kind, FailureKind::Limited | FailureKind::Refused)) {
        let until = f.why.retry_after.unwrap_or_else(|| Utc::now() + RESTED);
        resting.insert(f.plugin.clone(), until);
        let kept = h.store().put(CATALOGUE_REST_COLLECTION, &f.plugin, &Resting { until }, Expect::Any).await;
        if let Err(e) = kept {
            palantarr_sdk::log::warn!(plugin = f.plugin; "couldn't keep when to ask it again: {e}");
        }
    }
}

/// The titles the catalogues answer for `follow`'s tag (out since it was
/// followed, or still to come), each once, and who failed: of each of
/// its media types (any, for none), asking only those not `resting`.
async fn ask(
    h: &Host,
    follow: &TagFollow,
    resting: &BTreeMap<String, DateTime<Utc>>,
) -> (Vec<FoundTitle>, Vec<Failure>) {
    let types: Vec<Option<&str>> = match follow.media_types.is_empty() {
        true => vec![None],
        false => follow.media_types.iter().map(|t| Some(t.as_str())).collect(),
    };
    let (mut found, mut failures): (Vec<FoundTitle>, Vec<Failure>) = (vec![], vec![]);
    for media_type in types {
        let asked = CatalogueTaggedRequest {
            prefix: follow.prefix.clone(),
            value: follow.value.clone(),
            media_type: media_type.map(str::to_owned),
            since: Some(follow.created_at.date_naive()),
            limit: Some(TITLES_KEPT),
        };
        for plugin in to_ask(h, media_type, resting).await {
            let call = BrokerRequest::new(service::CATALOGUE_TAGGED).media_type(media_type).plugin(plugin);
            match h.call_capability(&call.payload(json!(asked))).await {
                Ok(resp) => {
                    failures.extend(resp.failures);
                    for a in resp.answers {
                        let Ok(results) = serde_json::from_value::<CatalogueResults>(a.payload) else { continue };
                        for t in results.items.into_iter().map(|t| FoundTitle::answered(&a.plugin, t)) {
                            if !found.iter().any(|f| f.same_as(&t)) {
                                found.push(t);
                            }
                        }
                    }
                }
                Err(e) => failures.push(Failure::new("catalogues", e.to_string())),
            }
        }
    }
    found.truncate(TITLES_KEPT);
    (found, failures)
}

/// Whom to ask for `media_type`: every catalogue (`None`) while none is
/// resting; else each of those not resting, by name.
async fn to_ask(h: &Host, media_type: Option<&str>, resting: &BTreeMap<String, DateTime<Utc>>) -> Vec<Option<String>> {
    if resting.is_empty() {
        return vec![None];
    }
    match h.providers(service::CATALOGUE_TAGGED, media_type).await {
        Ok(all) => all.into_iter().filter(|p| !resting.contains_key(p)).map(Some).collect(),
        Err(e) => {
            palantarr_sdk::log::warn!(error = e; "couldn't ask who answers titles by tag");
            vec![]
        }
    }
}

/// Keeps what `d`'s check `found` (with what `failed`), acting on each
/// title new to it as its mode says: how many were new, and the requests
/// that failed (shown with the follow's check, as its failures are). One
/// refused its follower is kept as refused: seen, it isn't asked again.
async fn checked(h: &Host, d: Due, found: Vec<FoundTitle>, failed: Vec<String>) -> (usize, Vec<String>) {
    let Due { user, key, follow, mut checked } = d;
    let new: Vec<&FoundTitle> = found.iter().filter(|t| !checked.seen.contains(&t.seen_as())).collect();
    let mut unsent = vec![];
    for t in &new {
        match acted(h, &user, &follow, t).await {
            Acted::Done => {}
            Acted::Refused(why) => {
                checked.refused.insert(t.seen_as(), why);
            }
            Acted::Failed(why) => unsent.push(format!("{} not requested: {why}", t.title)),
        }
    }
    checked.seen.extend(new.iter().map(|t| t.seen_as()));
    let over = checked.seen.len().saturating_sub(SEEN_KEPT);
    checked.seen.drain(..over);
    let seen = &checked.seen;
    checked.refused.retain(|k, _| seen.contains(k));
    let n = new.len();
    if !found.is_empty() || failed.is_empty() {
        checked.titles = found;
    }
    let failures: Vec<&str> = failed.iter().chain(&unsent).map(String::as_str).collect();
    checked.error = (!failures.is_empty()).then(|| failures.join("; "));
    checked.checked_at = Some(Utc::now());
    let kept = h.store_of(&user).put(TAG_CHECKS_COLLECTION, &key, &checked, Expect::Any).await;
    if let Err(e) = kept {
        palantarr_sdk::log::warn!(follow = key; "couldn't keep what was found: {e}");
    }
    let tag = follow.tag();
    (n, unsent.into_iter().map(|u| format!("{tag}: {u}")).collect())
}

/// What acting on a title came to.
enum Acted {
    Done,
    /// Not for its follower, by the portal's rules or their policies: why.
    Refused(String),
    /// Couldn't be done: why.
    Failed(String),
}

/// Acts on `t`, new to `user`'s `follow`, as its mode says.
async fn acted(h: &Host, user: &str, follow: &TagFollow, t: &FoundTitle) -> Acted {
    match follow.mode {
        FollowMode::Show => Acted::Done,
        FollowMode::Notify => {
            let told = FollowTitled {
                owner: user.to_owned(),
                prefix: follow.prefix.clone(),
                value: follow.value.clone(),
                plugin: t.plugin.clone(),
                title: t.title.clone(),
                release_date: t.release_date.clone(),
            };
            let event =
                EmitEvent { users: vec![user.to_owned()], ..EmitEvent::of(FOLLOW_TITLED, &t.media_type, &t.id, &told) };
            announce::emit_logged(&event).await;
            Acted::Done
        }
        FollowMode::Request => {
            let who = match h.me_of(user).await {
                Ok(me) => Requester::themselves(user, &me.name, &me.group),
                Err(e) => {
                    palantarr_sdk::log::warn!(follow = follow.tag(), title = t.title; "not requested: {e}");
                    return Acted::Failed(format!("couldn't ask who its follower is: {e}"));
                }
            };
            let opening = Opening {
                who,
                plugin: String::new(),
                item: ItemRef::new(&t.media_type, &t.id),
                title: t.title.clone(),
                external_ids: t.external_ids.clone(),
                cover: t.cover.clone(),
                fields: BTreeMap::new(),
                message: Some(format!("Asked for by following {}", follow.tag())),
            };
            match open(h, opening, Opener::Follow).await {
                Ok(_) => Acted::Done,
                Err(PluginError::Forbidden(why)) => {
                    palantarr_sdk::log::info!(follow = follow.tag(), title = t.title; "refused: {why}");
                    Acted::Refused(why)
                }
                Err(e) => {
                    palantarr_sdk::log::warn!(follow = follow.tag(), title = t.title; "not requested: {e}");
                    Acted::Failed(e.to_string())
                }
            }
        }
    }
}
