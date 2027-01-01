//! The fake server's policies: what a user may see, as a test says.

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::State, routing::post};

use super::{FakeServer, Shared};
use crate::PolicyItem;

/// Whether the user a call is for may see an item.
type Allows = dyn Fn(&PolicyItem) -> bool + Send + Sync;

/// Everything is allowed until a test says what is.
#[derive(Default)]
pub(super) struct Policies(Mutex<Option<Arc<Allows>>>);

pub(super) fn routes() -> Router<Arc<Shared>> {
    Router::new().route("/api/v1/policy/check", post(check))
}

async fn check(State(s): State<Arc<Shared>>, Json(items): Json<Vec<PolicyItem>>) -> Json<Vec<bool>> {
    let allows = s.policies.0.lock().unwrap().clone();
    Json(items.iter().map(|i| allows.as_ref().is_none_or(|a| a(i))).collect())
}

impl FakeServer {
    /// Lets a user see only the items `allows` does.
    pub fn limit(&self, allows: impl Fn(&PolicyItem) -> bool + Send + Sync + 'static) {
        *self.shared.policies.0.lock().unwrap() = Some(Arc::new(allows));
    }
}
