//! The merged views over every plugin: media types, the library and search;
//! and, for a plugin acting for a user, another plugin's requests. None of it
//! knows what a media type is; it asks the plugins that declared the
//! capability and merges what comes back.

mod breaker;
mod cache;
mod calls;
mod held;
mod merge;
mod reading;
mod requests;
mod routes;
mod shared;
mod summary;

use std::{future::Future, sync::Arc, time::Duration};

use futures::future::join_all;

use crate::{api::AppState, auth::User, body::CallFailed, broker::Types, registry::Plugin};

pub(crate) use self::calls::sent;
use self::routes::media_types_shown;
pub use self::{
    breaker::{Breaker, RETRY_FIRST, RETRY_MAX},
    cache::{CACHE_TTL, LIBRARIES_MAX, Libraries, Library, MediaCache, STALE_FOR, libraries},
    calls::{Who, call, call_as_server, get, post},
    held::{HeldItem, HeldLibrary, held},
    merge::{Copy, item_for_policy, media_types, merge_fields, visible_merged, visible_unmerged},
    requests::{
        Seen, Unchecked, described, may_see, request_allowed_for, request_from, request_status_from, requested,
    },
    routes::{OfTypes, list_media_types, search},
    shared::Shared,
    summary::{BROWSE_VALUES, library_summary},
};
pub use palantarr_sdk::{Failure, FromPlugin, LibraryCount, LibrarySummary, MediaTypeView};

/// How long one plugin gets to answer a fan-out call.
pub const PLUGIN_TIMEOUT: Duration = Duration::from_secs(15);

/// How long a merged view or a brokered call takes at most, every plugin it
/// asks included.
pub const VIEW_DEADLINE: Duration = Duration::from_secs(20);

/// When a merged view (or a brokered call) answers by: every plugin it
/// asks, at every step (fan-out, policies, artwork), gets what's left of
/// it, and one that hasn't answered by then is reported failed.
#[derive(Clone, Copy, Debug)]
pub struct Deadline(tokio::time::Instant);

impl Deadline {
    pub fn after(d: Duration) -> Deadline {
        Deadline(tokio::time::Instant::now() + d)
    }

    /// `call`'s answer, or, once the deadline passes, that it timed out.
    pub async fn within<T>(self, call: impl Future<Output = Result<T, CallFailed>>) -> Result<T, CallFailed> {
        tokio::time::timeout_at(self.0, call)
            .await
            .unwrap_or_else(|_| Err(CallFailed::timed_out("timed out: the call's deadline passed")))
    }
}

/// The plugins a merged view asks: those serving it (`broker::serving`),
/// and a failure for each known one that isn't registered (principle 3:
/// missed, not quietly absent). One not set up isn't among them, nor a
/// failure: that's a setup state, the Doctor's to report.
pub struct Providers {
    pub ready: Vec<Arc<Plugin>>,
    pub missing: Vec<Failure>,
}

/// Calls every plugin in `plugins` at once, and splits what they answered
/// from who failed or is missing. One plugin failing never fails the rest.
pub async fn fan_out<T, F, Fut>(plugins: &Providers, deadline: Deadline, call: F) -> (Vec<(String, T)>, Vec<Failure>)
where
    F: Fn(&Plugin) -> Fut,
    Fut: Future<Output = Result<T, CallFailed>>,
{
    let mut failures = plugins.missing.clone();
    let results = join_all(plugins.ready.iter().map(|p| deadline.within(call(p)))).await;
    let mut ok = vec![];
    for (p, result) in plugins.ready.iter().zip(results) {
        let plugin = p.manifest.id.clone();
        match result {
            Ok(v) => ok.push((plugin, v)),
            Err(e) => {
                tracing::warn!(%plugin, error = %e, "plugin call failed");
                failures.push(e.of(plugin));
            }
        }
    }
    (ok, failures)
}

/// The plugins serving `service` for any of `types` the user is shown
/// (`broker::serving`), and the known ones that aren't registered: a plugin offering none of
/// them is never asked, so its failures aren't the view's. One answering
/// from its one account is asked only for its user (`accounts`). A plugin asking
/// on a user's behalf is left out: it never calls itself.
pub async fn with(s: &AppState, service: &str, types: &Types, asking: &User) -> Providers {
    let types = &types.within(&asking.types);
    let via: Vec<&str> = asking.via.as_deref().into_iter().collect();
    let mut missing = s.registry.missing(&via, service, types);
    match crate::broker::serving(s, &via, service, types, None).await {
        Ok(serving) => {
            let (ready, unread) = crate::accounts::asked_for(s, service, Some(asking), serving.ready).await;
            missing.extend(unread);
            Providers { ready, missing }
        }
        Err(refused) => {
            missing.extend(refused);
            Providers { ready: vec![], missing }
        }
    }
}

/// A query string's comma-separated list (`media_types=a,b`), its blank
/// entries dropped.
pub fn comma_list(v: &str) -> Vec<String> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// [`comma_list`], for a query parameter read with serde.
pub fn comma_separated<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(comma_list(&<String as serde::Deserialize>::deserialize(d)?))
}
