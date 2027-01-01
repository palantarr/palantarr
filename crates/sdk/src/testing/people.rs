//! Who a [`FakeServer`]'s users are: each in the group `user` until put in
//! another ([`FakeServer::put_in_group`]).

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};

use super::{FakeServer, Shared, grant_of};
use crate::Me;

/// The groups of users put in one, by their id.
pub(super) type People = Mutex<BTreeMap<String, String>>;

impl FakeServer {
    /// Puts `user` (their id) in `group` from now on, as an admin would:
    /// what [`Host::me`](crate::runtime::Host::me) and
    /// [`Host::me_of`](crate::runtime::Host::me_of) say of them.
    pub fn put_in_group(&self, user: &str, group: &str) {
        self.shared.people.lock().unwrap().insert(user.to_owned(), group.to_owned());
    }
}

/// `GET /api/v1/me`: the grant's user, or the one named (`for_user`), whom
/// the plugin has to keep something for.
pub(super) async fn me(
    State(s): State<Arc<Shared>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let named = q.get("for_user").filter(|u| s.docs.lock().unwrap().keys().any(|(owner, _, _)| owner == *u));
    let Some(id) = grant_of(&headers).or_else(|| named.cloned()) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let group = s.people.lock().unwrap().get(&id).cloned().unwrap_or_else(|| "user".into());
    let permissions = ["browse", "request"].map(str::to_owned).to_vec();
    Json(Me { name: id.clone(), id, group, permissions }).into_response()
}
