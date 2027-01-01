//! Who a call is for: the caller middleware, and the user a call was made for.

use std::sync::{Arc, Mutex};

use axum::{
    Json,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use super::Host;
use crate::plugin::Caller;
use crate::sync::{Locked as _, RwLocked as _};
use crate::{
    ErrorBody, GRANT_HEADER, KEY_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_NAME_HEADER, USER_PERMISSIONS_HEADER,
};

tokio::task_local! {
    pub(super) static CALLER: Option<Caller>;
    pub(super) static CHAIN: String;
}

/// The plugins already answering further up the call being answered.
pub(super) fn chain() -> Vec<(&'static str, String)> {
    CHAIN.try_with(Clone::clone).ok().filter(|c| !c.is_empty()).map(|c| (crate::CHAIN_HEADER, c)).into_iter().collect()
}

/// Who the call being answered is for, if the server sent one. Only inside
/// a capability method (or anything it awaits).
pub fn caller() -> Option<Caller> {
    CALLER.try_with(Clone::clone).ok().flatten()
}

/// Whom work that outlasts its call goes on for: the caller it was begun
/// for, with the grant a later call brought ([`Acting::renew`]). A grant
/// lasts minutes, so renew it at each call made for the same work: a
/// session's, each time it's kept alive ([`super::Plugin::session_alive`]).
#[derive(Clone, Default)]
pub struct Acting(Arc<Mutex<Option<Caller>>>);

impl Acting {
    /// For whom the call being answered is.
    pub fn now() -> Self {
        Acting(Arc::new(Mutex::new(caller())))
    }

    /// For `user`, with `grant`.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn of(user: &str, grant: &str) -> Self {
        Acting(Arc::new(Mutex::new(Some(calling(user, grant)))))
    }

    /// The call being answered brought a newer grant. A call for anyone
    /// else changes nothing.
    pub fn renew(&self) {
        let (mut kept, now) = (self.0.locked(), caller());
        if now.is_some() && kept.as_ref().map(|c| &c.user) == now.as_ref().map(|c| &c.user) {
            *kept = now;
        }
    }

    /// Does `work` as if the call were still being answered: [`caller`] and
    /// a [`Host`]'s calls are for whom it was.
    pub async fn run<F: Future>(&self, work: F) -> F::Output {
        let caller = self.0.locked().clone();
        CALLER.scope(caller, work).await
    }
}

/// Keeps the call's user and grant where [`caller`] (and [`Host`]) can find
/// them while it's answered.
/// A registered plugin answers only the server ([`crate::sent_by_the_server`]).
/// `None`: go on. Shown a key it doesn't hold, the server may have issued
/// one whose answer was lost: it registers again soon (at most once a
/// second), and the server, finding it doesn't hold that key, issues another.
/// Refused, the connection is closed: one routed here by a stale address (a
/// rolled pod's, now this plugin's) is made again, and reaches its plugin.
pub(super) fn from_the_server(host: Option<&Host>, req: &Request) -> Option<Response> {
    let host = host?;
    let shown = req.headers().get(KEY_HEADER).and_then(|v| v.to_str().ok());
    let key = host.inner.key.reading();
    (!crate::sent_by_the_server(req.uri().path(), shown, key.as_deref())).then(|| {
        if shown.is_some() {
            host.inner.asked.notify_one();
        }
        let refused = ErrorBody::new("only the server this plugin is registered with may call it");
        (StatusCode::UNAUTHORIZED, [(header::CONNECTION, "close")], Json(refused)).into_response()
    })
}

pub(super) async fn remember_caller(req: Request, next: Next) -> Response {
    let caller = from_headers(req.headers());
    let chain = req.headers().get(crate::CHAIN_HEADER).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    CALLER.scope(caller, CHAIN.scope(chain, next.run(req))).await
}

fn from_headers(h: &HeaderMap) -> Option<Caller> {
    let get = |name: &str| h.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned).filter(|v| !v.is_empty());
    let permissions = get(USER_PERMISSIONS_HEADER)
        .map(|p| p.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();
    Some(Caller {
        user: get(USER_HEADER)?,
        name: get(USER_NAME_HEADER).unwrap_or_default(),
        group: get(USER_GROUP_HEADER).unwrap_or_default(),
        permissions,
        grant: get(GRANT_HEADER)?,
    })
}

/// A call for `user`, as the server makes one.
#[cfg(any(test, feature = "testing"))]
fn calling(user: &str, grant: &str) -> Caller {
    Caller { user: user.into(), name: user.into(), group: String::new(), permissions: vec![], grant: grant.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ada(grant: &str) -> Option<Caller> {
        Some(calling("ada", grant))
    }

    #[tokio::test]
    async fn work_goes_on_for_its_caller_with_the_newest_grant() {
        let acting = CALLER.scope(ada("one"), async { Acting::now() }).await;
        let grant = async || acting.run(async { caller() }).await.map(|c| c.grant);
        assert_eq!(grant().await.as_deref(), Some("one"));
        CALLER.scope(ada("two"), async { acting.renew() }).await;
        assert_eq!(grant().await.as_deref(), Some("two"));
        CALLER.scope(Some(calling("bob", "three")), async { acting.renew() }).await;
        CALLER.scope(None, async { acting.renew() }).await;
        assert_eq!(grant().await.as_deref(), Some("two"), "someone else's call, or no one's");
    }
}
