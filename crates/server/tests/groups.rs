//! Groups an admin makes, through a real server: what each may do is what
//! was chosen for it and nothing else, nobody gives what they don't hold,
//! and a group removed grants nothing.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use reqwest::Method as M;
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";
const CY: &str = "cy@example.com";

/// The API as each of its users: ada (admin), bo and cy (users).
struct Api(common::Server);

impl Api {
    async fn start() -> Api {
        let api = Api(common::Server::start(None, true).await);
        for who in [ADA, BO, CY] {
            assert_eq!(api.call(M::GET, "me", who, None).await.0, 200);
        }
        api
    }

    async fn call(&self, method: M, path: &str, who: &str, body: Option<Value>) -> (u16, Value) {
        let mut r = reqwest::Client::new()
            .request(method, format!("{}/api/v1/{path}", self.0.ui))
            .header("X-Auth-Request-Email", who);
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await.unwrap();
        (r.status().as_u16(), serde_json::from_str(&r.text().await.unwrap()).unwrap_or(Value::Null))
    }

    /// Makes a group as ada: its id.
    async fn group(&self, label: &str, permissions: &[&str]) -> String {
        let body = json!({ "label": label, "permissions": permissions });
        let (status, made) = self.call(M::POST, "groups", ADA, Some(body)).await;
        assert_eq!((status, &made["label"], &made["builtin"]), (201, &json!(label), &json!(false)), "{made}");
        assert_eq!(made["permissions"], json!(permissions));
        made["id"].as_str().unwrap().to_owned()
    }

    async fn put_in(&self, who: &str, group: &str, by: &str) -> u16 {
        self.call(M::PUT, &format!("users/{who}"), by, Some(json!({ "group": group }))).await.0
    }

    async fn permissions(&self, who: &str) -> Value {
        self.call(M::GET, "me", who, None).await.1["permissions"].clone()
    }

    async fn change(&self, group: &str, by: &str, change: Value) -> (u16, Value) {
        self.call(M::PUT, &format!("groups/{group}"), by, Some(change)).await
    }

    async fn remove(&self, group: &str) -> (u16, Value) {
        self.call(M::DELETE, &format!("groups/{group}"), ADA, None).await
    }
}

#[tokio::test]
async fn a_group_an_admin_made_has_only_its_permissions() {
    let api = Api::start().await;
    let family = api.group("Family", &["browse", "own_settings"]).await;
    assert_eq!(api.put_in(BO, &family, ADA).await, 200);
    assert_eq!(api.permissions(BO).await, json!(["browse", "own_settings"]));
    assert_eq!(api.call(M::GET, "settings", BO, None).await.0, 200);
    assert_eq!(api.call(M::GET, "users", BO, None).await.0, 403);

    // Changed, it's so at once for who's in it; renamed, nothing else is.
    let (status, changed) = api.change(&family, ADA, json!({ "permissions": ["browse"] })).await;
    assert_eq!((status, &changed["label"]), (200, &json!("Family")), "{changed}");
    assert_eq!(api.permissions(BO).await, json!(["browse"]));
    assert_eq!(api.call(M::GET, "settings", BO, None).await.0, 403);
    let (status, renamed) = api.change(&family, ADA, json!({ "label": " Household " })).await;
    assert_eq!((status, &renamed["label"], &renamed["id"]), (200, &json!("Household"), &json!(family)));
    assert_eq!(api.permissions(BO).await, json!(["browse"]));

    // Listed with what each may do, the built-in ones too.
    let (_, listed) = api.call(M::GET, "users", ADA, None).await;
    let of = |id: &str| listed["groups"].as_array().unwrap().iter().find(|g| g["id"] == id).unwrap().clone();
    assert_eq!(of(&family)["permissions"], json!(["browse"]));
    assert_eq!((&of("guest")["permissions"], &of("guest")["builtin"]), (&json!(["browse"]), &json!(true)));
}

#[tokio::test]
async fn keeping_offline_is_everyones_who_may_download_but_a_permission_of_its_own() {
    let api = Api::start().await;
    for who in [ADA, BO] {
        let may = api.permissions(who).await;
        let has = |p: &str| may.as_array().unwrap().contains(&json!(p));
        assert!(has("keep_offline") && has("download_media"), "{who}: {may}");
    }
    assert_eq!(api.put_in(BO, "guest", ADA).await, 200);
    assert_eq!(api.permissions(BO).await, json!(["browse"]));
}

#[tokio::test]
async fn a_group_with_users_is_not_removed() {
    let api = Api::start().await;
    let family = api.group("Family", &["browse"]).await;
    assert_eq!(api.put_in(BO, &family, ADA).await, 200);
    let (status, why) = api.remove(&family).await;
    assert_eq!(status, 409);
    assert!(why.to_string().contains("1 user"), "says how many to move: {why}");
    assert_eq!(api.permissions(BO).await, json!(["browse"]));

    assert_eq!(api.put_in(BO, "user", ADA).await, 200);
    assert_eq!(api.remove(&family).await.0, 204);
    assert_eq!(api.remove(&family).await.0, 404);
    assert_eq!(api.put_in(BO, &family, ADA).await, 422, "gone");
    // One made again by the same name is another: nothing kept for the
    // first is the second's.
    assert_ne!(api.group("Family", &["browse"]).await, family);
}

#[tokio::test]
async fn an_admin_by_the_deployment_does_not_hold_a_group_they_were_in() {
    let store = palantarr_store::Store::in_memory().await.unwrap();
    let state = |admins: Vec<String>| {
        palantarr_server::api::AppState::new(palantarr_server::registry::Registry::new(), store.clone(), None, true)
            .with_login_secret(common::LOGIN_SECRET)
            .with_admins(admins)
    };
    let before = Api(common::Server::serve(state(vec![ADA.into()])).await);
    assert_eq!(before.call(M::GET, "me", BO, None).await.0, 200);
    let family = before.group("Family", &["browse"]).await;
    assert_eq!(before.put_in(BO, &family, ADA).await, 200);
    // Named since: they can't be moved, so they don't hold it back.
    let after = Api(common::Server::serve(state(vec![ADA.into(), BO.into()])).await);
    assert_eq!(after.remove(&family).await.0, 204);
}

#[tokio::test]
async fn nobody_gives_a_permission_they_do_not_hold() {
    let api = Api::start().await;
    let helpers = api.group("Helpers", &["browse", "manage_users"]).await;
    let family = api.group("Family", &["browse", "request"]).await;
    assert_eq!(api.put_in(BO, &helpers, ADA).await, 200);

    // By a new group, a change to one (their own too), or moving someone.
    let more = json!({ "label": "More", "permissions": ["browse", "manage_plugins"] });
    let (status, why) = api.call(M::POST, "groups", BO, Some(more)).await;
    assert_eq!(status, 403);
    assert!(why.to_string().contains("manage_plugins"), "names it: {why}");
    let own = json!({ "permissions": ["browse", "manage_users", "run_fixes"] });
    assert_eq!(api.change(&helpers, BO, own).await.0, 403);
    assert_eq!(api.put_in(BO, "admin", BO).await, 403);
    assert_eq!(api.put_in(CY, "admin", BO).await, 403);
    assert_eq!(api.permissions(BO).await, json!(["browse", "manage_users"]));

    // What they hold they may; what a group already has isn't theirs to
    // give, but stays as they change the rest.
    let (status, _) = api.change(&family, BO, json!({ "permissions": ["browse", "request", "manage_users"] })).await;
    assert_eq!(status, 200);
    assert_eq!(api.put_in(CY, "guest", BO).await, 200);
    // And no one who doesn't manage users does any of it.
    for (method, path) in [(M::POST, "groups".to_owned()), (M::PUT, format!("groups/{family}"))] {
        let body = json!({ "label": "Mine", "permissions": ["browse"] });
        assert_eq!(api.call(method, &path, CY, Some(body)).await.0, 403);
    }
    assert_eq!(api.call(M::DELETE, &format!("groups/{family}"), CY, None).await.0, 403);
}

#[tokio::test]
async fn the_built_in_groups_and_the_last_admin_stay() {
    let api = Api::start().await;
    for group in ["admin", "user", "guest"] {
        assert_eq!(api.remove(group).await.0, 409, "{group}");
        assert_eq!(api.change(group, ADA, json!({ "permissions": ["browse"] })).await.0, 409, "{group}");
        assert_eq!(api.change(group, ADA, json!({ "label": "Other" })).await.0, 409, "{group}");
    }
    // A group that manages users doesn't stand in for an admin.
    let managers = api.group("Managers", &["browse", "manage_users"]).await;
    assert_eq!(api.put_in(ADA, &managers, ADA).await, 409);
    assert_eq!(api.change("nobody", ADA, json!({ "label": "X" })).await.0, 404);
}

#[tokio::test]
async fn a_group_needs_a_name_of_its_own_and_permissions_there_are() {
    let api = Api::start().await;
    let family = api.group("Family", &[]).await;
    for label in ["", "  ", "family", "GUEST", "a\nb", &"x".repeat(61)] {
        let (status, _) = api.call(M::POST, "groups", ADA, Some(json!({ "label": label, "permissions": [] }))).await;
        assert!([409, 422].contains(&status), "{label:?}: {status}");
    }
    let unknown = json!({ "label": "Wizards", "permissions": ["cast_spells"] });
    assert_eq!(api.call(M::POST, "groups", ADA, Some(unknown)).await.0, 422);
    // Its own name, written another way, is still its own.
    assert_eq!(api.change(&family, ADA, json!({ "label": "FAMILY" })).await.0, 200);
    let other = api.group("Friends", &[]).await;
    assert_eq!(api.change(&other, ADA, json!({ "label": "family" })).await.0, 409);
}

#[tokio::test]
async fn a_group_removed_leaves_the_frontends_that_named_it_no_wider() {
    let api = Api::start().await;
    let (kids, family) = (api.group("Kids", &["browse"]).await, api.group("Family", &["browse"]).await);
    for (slug, groups) in [("play", vec![&kids]), ("den", vec![&kids, &family])] {
        let fe = json!({ "slug": slug, "name": slug, "allowed_groups": groups });
        assert_eq!(api.call(M::POST, "frontends", ADA, Some(fe)).await.0, 201);
    }
    let locks = json!({ "locks": [{ "group": kids, "frontend_slug": "play" }] });
    assert_eq!(api.call(M::PUT, "frontends/locks", ADA, Some(locks)).await.0, 200);

    assert_eq!(api.remove(&kids).await.0, 204);
    let (_, left) = api.call(M::GET, "frontends", ADA, None).await;
    assert_eq!(left["locks"], json!([]));
    // Open to that group alone, it's now the admins'; never everyone's.
    assert_eq!(left["frontends"][0]["allowed_groups"], json!(["admin"]), "{left}");
    assert_eq!(left["frontends"][1]["allowed_groups"], json!([family]));
    assert_eq!(api.call(M::GET, "frontends/play/bootstrap", CY, None).await.0, 403);
}

#[tokio::test]
async fn a_devices_settings_need_the_permission_to_keep_them() {
    let api = Api::start().await;
    let readers = api.group("Readers", &["browse", "keep_offline"]).await;
    let sent = json!({ "settings": { "theme": "dark" }, "written_at": { "theme": "2026-12-27T10:00:00Z" } });
    let (status, _) = api.call(M::POST, "sync/settings", BO, Some(sent.clone())).await;
    assert_eq!(status, 200, "a user keeps settings");
    assert_eq!(api.put_in(BO, &readers, ADA).await, 200);
    assert_eq!(api.call(M::POST, "sync/settings", BO, Some(sent)).await.0, 403);
}
