#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! What a user is shown of what was asked for: their own, or everyone's to
//! an approver, newest first; the requests dataset likewise.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    http::Method::{Get, Post},
    runtime::Expect,
    testing::{FakeServer, Serving},
};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";
const ASKER: Option<&str> = Some("request");
const APPROVER: Option<&str> = Some("request,approve_requests");

/// Requests served, by a server holding `docs`: `(collection, key, value)`.
async fn holding(docs: &[(&str, &str, Value)]) -> (FakeServer, Serving) {
    let server = FakeServer::start().await;
    for (collection, key, value) in docs {
        server.host().store().put(collection, key, value, Expect::Any).await.unwrap().unwrap();
    }
    let requests = server.serve(Requests).await;
    (server, requests)
}

/// The keys of what `path` lists under `name` for a caller with
/// `permissions`, and whether they're told they may approve.
async fn listed(requests: &Serving, path: &str, name: &str, permissions: Option<&str>) -> (Vec<String>, Value) {
    let r = requests.call(Get, path, permissions, None).await;
    assert_eq!(r.status(), 200, "{path}: {}", r.text());
    let got: Value = r.json().unwrap();
    let keys = got[name].as_array().unwrap().iter().map(|d| d["key"].as_str().unwrap().to_owned()).collect();
    (keys, got["can_approve"].clone())
}

fn problem(reporter: &str, at: &str) -> Value {
    json!({ "id": "p", "reporter": reporter, "plugin": "shelf", "media_type": "thing", "item_id": "1",
            "title": "A thing", "kind": "other", "message": "it skips", "status": "open",
            "created_at": at, "updated_at": at })
}

fn removal(requester: &str, at: &str) -> Value {
    json!({ "id": "r", "requester": requester, "plugin": "shelf", "media_type": "thing", "item_id": "1",
            "title": "A thing", "status": "waiting", "created_at": at, "updated_at": at })
}

#[tokio::test]
async fn problems_and_removals_are_the_askers_own_or_all_to_an_approver_newest_first() {
    let (_server, requests) = holding(&[
        ("problems", "p-ada-old", problem(ADA, "2026-01-01T00:00:00Z")),
        ("problems", "p-bo", problem(BO, "2026-01-02T00:00:00Z")),
        ("problems", "p-ada-new", problem(ADA, "2026-01-03T00:00:00Z")),
        ("removals", "r-bo", removal(BO, "2026-01-01T00:00:00Z")),
        ("removals", "r-ada", removal(ADA, "2026-01-01T00:00:00Z")),
    ])
    .await;

    for (path, name, own, all) in [
        ("/v1/app/problems", "problems", vec!["p-ada-new", "p-ada-old"], vec!["p-ada-new", "p-bo", "p-ada-old"]),
        // Asked at once: by key.
        ("/v1/app/removals", "removals", vec!["r-ada"], vec!["r-ada", "r-bo"]),
    ] {
        assert_eq!(
            listed(&requests, path, name, ASKER).await,
            (own.iter().map(|k| k.to_string()).collect(), json!(false))
        );
        assert_eq!(
            listed(&requests, path, name, APPROVER).await,
            (all.iter().map(|k| k.to_string()).collect(), json!(true))
        );
        for nobody in [None, Some("browse")] {
            assert_eq!(requests.call(Get, path, nobody, None).await.status(), 403, "{path} for {nobody:?}");
        }
    }
}

#[tokio::test]
async fn what_a_user_asked_for_is_their_own_whoever_they_are_and_not_what_was_declined() {
    let of = |owner: &str, item: &str, status: &str| {
        let mut r = request(owner, None, "2026-01-01T00:00:00Z", None);
        (r["item_id"], r["status"]) = (json!(item), json!(status));
        r
    };
    let (_server, requests) = holding(&[
        ("requests", &format!("{ADA}|shelf|thing|1"), of(ADA, "1", "available")),
        ("requests", &format!("{ADA}|shelf|thing|2"), of(ADA, "2", "declined")),
        ("requests", &format!("{ADA}|shelf|thing|3"), of(ADA, "3", "waiting")),
        ("requests", &format!("{BO}|shelf|thing|4"), of(BO, "4", "available")),
    ])
    .await;
    let path = "/v1/capabilities/requested";
    for caller in [ASKER, APPROVER] {
        let r = requests.call(Post, path, caller, Some(&json!({}))).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        let ids: Vec<Value> = r.json::<Vec<Value>>().unwrap().into_iter().map(|i| i["item_id"].clone()).collect();
        assert_eq!(ids, ["1", "3"], "an approver's too are only their own");
    }
    let nobody: Value = requests.call(Post, path, None, Some(&json!({}))).await.json().unwrap();
    assert_eq!(nobody, json!([]));
}

/// The requests dataset's rows for a caller with `permissions`.
async fn rows(requests: &Serving, permissions: Option<&str>) -> Value {
    let r = requests.call(Get, "/v1/datasets/requests", permissions, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    r.json::<Value>().unwrap()["rows"].clone()
}

fn request(owner: &str, name: Option<&str>, at: &str, decided_by: Option<&str>) -> Value {
    json!({ "owner": owner, "owner_name": name, "plugin": "shelf", "media_type": "thing", "item_id": "1",
            "title": "A thing", "status": "requested", "decided_by": decided_by,
            "created_at": at, "updated_at": at })
}

#[tokio::test]
async fn the_requests_dataset_is_the_askers_own_or_all_to_an_approver() {
    let (_server, requests) = holding(&[
        ("requests", &format!("{ADA}|shelf|1"), request(ADA, Some("Ada"), "2026-01-01T00:00:00Z", None)),
        ("requests", &format!("{BO}|shelf|1"), request(BO, Some(" "), "2026-01-02T00:00:00Z", Some(ADA))),
    ])
    .await;
    let ada = json!({ "title": "A thing", "media_type": "thing", "plugin": "shelf", "status": "Requested",
                      "owner": "Ada", "at": "2026-01-01T00:00:00+00:00" });
    // A name that's blank is no name: the owner's id instead.
    let bo = json!({ "title": "A thing", "media_type": "thing", "plugin": "shelf", "status": "Requested",
                     "owner": BO, "at": "2026-01-02T00:00:00+00:00", "decided_by": ADA });
    assert_eq!(rows(&requests, ASKER).await, json!([ada]));
    assert_eq!(rows(&requests, APPROVER).await, json!([bo, ada]));

    assert_eq!(requests.call(Get, "/v1/datasets/requests", None, None).await.status(), 403);
    assert_eq!(requests.call(Get, "/v1/datasets/follows", APPROVER, None).await.status(), 501);
}
