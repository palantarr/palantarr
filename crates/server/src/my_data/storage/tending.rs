//! When copies are made without being asked for, and whom it's told that
//! none are.

use std::{collections::HashMap, sync::Arc, time::Duration};

use chrono::{DateTime, TimeDelta, Utc};
use palantarr_api::own_storage::{CopyOptions, CopyWhen};
use palantarr_sdk::{
    EmitEvent,
    events::{OWN_COPY_FAILED, OwnCopyFailed},
};
use palantarr_store::user_storage::UserStorage;
use tokio::sync::Semaphore;

use super::{
    copying,
    links::{Link, State, kept, text},
};
use crate::api::AppState;

/// How often it's looked at whether one is due.
const EVERY: Duration = Duration::from_secs(60);
/// How many are made at once, everyone's.
const AT_ONCE: usize = 2;
/// Something changed: a copy is made once nothing more has for this long,
const SETTLED: TimeDelta = TimeDelta::minutes(2);
/// or things have been changing for this long,
const CHANGING: TimeDelta = TimeDelta::minutes(15);
/// and no sooner after the last.
const APART: TimeDelta = TimeDelta::minutes(15);
/// Looked at however little is seen to change: plugins hold things of a
/// user's that the server doesn't see change.
const LOOKED: TimeDelta = TimeDelta::hours(24);

/// A mark that isn't the last copy's: when it was first seen, and since
/// when there's been one that isn't.
#[derive(Clone)]
struct Changed {
    mark: String,
    seen: DateTime<Utc>,
    since: DateTime<Utc>,
}

/// Makes the copies that are due, for as long as the server runs.
pub async fn run(s: AppState) {
    let mut tick = tokio::time::interval(EVERY);
    let (mut changed, turns) = (HashMap::new(), Arc::new(Semaphore::new(AT_ONCE)));
    loop {
        tick.tick().await;
        crate::start::turn("own storage", async {
            if let Err(error) = tend(&s, &mut changed, &turns, Utc::now()).await {
                tracing::warn!(%error, "own storage: copies aren't looked at: again in a minute");
            }
        })
        .await;
    }
}

type Seen = HashMap<(String, String), Changed>;

async fn tend(
    s: &AppState,
    seen: &mut Seen,
    turns: &Arc<Semaphore>,
    now: DateTime<Utc>,
) -> palantarr_store::Result<()> {
    let all = s.store.all_storage().await?;
    seen.retain(|(owner, id), _| all.iter().any(|one| one.owner == *owner && one.id == *id));
    for one in all {
        let (state, options) = (kept::<State>(&one.state), kept::<CopyOptions>(&one.options));
        let key = (one.owner.clone(), one.id.clone());
        let changed = match options.when {
            CopyWhen::Soon => noted(seen.remove(&key), s.store.changed_mark(&one.owner).await?, &state, now),
            _ => None,
        };
        let is_due = due(&state, options.when, changed.as_ref(), now);
        seen.extend(changed.map(|c| (key, c)));
        if is_due {
            tokio::spawn(make(s.clone(), one, turns.clone()));
        }
    }
    Ok(())
}

fn noted(was: Option<Changed>, mark: String, state: &State, now: DateTime<Utc>) -> Option<Changed> {
    if mark == state.mark {
        return None;
    }
    Some(match was {
        Some(was) if was.mark == mark => was,
        Some(was) => Changed { mark, seen: now, since: was.since },
        None => Changed { mark, seen: now, since: now },
    })
}

fn due(state: &State, when: CopyWhen, changed: Option<&Changed>, now: DateTime<Utc>) -> bool {
    if when == CopyWhen::Asked {
        return false;
    }
    if let Some(failed) = &state.failed {
        return now >= failed.next();
    }
    let Some(looked) = state.checked_at else { return true };
    let past = |by: TimeDelta| now - looked >= by;
    match when {
        CopyWhen::Asked => false,
        CopyWhen::Daily => past(TimeDelta::days(1)),
        CopyWhen::Weekly => past(TimeDelta::weeks(1)),
        CopyWhen::Soon => {
            let rests = |c: &Changed| now - c.seen >= SETTLED || now - c.since >= CHANGING;
            past(LOOKED) || (past(APART) && changed.is_some_and(rests))
        }
    }
}

/// Makes one, in its turn, for its user as they are now; one who may not
/// be here any more has none made.
async fn make(s: AppState, one: UserStorage, turns: Arc<Semaphore>) {
    let Some(making) = s.copies.begin(&one.owner, &one.id) else { return };
    let Ok(_turn) = turns.acquire_owned().await else { return };
    let Some(user) = crate::users::known(&s, &one.owner).await else { return };
    if !copying::copy(&s, &user, &one, making).await {
        tell(&s, &one, Utc::now()).await;
    }
}

/// Tells its user, once, that none has been made for long.
async fn tell(s: &AppState, one: &UserStorage, now: DateTime<Utc>) {
    let Ok(all) = s.store.storage_of(&one.owner).await else { return };
    let Some(one) = all.iter().find(|o| o.id == one.id) else { return };
    let mut state: State = kept(&one.state);
    let Some(failed) = state.failed.as_mut().filter(|f| !f.told && f.long(now)) else { return };
    failed.told = true;
    let storage = Link::open(s.sealer.as_ref(), one).map_or_else(|_| one.plugin.clone(), |l| l.label);
    let payload = OwnCopyFailed { owner: one.owner.clone(), storage, since: failed.since };
    if let Err(error) = s.store.set_storage_state(&one.owner, &one.id, &text(&state)).await {
        tracing::warn!(%error, "own storage: told again next time");
        return;
    }
    let event = EmitEvent {
        kind: OWN_COPY_FAILED.into(),
        payload: serde_json::to_value(payload).expect("the event is plain JSON"),
        users: vec![one.owner.clone()],
        ..Default::default()
    };
    crate::events::told(s, &one.plugin, event).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minutes: i64) -> DateTime<Utc> {
        "2027-03-04T00:00:00Z".parse::<DateTime<Utc>>().unwrap() + TimeDelta::minutes(minutes)
    }

    #[tokio::test]
    async fn its_user_is_told_once_when_none_was_made_for_a_day() {
        let store = palantarr_store::Store::in_memory().await.unwrap();
        let s = AppState::new(crate::registry::Registry::new(), store.clone(), None, true);
        let mut state = State::default();
        state.failing("no".into(), false, at(0));
        let one = |t: &str| t.to_owned();
        let one = UserStorage {
            owner: one("ada"),
            id: one("1"),
            plugin: one("shelf"),
            link: one(""),
            options: one("{}"),
            state: text(&state),
        };
        store.add_storage(&one).await.unwrap();
        let mut heard = s.events.subscribe();
        tell(&s, &one, at(23 * 60)).await;
        assert!(heard.try_recv().is_err());
        tell(&s, &one, at(24 * 60)).await;
        let event = heard.try_recv().unwrap().event.clone();
        assert_eq!((event.kind.as_str(), event.users), (OWN_COPY_FAILED, vec!["ada".to_owned()]));
        assert!(!event.payload.to_string().contains("no\""), "why is for the app alone: {}", event.payload);
        tell(&s, &one, at(48 * 60)).await;
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn a_copy_is_due_as_its_user_chose() {
        let never = State::default();
        let state = State { checked_at: Some(at(0)), ..Default::default() };
        for when in [CopyWhen::Soon, CopyWhen::Daily, CopyWhen::Weekly] {
            assert!(due(&never, when, None, at(0)) && !due(&state, when, None, at(60)), "{when:?}");
        }
        assert!(!due(&never, CopyWhen::Asked, None, at(0)));
        assert!(due(&state, CopyWhen::Daily, None, at(24 * 60)) && due(&state, CopyWhen::Soon, None, at(24 * 60)));
        assert!(
            !due(&state, CopyWhen::Weekly, None, at(24 * 60)) && due(&state, CopyWhen::Weekly, None, at(7 * 24 * 60))
        );

        let mut failed = state;
        failed.failing("no".into(), false, at(100));
        assert!(!due(&failed, CopyWhen::Daily, None, at(110)) && due(&failed, CopyWhen::Daily, None, at(115)));
        assert!(!due(&failed, CopyWhen::Asked, None, at(1000)));
    }

    #[test]
    fn one_soon_after_a_change_waits_until_it_settles_but_not_forever() {
        let state = State { checked_at: Some(at(0)), mark: "1".into(), ..Default::default() };
        assert!(noted(None, "1".into(), &state, at(1)).is_none());
        let is_due = |c: &Changed, m| due(&state, CopyWhen::Soon, Some(c), at(m));
        let first = noted(None, "2".into(), &state, at(20)).unwrap();
        assert!(!is_due(&first, 21) && is_due(&first, 22));
        let mut going = first;
        for m in 21..35 {
            going = noted(Some(going), m.to_string(), &state, at(m)).unwrap();
            assert!(!is_due(&going, m), "{m}");
        }
        assert!(is_due(&noted(Some(going), "x".into(), &state, at(35)).unwrap(), 35));
        let early = noted(None, "2".into(), &state, at(1)).unwrap();
        assert!(!is_due(&early, 14) && is_due(&early, 15), "no sooner after the last");
    }
}
