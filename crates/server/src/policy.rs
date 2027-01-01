//! Policies: plugins with the `policy` capability decide which items a user
//! may see. Every merged answer for a user (and for a plugin acting for
//! one) passes through the policies in force before it leaves the server;
//! an item any policy refuses is dropped, and an item merged from several
//! plugins' copies with it. The core knows nothing of why.
//!
//! A policy covers the media types its offer does (`broker::offered`): it
//! is asked about, and told of, items of those alone. The policies in force
//! are those the admin hasn't switched off (`broker::switched_on`).
//!
//! A policy is a safety control, so it fails closed: one that can't answer,
//! or isn't set up, refuses every item it covers, with the failure beside
//! them, never the unfiltered items. That's the one place a plugin not set
//! up isn't simply left out (which would fail open); the Doctor reports it.
//! While the admin's switches can't be read, every item is refused.
//!
//! A policy is told of [`ASKED_AT_ONCE`] items a call at most, so a large
//! library costs neither it nor the server its own size again. It has
//! [`CALLS_AT_ONCE`] at once: what a call takes to come and go isn't waited
//! out for each, and what it holds isn't more the more users ask.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use futures::{StreamExt as _, TryStreamExt as _, future::join_all, stream};
use palantarr_sdk::{Failure, PolicyAnswer, PolicyItem, PolicyQuery, PolicyUser, service, sync::Locked as _};
use tokio::sync::Semaphore;

use crate::{
    api::AppState,
    auth::User,
    broker::Types,
    media::{Deadline, Who, call},
    registry::Plugin,
    users::{Can, ToBrowse},
};

/// The most items a policy is asked about in one call.
pub const ASKED_AT_ONCE: usize = 1_000;
/// The most calls a policy has at once, whoever they're for.
const CALLS_AT_ONCE: usize = 4;

/// Each policy's calls taking turns, [`CALLS_AT_ONCE`] at a time.
#[derive(Clone, Default)]
pub struct Turns(Arc<Mutex<HashMap<String, Arc<Semaphore>>>>);

impl Turns {
    fn of(&self, policy: &str) -> Arc<Semaphore> {
        let mut all = self.0.locked();
        all.entry(policy.to_owned()).or_insert_with(|| Arc::new(Semaphore::new(CALLS_AT_ONCE))).clone()
    }
}

/// The policies in force: every live one offering `policy` the admin hasn't
/// switched off, set up or not.
#[derive(Debug, Default)]
pub struct Policies {
    pub on: Vec<Arc<Plugin>>,
    /// Why none can be told apart (the admin's switches can't be read):
    /// every item is refused.
    pub unreadable: Vec<Failure>,
}

impl Policies {
    /// The policies in force now.
    pub async fn in_force(s: &AppState) -> Policies {
        match crate::broker::switched_on(s, &[], service::POLICY, &Types::All, None).await {
            Ok(on) => Policies { on, unreadable: vec![] },
            Err(unreadable) => Policies { on: vec![], unreadable },
        }
    }

    /// Whether any of them has a say on an item of `media_type`.
    pub fn cover(&self, media_type: &str) -> bool {
        !self.unreadable.is_empty() || self.on.iter().any(|p| covers(p, media_type))
    }
}

/// Whether `policy` has a say on items of `media_type`.
fn covers(policy: &Plugin, media_type: &str) -> bool {
    crate::broker::offered(&policy.manifest, service::POLICY, &Types::one(media_type), None).is_some()
}

/// What the policies decided of some items: one verdict each, and the
/// failure of each policy that couldn't decide (refusing what it covers).
#[derive(Debug)]
pub struct Verdicts {
    pub allowed: Vec<bool>,
    pub failures: Vec<Failure>,
}

/// One verdict per item, every policy's together: allowed only if each
/// policy covering it allows it, and it's of the media types the user is
/// shown ([`User::types`]).
pub async fn verdicts(s: &AppState, user: &User, deadline: Deadline, items: Vec<PolicyItem>) -> Verdicts {
    verdicts_of(&Policies::in_force(s).await, s, user, deadline, items).await
}

/// [`verdicts`], from `policies`.
pub async fn verdicts_of(
    policies: &Policies,
    s: &AppState,
    user: &User,
    deadline: Deadline,
    items: Vec<PolicyItem>,
) -> Verdicts {
    judge(policies, s, user, deadline, &items).await
}

/// Items the policies are asked about, each described only as it's asked.
pub trait Judged: Sync {
    fn count(&self) -> usize;
    fn media_type(&self, i: usize) -> &str;
    fn described(&self, i: usize) -> PolicyItem;
}

impl Judged for Vec<PolicyItem> {
    fn count(&self) -> usize {
        self.len()
    }

    fn media_type(&self, i: usize) -> &str {
        &self[i].media_type
    }

    fn described(&self, i: usize) -> PolicyItem {
        self[i].clone()
    }
}

/// What `policies` say of `items`: each asked about the items it covers
/// alone, and not at all if it covers none.
pub async fn judge(
    policies: &Policies,
    s: &AppState,
    user: &User,
    deadline: Deadline,
    items: &impl Judged,
) -> Verdicts {
    let n = items.count();
    if !policies.unreadable.is_empty() {
        crate::telemetry::record_policy_denials(n as u64, "error");
        return Verdicts { allowed: vec![false; n], failures: policies.unreadable.clone() };
    }
    let shown: Vec<bool> = (0..n).map(|i| user.types.has(items.media_type(i))).collect();
    // Each policy's share of the items, by index.
    let shares: Vec<(&Arc<Plugin>, Vec<usize>)> = policies
        .on
        .iter()
        .map(|p| {
            let mut covered: HashMap<&str, bool> = HashMap::new();
            let mut has_a_say = |t| *covered.entry(t).or_insert_with(|| covers(p, t));
            (p, (0..n).filter(|&i| shown[i] && has_a_say(items.media_type(i))).collect::<Vec<_>>())
        })
        .filter(|(_, share)| !share.is_empty())
        .collect();
    let span =
        tracing::info_span!("policy.evaluate", policies = shares.len(), items = n, denied = tracing::field::Empty);
    let who = Who { http: s.registry.http(), user, grants: &s.grants };
    let pu = PolicyUser { id: user.id.clone(), group: user.group.clone() };
    let answers = {
        use tracing::Instrument as _;
        join_all(
            shares
                .iter()
                .map(|(p, share)| asked(who, p, s.policy_turns.of(&p.manifest.id), &pu, items, share, deadline)),
        )
        .instrument(span.clone())
        .await
    };
    let mut allowed = shown;
    let mut failures = vec![];
    for ((_, share), answer) in shares.iter().zip(answers) {
        let refused = |f: Failure| {
            let (plugin, why) = (&f.plugin, &f.error);
            tracing::warn!(%plugin, group = %user.group, error = %why, "policy didn't answer: what it covers isn't shown");
            crate::telemetry::record_policy_denials(share.len() as u64, "error");
            Failure { error: format!("{why}: nothing it covers is shown until it answers"), ..f }
        };
        let verdicts = match answer {
            Ok(allowed) => allowed,
            Err(f) => {
                failures.push(refused(f));
                vec![false; share.len()]
            }
        };
        for (&i, ok) in share.iter().zip(verdicts) {
            allowed[i] &= ok;
        }
    }
    let denied = allowed.iter().filter(|ok| !**ok).count() as u64;
    span.record("denied", denied);
    crate::telemetry::record_policy_denials(denied, "denied");
    tracing::debug!(parent: &span, policies = shares.len(), items = n, denied, "policy evaluated");
    Verdicts { allowed, failures }
}

/// `policy`'s verdict on each of `items` in `share`, asked in batches, a few
/// at once; or its failure, one batch's being them all's: refused unasked if
/// it isn't set up.
async fn asked(
    who: Who<'_>,
    policy: &Plugin,
    turns: Arc<Semaphore>,
    user: &PolicyUser,
    items: &impl Judged,
    share: &[usize],
    deadline: Deadline,
) -> Result<Vec<bool>, Failure> {
    if let Some(why) = policy.unconfigured() {
        return Err(Failure::not_set_up(policy.manifest.id.clone(), why));
    }
    let calls: Vec<_> =
        share.chunks(ASKED_AT_ONCE).map(|batch| asked_of(who, policy, &turns, user, items, batch, deadline)).collect();
    // In the batches' order, whichever is answered first.
    stream::iter(calls).buffered(CALLS_AT_ONCE).try_concat().await
}

/// `policy`'s verdict on each of `items` in `batch`, in one call, once it's
/// its turn.
async fn asked_of(
    who: Who<'_>,
    policy: &Plugin,
    turns: &Semaphore,
    user: &PolicyUser,
    items: &impl Judged,
    batch: &[usize],
    deadline: Deadline,
) -> Result<Vec<bool>, Failure> {
    let id = &policy.manifest.id;
    let answer = async {
        let _turn = turns.acquire().await.expect("the turns are never closed");
        // Described only now, and sent as it's written: not held here while
        // it waits or is answered.
        let query = PolicyQuery { user: user.clone(), items: batch.iter().map(|&i| items.described(i)).collect() };
        let answer = call::<PolicyAnswer, _>(who, policy, service::POLICY, &query);
        drop(query);
        answer.await
    };
    let said = deadline.within(answer).await.map_err(|e| e.of(id.clone()))?.allowed;
    if said.len() != batch.len() {
        let why = format!("answered {} verdicts for {} items", said.len(), batch.len());
        return Err(Failure::new(id.clone(), why));
    }
    Ok(said)
}

/// Keeps the groups of `groups` the user may see every member of,
/// describing each member to the policies with `describe`: one
/// copy refused refuses the group. The failure of each policy that couldn't
/// decide (refusing what it covers) is added to `failures`.
pub async fn keep_whole<T>(
    s: &AppState,
    user: &User,
    deadline: Deadline,
    groups: Vec<Vec<T>>,
    failures: &mut Vec<Failure>,
    describe: impl Fn(&T) -> PolicyItem,
) -> Vec<Vec<T>> {
    let (kept, failed) = kept_whole(&Policies::in_force(s).await, s, user, deadline, groups, describe).await;
    failures.extend(failed);
    kept
}

/// [`keep_whole`], as `policies` decide: what's kept, and the failures.
pub async fn kept_whole<T>(
    policies: &Policies,
    s: &AppState,
    user: &User,
    deadline: Deadline,
    groups: Vec<Vec<T>>,
    describe: impl Fn(&T) -> PolicyItem,
) -> (Vec<Vec<T>>, Vec<Failure>) {
    let asked = groups.iter().flatten().map(&describe).collect();
    let Verdicts { allowed, failures } = verdicts_of(policies, s, user, deadline, asked).await;
    let mut allowed = allowed.into_iter();
    // Every member's verdict is taken, so the next group starts at its own.
    let kept = groups.into_iter().filter(|g| allowed.by_ref().take(g.len()).fold(true, |all, ok| all & ok)).collect();
    (kept, failures)
}

/// `POST /api/v1/policy/check` (plugin port): which of these items the user
/// a plugin acts for may see, for its own screens. A policy that can't
/// answer refuses what it covers.
pub async fn check(
    Can(user, _): Can<ToBrowse>,
    State(s): State<AppState>,
    Json(items): Json<Vec<PolicyItem>>,
) -> Response {
    Json(verdicts(&s, &user, s.deadline(), items).await.allowed).into_response()
}
