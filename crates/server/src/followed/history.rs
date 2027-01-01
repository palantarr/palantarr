//! A server followed that isn't the one it was: put back from a backup,
//! begun again, or short of its last writes. What it says of its runs
//! ([`palantarr_store::history`]) shows how far this side's bases still
//! hold; past that, everything is pulled and sent again. A copy there only
//! older than the one last in step is sent this side's, never taken over
//! it; one written there since is settled as any change on both sides.

use palantarr_api::SyncRun;
use palantarr_store::{
    history::{Run, in_common},
    sync::{Base, Change, Cursor},
};

use crate::{
    api::AppState,
    follow::{Follow, followed, stored},
    places::PLACES,
};

/// Keeps the `runs` the server says it had, if they're not the ones known:
/// whether everything is to be pulled again, from the start.
pub(crate) async fn begun_again(
    s: &AppState,
    f: &Follow,
    cursor: Cursor,
    runs: Option<Vec<SyncRun>>,
) -> Result<bool, String> {
    let Some(runs) = runs else { return Ok(false) };
    let runs: Vec<Run> = runs.into_iter().map(|r| Run { id: r.id, first: r.first }).collect();
    let known = s.store.sync_runs(&f.server, &f.owner).await.map_err(stored)?;
    let common = in_common(&known, &runs);
    // What was sent since the last pull may be past what that saw.
    let past = cursor.pulled.max(cursor.sent) > common;
    if past {
        tracing::warn!(server = %f.server, "following: the server was put back or begun again: all of it is read again");
    }
    let from = past.then_some(common);
    s.store.set_sync_runs(&f.server, &f.owner, &runs, from).await.map_err(stored)?;
    Ok(past)
}

/// What the bases say of a change, while everything is pulled again.
pub(crate) enum Met {
    /// As usual, with the base that holds.
    As(Option<Base>),
    /// Nothing to take: in step, or this side's is to be sent.
    Settled,
}

/// Meets the server's change `c`, whose base here is `base`, `common` the
/// last of its changes that were there before.
pub(crate) async fn met(
    s: &AppState,
    f: &Follow,
    c: &Change,
    base: Option<Base>,
    common: Option<i64>,
) -> Result<Met, String> {
    let at = followed(f, c);
    let (Some(common), Some(b)) = (common, base) else { return Ok(Met::As(base)) };
    let Some(by) = s.store.sync_unmet(at).await.map_err(stored)? else { return Ok(Met::As(base)) };
    // A place's base doesn't say the server's version.
    let place = c.collection == PLACES;
    if !place && by.is_some_and(|seq| seq <= common) {
        // Agreed before they parted: it holds.
        return Ok(Met::As(base));
    }
    if c.seq > common || place {
        s.store.set_sync_base(at, None).await.map_err(stored)?;
        return Ok(Met::As(None));
    }
    let holds = match b.remote.cmp(&c.version) {
        std::cmp::Ordering::Less => return Ok(Met::As(base)),
        std::cmp::Ordering::Equal => Some(b),
        std::cmp::Ordering::Greater => c.body.as_ref().map(|_| Base { local: 0, remote: c.version }),
    };
    s.store.set_sync_base(at, holds).await.map_err(stored)?;
    Ok(Met::Settled)
}
