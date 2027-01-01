//! A plugin whose own store names a user has to say so
//! ([`Manifest::names_users`]), or what it holds of them would be missing
//! from what they take away: a [`FakeServer`] fails the test of one that
//! writes a user's id (a test's are at `example.com`) in a collection it
//! doesn't declare.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use axum::{Json, extract::State};
use serde_json::{Value, json};

use super::{At, FakeServer, Shared};
use crate::{KEY_HEADER, Manifest, Registration, http};

/// A test user's id ends so.
const TESTERS: &str = "@example.com";

/// Where a [`FakeServer`]'s own host says it is, with no plugin behind it.
pub(super) const NOWHERE: &str = "http://127.0.0.1:9";

#[derive(Default)]
pub(super) struct Named {
    /// The collections declared, by every plugin registered; none, none has
    /// (the store alone is being tested).
    declared: Mutex<Option<BTreeSet<String>>>,
    /// Those a user's id was written in, each with the first key.
    written: Mutex<BTreeMap<String, String>>,
}

impl Named {
    /// Notes `value`, written `at`, if it's a plugin's own and names a user.
    pub(super) fn wrote(&self, (owner, collection, key): &At, value: &Value) {
        if owner.is_empty() && (key.contains(TESTERS) || value.to_string().contains(TESTERS)) {
            self.written.lock().unwrap().entry(collection.clone()).or_insert_with(|| key.clone());
        }
    }

    /// The collections naming a user that aren't declared to.
    fn undeclared(&self) -> Vec<String> {
        let Some(declared) = self.declared.lock().unwrap().clone() else { return vec![] };
        let written = self.written.lock().unwrap();
        written.iter().filter(|(c, _)| !declared.contains(*c)).map(|(c, key)| format!("{c} (at {key:?})")).collect()
    }
}

/// `POST /api/v1/plugins`: registers any plugin, noting what it declares.
/// One that's [`NOWHERE`] isn't asked: Windows takes two seconds to refuse a
/// closed port, and every test with a host of its own would wait them.
pub(super) async fn registered(State(s): State<Arc<Shared>>, Json(r): Json<Registration>) -> Json<Value> {
    if r.url != NOWHERE {
        let manifest = http::Client::new().get(format!("{}/v1/manifest", r.url)).header(KEY_HEADER, "fake-key");
        if let Some(m) = manifest.send().await.ok().and_then(|r| r.json::<Manifest>().ok()) {
            let mut declared = s.named.declared.lock().unwrap();
            declared.get_or_insert_default().extend(m.names_users.into_iter().map(|c| c.collection));
        }
    }
    Json(json!({ "key": "fake-key", "settings_version": 1, "features": crate::features::names() }))
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        let undeclared = self.shared.named.undeclared();
        assert!(
            undeclared.is_empty() || std::thread::panicking(),
            "the plugin keeps a user's id in collections of its own that its manifest's `names_users` doesn't declare: \
             {}. Say there whether `take_user_data` gives it to them, or why it isn't theirs",
            undeclared.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        NamesUsers,
        runtime::{Expect, Plugin},
    };

    struct Keeps(Vec<NamesUsers>);

    #[async_trait::async_trait]
    impl Plugin for Keeps {
        fn manifest(&self) -> Manifest {
            Manifest { user_data: true, names_users: self.0.clone(), ..Manifest::new("keeps", "Keeps", "1") }
        }
    }

    /// What isn't declared once a plugin declaring `declared` writes `value`.
    async fn undeclared(declared: Vec<NamesUsers>, value: Value) -> Vec<String> {
        let server = FakeServer::start().await;
        let _served = server.serve(Keeps(declared)).await;
        let _ = server.host().store().put("asked", "1", &value, Expect::Any).await.unwrap();
        let found = server.shared.named.undeclared();
        server.shared.named.written.lock().unwrap().clear();
        found
    }

    #[tokio::test]
    async fn a_users_id_in_an_undeclared_collection_is_told() {
        let of_ada = json!({ "owner": "ada@example.com" });
        assert_eq!(undeclared(vec![], of_ada.clone()).await, ["asked (at \"1\")"]);
        assert!(undeclared(vec![NamesUsers::given("asked")], of_ada).await.is_empty());
        assert!(undeclared(vec![], json!({ "title": "A thing" })).await.is_empty(), "names no one");
    }
}
