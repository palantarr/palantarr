//! A title searched again soon after its search came to nothing while an
//! indexer failed or was held: when the first of those is asked again
//! ([`Standing::asked_again`]), not at the next scheduled search. After
//! [`TRIES`] such searches in a row it's left to that. So is one with a
//! release blocked only for now, when that may be grabbed again
//! ([`Grabs::next_unblocked`](crate::Grabs::next_unblocked)).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use palantarr_sdk::{Failure, runtime::PluginError};
use serde::{Deserialize, Serialize};

use crate::indexers::{self, Standing};
use crate::{Collection, Keyed};

/// The job that searches again for the titles due ([`due`]), and how
/// often it looks: an indexer's shortest back-off.
pub const JOB: &str = "search-retry";
pub const EVERY_SECS: u64 = 300;
/// The searches in a row that came to nothing while an indexer failed
/// after which a title is still searched again.
pub const TRIES: u32 = 4;

/// When a title is searched again, by its key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retry {
    pub id: String,
    /// Its searches in a row that came to nothing while an indexer failed.
    pub tries: u32,
    /// None once it's been tried [`TRIES`] times, no release of its waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<Utc>>,
}

impl Keyed for Retry {
    const COLLECTION: &'static str = "retries";
    fn key(&self) -> &str {
        &self.id
    }
}

impl Retry {
    /// `before` (none, the first) after another search for title `id`, at
    /// `now`, that came to nothing while `unanswered` failed or were held,
    /// as `standings` hold them: tried again when the first of those is
    /// asked again (one not held, now), unless it's been tried [`TRIES`]
    /// times.
    pub fn after(
        before: Option<Retry>,
        id: &str,
        unanswered: &[Failure],
        standings: &BTreeMap<String, Standing>,
        now: DateTime<Utc>,
    ) -> Retry {
        let tries = before.map_or(0, |r| r.tries) + 1;
        let asked_again = |f: &Failure| standings.get(&f.plugin).and_then(|s| s.asked_again(now)).unwrap_or(now);
        let again = unanswered.iter().map(asked_again).min().unwrap_or(now);
        Retry { id: id.to_owned(), tries, at: (tries <= TRIES).then_some(again) }
    }

    /// Whether it's searched again at `now`.
    pub fn due(&self, now: DateTime<Utc>) -> bool {
        self.at.is_some_and(|at| at <= now)
    }
}

/// After a search for title `id` at `now` that left `unanswered`
/// ([`ReleaseSearch::unanswered`](crate::releases::ReleaseSearch::unanswered)):
/// kept to be searched again ([`Retry::after`]), or at `unblocked` if a
/// release of its may be grabbed again sooner; with neither, forgotten.
/// Said, failing nothing, if that can't be kept.
pub async fn searched(id: &str, unanswered: &[Failure], unblocked: Option<DateTime<Utc>>, now: DateTime<Utc>) {
    let retries = Collection::<Retry>::default();
    let kept = match (unanswered, unblocked) {
        ([], None) => retries.delete(id).await.map(drop),
        ([], at) => retries.put(&Retry { id: id.to_owned(), tries: 0, at }).await,
        _ => match retries.get(id).await {
            Ok(before) => {
                let mut again = Retry::after(before, id, unanswered, &indexers::standings().await, now);
                again.at = again.at.into_iter().chain(unblocked).min();
                retries.put(&again).await
            }
            Err(e) => Err(e),
        },
    };
    if let Err(e) = kept {
        tracing::warn!("{id}'s search not kept to be tried again: {e}");
    }
}

/// Those of the titles `wanted` reads whose search is due again at `now`
/// (with none due, they aren't read). A due title not among them isn't
/// wanted any more: forgotten.
pub async fn due<T: Keyed, F: Future<Output = Result<Vec<T>, PluginError>>>(
    now: DateTime<Utc>,
    wanted: impl FnOnce() -> F,
) -> Result<Vec<T>, PluginError> {
    let retries = Collection::<Retry>::default();
    let due: Vec<Retry> = retries.list().await?.into_iter().filter(|r| r.due(now)).collect();
    if due.is_empty() {
        return Ok(vec![]);
    }
    let wanted = wanted().await?;
    for gone in due.iter().filter(|r| !wanted.iter().any(|t| t.key() == r.id)) {
        retries.delete(&gone.id).await?;
    }
    Ok(wanted.into_iter().filter(|t| due.iter().any(|r| r.id == t.key())).collect())
}
