//! All of a user's in Requests, taken away and brought back to another
//! server: theirs alone, and granting nothing.

#![allow(clippy::unwrap_used)]

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    GRANT_HEADER, KEY_HEADER, USER_GROUP_HEADER, USER_HEADER, USER_NAME_HEADER, USER_PERMISSIONS_HEADER, http,
    testing::FakeServer,
};
use serde_json::{Value, json};

struct Plugin {
    server: FakeServer,
    url: String,
    _serving: palantarr_sdk::testing::Serving,
}

async fn plugin() -> Plugin {
    let server = FakeServer::start().await;
    let serving = server.serve(Requests).await;
    Plugin { url: serving.url().to_owned(), server, _serving: serving }
}

impl Plugin {
    async fn asks(&self, user: &str, permissions: &str, path: &str, body: Value) -> (u16, Value) {
        let r = http::Client::new()
            .post(format!("{}/v1/{path}", self.url))
            .header(KEY_HEADER, "fake-key")
            .header(USER_HEADER, format!("{user}@example.com"))
            .header(GRANT_HEADER, format!("{user}@example.com"))
            .header(USER_NAME_HEADER, user)
            .header(USER_GROUP_HEADER, "friends")
            .header(USER_PERMISSIONS_HEADER, permissions)
            .json(&body)
            .unwrap()
            .send()
            .await
            .unwrap();
        (r.status(), r.json().unwrap_or_default())
    }

    async fn kept(&self, collection: &str) -> Vec<Value> {
        let docs = self.server.host().store().list_all::<Value>(collection, "", None).await.unwrap();
        docs.into_iter().map(|d| json!({ "key": d.key, "value": d.value })).collect()
    }
}

fn request(owner: &str, item: &str, status: &str) -> Value {
    json!({
        "owner": format!("{owner}@example.com"), "owner_name": owner, "requested_by": "cy@example.com",
        "plugin": "demo", "media_type": "thing", "item_id": item, "title": format!("Thing {item}"),
        "status": status, "decided_by": "cy@example.com", "message": "as cy says",
        "created_at": "2026-01-02T03:04:05Z", "updated_at": "2026-01-02T03:04:05Z",
    })
}

#[tokio::test]
async fn what_a_user_asked_for_is_given_to_them_naming_no_one_else() {
    let p = plugin().await;
    let own = p.server.host().store();
    let any = palantarr_sdk::runtime::Expect::Any;
    for (owner, item, status) in [("ada", "1", "requested"), ("ada", "2", "available"), ("bo", "1", "waiting")] {
        let key = format!("{owner}@example.com|demo|{item}");
        own.put("requests", &key, &request(owner, item, status), any).await.unwrap().unwrap();
    }
    let follow =
        json!({ "prefix": "author", "value": "Ada Vance", "mode": "notify", "created_at": "2026-03-01T00:00:00Z" });
    let theirs = p.server.host().store_of("ada@example.com");
    theirs.put("tag-follows", "author:ada vance", &follow, any).await.unwrap().unwrap();
    let (status, given) = p.asks("ada", "request", "user-data/take", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(
        (&given["docs"][0]["collection"], &given["docs"][0]["title"]),
        (&json!("tag-follows"), &json!("Ada Vance"))
    );
    let keys: Vec<&str> = given["records"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["demo|1", "demo|2"]);
    assert!(!given.to_string().contains("@example.com"), "{given}");
}

#[tokio::test]
async fn brought_back_it_is_the_callers_and_waits_for_an_approver() {
    let p = plugin().await;
    let item = json!({ "plugin": "shelf", "media_type": "thing", "item_id": "77" });
    let record = |status: &str, item: &Value, key: &str| json!({ "collection": "requests", "key": key, "item": item, "value": request("bo", "1", status) });
    let other = json!({ "plugin": "shelf", "media_type": "thing", "item_id": "78" });
    let records = json!({ "records": [
        record("approved", &item, "demo|1"),
        record("available", &other, "demo|2"),
        record("approved", &item, "demo|1"),
        { "collection": "config", "key": "portal", "item": item, "value": { "auto_approve": true } },
        { "collection": "requests", "key": "x", "value": {} },
    ] });
    let (_, said) = p.asks("ada", "request", "user-data/bring", records.clone()).await;
    let outcomes: Vec<&str> =
        said["records"].as_array().unwrap().iter().map(|r| r["outcome"].as_str().unwrap()).collect();
    assert_eq!(outcomes, ["added", "added", "there", "refused", "refused"]);
    let kept = p.kept("requests").await;
    assert_eq!(kept.len(), 2);
    let (open, settled) = (&kept[0], &kept[1]);
    assert_eq!(open["key"], "ada@example.com|shelf|77");
    assert_eq!((&open["value"]["owner"], &open["value"]["status"]), (&json!("ada@example.com"), &json!("waiting")));
    assert_eq!(settled["value"]["status"], "available");
    for r in &kept {
        assert!(r["value"].get("decided_by").is_none() && r["value"].get("message").is_none(), "{r}");
        assert!(r["value"].get("requested_by").is_none());
    }
    assert!(p.server.sent_requests().is_empty(), "nothing is asked of anyone");
    assert!(p.kept("config").await.is_empty());

    let (_, said) = p.asks("ada", "browse", "user-data/bring", records).await;
    assert_eq!(said["records"][0]["outcome"], "refused", "one who may not ask may not bring it either");
}

#[tokio::test]
async fn a_problem_or_removal_brought_back_never_replaces_anothers() {
    let p = plugin().await;
    let item = json!({ "plugin": "demo", "media_type": "thing", "item_id": "1" });
    let report = |id: &str, message: &str| {
        json!({ "records": [{ "collection": "problems", "key": id, "item": item, "value": {
            "id": id, "reporter": "bo@example.com", "plugin": "demo", "media_type": "thing", "item_id": "1",
            "title": "Thing", "kind": "other", "message": message, "status": "open", "forwarded_to": ["demo"],
            "created_at": "2026-01-02T03:04:05Z", "updated_at": "2026-01-02T03:04:05Z",
        } }] })
    };
    p.asks("bo", "request", "user-data/bring", report("problem-1-1", "bo's")).await;
    let (_, said) = p.asks("ada", "request", "user-data/bring", report("problem-1-1", "ada's")).await;
    assert_eq!(said["records"][0]["outcome"], "there");
    let (_, said) = p.asks("ada", "request", "user-data/bring", report("../x", "ada's")).await;
    assert_eq!(said["records"][0]["outcome"], "refused");
    let kept = p.kept("problems").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (&kept[0]["value"]["message"], &kept[0]["value"]["reporter"]),
        (&json!("bo's"), &json!("bo@example.com"))
    );
}

#[tokio::test]
async fn a_follow_goes_to_the_items_id_here_and_a_tags_says_nothing_of_who_its_followers_are() {
    let p = plugin().await;
    let at = "2026-01-02T03:04:05Z";
    let follow = json!({
        "collection": "follows", "key": "demo|1",
        "value": { "plugin": "demo", "media_type": "thing", "item_id": "1", "title": "Thing", "created_at": at },
        "from": { "plugin": "demo", "item_id": "1" }, "to": { "plugin": "shelf", "media_type": "thing", "item_id": "77" },
    });
    let (_, doc) = p.asks("ada", "request", "user-data/bring-doc", follow).await;
    assert_eq!((&doc["key"], &doc["value"]["item_id"]), (&json!("shelf|77"), &json!("77")));
    let tag = json!({
        "collection": "tag-follows", "key": "maker:ada",
        "value": { "prefix": "maker", "value": "Ada", "mode": "request", "name": "Admin", "group": "admin", "created_at": at },
    });
    let (_, doc) = p.asks("ada", "request", "user-data/bring-doc", tag).await;
    assert_eq!(doc["value"], json!({ "prefix": "maker", "value": "Ada", "mode": "request", "created_at": at }));
}

/// What they couldn't ask for here isn't put before an approver by an
/// archive that says they did elsewhere.
#[tokio::test]
async fn a_request_brought_back_open_is_held_to_what_its_owner_may_ask_for_here() {
    let p = plugin().await;
    p.server.refuse_item("hidden", &["ada@example.com"]);
    let rules = json!({
        "auto_approve_rules": [{ "media_type": "film", "group": "friends", "allow": false, "auto_approve": false }],
        "quotas": [{ "media_type": "thing", "limit": 1, "period_days": 7 }],
    });
    let any = palantarr_sdk::runtime::Expect::Any;
    p.server.host().store().put("config", "portal", &rules, any).await.unwrap().unwrap();
    let record = |media_type: &str, item: &str, status: &str| {
        json!({ "collection": "requests", "key": item, "value": request("ada", item, status),
                "item": { "plugin": "shelf", "media_type": media_type, "item_id": item } })
    };
    let records = json!({ "records": [
        record("film", "1", "waiting"),
        record("thing", "hidden", "waiting"),
        record("thing", "2", "requested"),
        record("thing", "3", "waiting"),
        record("thing", "4", "declined"),
        record("thing", "2", "requested"),
    ] });
    let (_, said) = p.asks("ada", "request", "user-data/bring", records.clone()).await;
    let said = said["records"].as_array().unwrap();
    let outcomes: Vec<&str> = said.iter().map(|r| r["outcome"].as_str().unwrap()).collect();
    assert_eq!(outcomes, ["refused", "refused", "added", "refused", "added", "there"], "{said:?}");
    assert!(said[0]["why"].as_str().unwrap().contains("your group"), "{said:?}");
    assert_eq!(p.kept("requests").await.len(), 2);

    // An approver is held to their policies alone, as when they ask.
    let (_, said) = p.asks("bo", "request,approve_requests", "user-data/bring", records).await;
    let outcomes: Vec<&str> =
        said["records"].as_array().unwrap().iter().map(|r| r["outcome"].as_str().unwrap()).collect();
    assert_eq!(outcomes, ["added", "added", "added", "added", "added", "there"]);
}
