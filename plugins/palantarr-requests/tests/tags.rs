#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Following a tag (`director:Ada Vance`): kept as the follower's, with
//! the mode they chose; the `follows` job asks the catalogues for its
//! titles and, for one new to it, tells them (`notify`), opens a request
//! for them (`request`) or only shows it (`show`), once each; and the
//! titles found are theirs in Discover and the calendar.

use std::sync::{Arc, Mutex};

use chrono::{Duration, Utc};
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{
    BrokerAnswer, BrokerRequest, BrokerResponse, Failure, Why,
    events::{FOLLOW_TITLED, FollowTitled, REQUEST_UPDATED},
    http::Method::{Get, Post},
    runtime::Expect,
    service,
    testing::{FakeServer, Serving},
};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";
const FOLLOWER: Option<&str> = Some("request");

/// A catalogue's film, out on `date` (none: not dated yet).
fn film(id: &str, title: &str, date: Option<&str>) -> Value {
    json!({ "id": id, "media_type": "movie", "title": title, "release_date": date,
            "image": format!("plugin-image:poster/{id}.jpg"), "external_ids": { "filmref": id },
            "content_rating": { "min_age": 12 } })
}

/// The catalogue `films` answering `items`, the calls asked of it kept.
fn answering(server: &FakeServer, items: Vec<Value>) -> Arc<Mutex<Vec<BrokerRequest>>> {
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        kept.lock().unwrap().push(req.clone());
        let answer = BrokerAnswer { plugin: "films".into(), payload: json!({ "items": items }) };
        Ok(BrokerResponse { answers: vec![answer], failures: vec![] })
    });
    asked
}

/// The catalogue calls among `asked`.
fn tagged(asked: &Mutex<Vec<BrokerRequest>>) -> Vec<BrokerRequest> {
    asked.lock().unwrap().iter().filter(|r| r.capability == service::CATALOGUE_TAGGED).cloned().collect()
}

async fn follow(requests: &Serving, prefix: &str, value: &str, mode: &str) -> Value {
    let body = json!({ "prefix": prefix, "value": value, "mode": mode });
    let r = requests.call(Post, "/v1/app/tags/follow", FOLLOWER, Some(&body)).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    r.json().unwrap()
}

async fn follows(requests: &Serving) -> Value {
    let r = requests.call(Get, "/v1/app/follows", FOLLOWER, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    r.json().unwrap()
}

/// Runs the `follows` job, as the server does: for no one.
async fn run(requests: &Serving) -> Value {
    let r = requests.call(Post, "/v1/jobs/follows", None, None).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    r.json().unwrap()
}

/// `user`'s follows as if last checked long ago: due again.
async fn lapse(server: &FakeServer, user: &str) {
    let theirs = server.host().store_of(user);
    for d in theirs.list_all::<Value>("tag-checks", "", None).await.unwrap() {
        let mut v = d.value;
        v["checked_at"] = json!("2000-01-01T00:00:00Z");
        theirs.put("tag-checks", &d.key, &v, Expect::Any).await.unwrap().unwrap();
    }
}

fn titled(server: &FakeServer) -> Vec<(FollowTitled, Vec<String>)> {
    let events = server.events().into_iter().filter(|e| e.kind == FOLLOW_TITLED);
    events.map(|e| (serde_json::from_value(e.payload).unwrap(), e.users)).collect()
}

#[tokio::test]
async fn a_tag_follow_is_the_followers_own_and_its_mode_theirs_to_change() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    let first = follow(&requests, "Director", " Ada Vance ", "notify").await;
    assert_eq!(
        (first["prefix"].as_str(), first["value"].as_str(), first["mode"].as_str()),
        (Some("director"), Some("Ada Vance"), Some("notify"))
    );
    let changed = follow(&requests, "director", "ada vance", "request").await;
    assert_eq!((changed["key"].clone(), changed["mode"].as_str()), (first["key"].clone(), Some("request")));
    assert_eq!(changed["created_at"], first["created_at"], "the same follow, its mode changed");

    let listed = follows(&requests).await;
    assert_eq!(listed["tags"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["tags"][0]["mode"], "request");
    assert_eq!(server.host().store_users("tag-follows").await.unwrap(), [ADA]);

    let typed = json!({ "prefix": "genre", "value": "Horror", "mode": "notify", "media_types": ["book"] });
    let _ = requests.call(Post, "/v1/app/tags/follow", FOLLOWER, Some(&typed)).await;
    let moded = follow(&requests, "genre", "horror", "show").await;
    assert_eq!(moded["media_types"], json!(["book"]), "a mode changed keeps the types it's held to");
    let r = requests.call(Post, "/v1/app/tags/unfollow", FOLLOWER, Some(&json!({ "key": moded["key"] }))).await;
    assert_eq!(r.status(), 200, "{}", r.text());

    let bad = requests
        .call(Post, "/v1/app/tags/follow", FOLLOWER, Some(&json!({ "prefix": "genre", "value": "x", "mode": "shout" })))
        .await;
    assert_eq!(bad.status(), 422, "a mode it doesn't have");

    let r = requests.call(Post, "/v1/app/tags/unfollow", FOLLOWER, Some(&json!({ "key": first["key"] }))).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(follows(&requests).await["tags"], json!([]));
}

#[tokio::test]
async fn a_followed_tags_new_title_is_told_once_to_its_follower() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    follow(&requests, "director", "Ada Vance", "notify").await;
    let asked = answering(&server, vec![film("1", "Orbit Line", Some("2027-03-04")), film("2", "Lantern", None)]);
    run(&requests).await;

    let told = titled(&server);
    let names: Vec<&str> = told.iter().map(|(t, _)| t.title.as_str()).collect();
    assert_eq!(names, ["Orbit Line", "Lantern"]);
    assert!(told.iter().all(|(t, users)| t.owner == ADA && users == &[ADA] && t.value == "Ada Vance"));
    let calls = tagged(&asked);
    assert_eq!(calls.len(), 1);
    let today = Utc::now().date_naive().to_string();
    assert_eq!(calls[0].payload["since"], json!(today), "titles out since it was followed, or still to come");
    assert_eq!((calls[0].payload["prefix"].clone(), calls[0].media_type.clone()), (json!("director"), None));

    // Not due again: the catalogue isn't asked.
    run(&requests).await;
    assert_eq!(tagged(&asked).len(), 1);

    lapse(&server, ADA).await;
    answering(&server, vec![film("1", "Orbit Line", Some("2027-03-04")), film("3", "Tidewater", Some("2027-09-01"))]);
    run(&requests).await;
    let names: Vec<String> = titled(&server).into_iter().map(|(t, _)| t.title).collect();
    assert_eq!(names, ["Orbit Line", "Lantern", "Tidewater"], "only the new one, told once");
}

/// Who takes requests for movies: `films-manager`.
fn managed(server: &FakeServer) {
    server.answer_providers(|capability, media_type| match (capability, media_type) {
        ("request", Some("movie")) => vec!["films-manager".into()],
        _ => vec![],
    });
}

/// The requests kept, by item id.
async fn kept(server: &FakeServer) -> Vec<Value> {
    server.host().store().list_all::<Value>("requests", "", None).await.unwrap().into_iter().map(|d| d.value).collect()
}

/// The item ids of the requests sent on, each with whom for.
fn sent(server: &FakeServer) -> Vec<(String, Option<String>)> {
    server.sent_requests().into_iter().map(|r| (r.asked.item.item_id, r.asked.for_user)).collect()
}

#[tokio::test]
async fn a_followed_tags_new_title_is_requested_once_for_its_follower_and_sent_without_an_approver() {
    let server = FakeServer::start().await;
    managed(&server);
    let requests = server.serve(Requests).await;
    follow(&requests, "studio", "Northlight", "request").await;
    answering(&server, vec![film("1", "Orbit Line", Some("2027-03-04"))]);
    run(&requests).await;

    let kept = kept(&server).await;
    assert_eq!(kept.len(), 1, "{kept:?}");
    let r = &kept[0];
    assert_eq!(
        (r["owner"].as_str(), r["plugin"].as_str(), r["item_id"].as_str()),
        (Some(ADA), Some("films-manager"), Some("1"))
    );
    assert_eq!(r["status"], "requested", "the follow is its follower's approval: {r}");
    assert_eq!(r["decided_by"], ADA, "decided by the follower, following it");
    assert_eq!(
        sent(&server),
        [("1".to_owned(), Some(ADA.to_owned()))],
        "sent on, for its follower, on its own account"
    );
    assert_eq!(server.sent_requests()[0].grant, None, "with no one's grant");
    assert!(titled(&server).is_empty(), "requested, not told");
    let updated = || server.events().iter().filter(|e| e.kind == REQUEST_UPDATED).count();
    assert_eq!(updated(), 1);

    lapse(&server, ADA).await;
    run(&requests).await;
    assert_eq!(server.host().store().list_all::<Value>("requests", "", None).await.unwrap().len(), 1);
    assert_eq!((updated(), server.sent_requests().len()), (1, 1), "requested once");
    assert_eq!(follows(&requests).await["tags"][0]["titles"][0]["requested"], true);
}

#[tokio::test]
async fn a_title_the_followers_policies_refuse_is_not_sent_and_shown_refused_not_asked_again() {
    let server = FakeServer::start().await;
    managed(&server);
    server.refuse_item("2", &[ADA]);
    let requests = server.serve(Requests).await;
    follow(&requests, "studio", "Northlight", "request").await;
    answering(&server, vec![film("1", "Orbit Line", None), film("2", "Night Tide", None)]);
    run(&requests).await;

    assert_eq!(sent(&server), [("1".to_owned(), Some(ADA.to_owned()))], "only what they may have");
    let ids: Vec<Value> = kept(&server).await.iter().map(|r| r["item_id"].clone()).collect();
    assert_eq!(ids, [json!("1")], "nothing kept of the refused one");
    let titles = follows(&requests).await["tags"][0]["titles"].clone();
    assert_eq!((titles[0]["refused"].clone(), titles[0]["requested"].clone()), (Value::Null, json!(true)));
    assert!(titles[1]["refused"].as_str().is_some_and(|why| !why.is_empty()), "shown refused: {titles}");
    assert_eq!(titles[1]["requested"], false);

    lapse(&server, ADA).await;
    run(&requests).await;
    assert_eq!(server.sent_requests().len(), 1, "not asked again");
    assert!(follows(&requests).await["tags"][0]["titles"][1]["refused"].is_string(), "still shown refused");
}

#[tokio::test]
async fn a_follows_requests_are_held_to_its_followers_quota() {
    let server = FakeServer::start().await;
    managed(&server);
    let quota = json!({ "quotas": [{ "media_type": "movie", "limit": 1, "period_days": 7 }] });
    server.host().store().put("config", "portal", &quota, Expect::Any).await.unwrap().unwrap();
    let requests = server.serve(Requests).await;
    follow(&requests, "studio", "Northlight", "request").await;
    answering(&server, vec![film("1", "Orbit Line", None), film("2", "Night Tide", None)]);
    run(&requests).await;

    assert_eq!(sent(&server), [("1".to_owned(), Some(ADA.to_owned()))], "one, as the quota allows");
    assert_eq!(kept(&server).await.len(), 1);
    let error = follows(&requests).await["tags"][0]["error"].clone();
    assert!(error.as_str().is_some_and(|e| e.contains("Night Tide")), "the one over it is said: {error}");
}

/// Movies refused to `group`, and one a week for anyone else.
async fn refusing(server: &FakeServer, group: &str) {
    let rules = json!({
        "auto_approve_rules": [{ "media_type": "movie", "group": group, "allow": false, "auto_approve": false }],
        "quotas": [{ "media_type": "movie", "limit": 1, "period_days": 7 }],
    });
    server.host().store().put("config", "portal", &rules, Expect::Any).await.unwrap().unwrap();
}

/// A follow is a document its follower may write as they like
/// (`PUT /api/v1/sync/docs`): what it says of their group gives them nothing.
#[tokio::test]
async fn a_follow_saying_it_is_of_another_group_is_held_to_its_followers_own() {
    let server = FakeServer::start().await;
    managed(&server);
    server.put_in_group(ADA, "guests");
    refusing(&server, "guests").await;
    let requests = server.serve(Requests).await;
    let written = json!({ "prefix": "studio", "value": "Northlight", "mode": "request", "group": "admin",
                          "name": "The admin", "created_at": "2026-01-01T00:00:00Z" });
    server.host().store_of(ADA).put("tag-follows", "studio:northlight", &written, Expect::Any).await.unwrap().unwrap();
    answering(&server, vec![film("1", "Orbit Line", None)]);
    run(&requests).await;

    assert_eq!(sent(&server), [], "movies aren't for guests");
    assert!(kept(&server).await.is_empty());
    let titles = follows(&requests).await["tags"][0]["titles"].clone();
    assert!(titles[0]["refused"].as_str().is_some_and(|why| why.contains("your group")), "{titles}");
}

#[tokio::test]
async fn a_follows_requests_go_by_the_group_its_follower_is_in_by_then() {
    let server = FakeServer::start().await;
    managed(&server);
    refusing(&server, "guests").await;
    let requests = server.serve(Requests).await;
    follow(&requests, "studio", "Northlight", "request").await;
    server.put_in_group(ADA, "guests");
    answering(&server, vec![film("1", "Orbit Line", None)]);
    run(&requests).await;
    assert_eq!(sent(&server), [], "moved to guests since they followed it");

    server.put_in_group(ADA, "friends");
    lapse(&server, ADA).await;
    answering(&server, vec![film("2", "Lantern", None)]);
    run(&requests).await;
    assert_eq!(sent(&server), [("2".to_owned(), Some(ADA.to_owned()))]);
}

#[tokio::test]
async fn a_tag_followed_to_be_shown_sends_nothing_and_shows_its_titles_in_discover_and_the_calendar() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    follow(&requests, "collection", "Orbit Line Collection", "show").await;
    let soon = (Utc::now() + Duration::days(10)).date_naive().to_string();
    answering(&server, vec![film("1", "Orbit Line", Some(&soon)), film("2", "Orbit Line II", None)]);
    run(&requests).await;
    assert!(titled(&server).is_empty() && server.events().is_empty(), "{:?}", server.events());
    assert!(server.host().store().list_all::<Value>("requests", "", None).await.unwrap().is_empty());

    let listed = follows(&requests).await;
    let titles = listed["tags"][0]["titles"].as_array().unwrap();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[0]["image"], "/api/v1/plugins/palantarr-requests/images/relay/artwork/movie/films/poster/1.jpg");

    let r = requests.call(Post, "/v1/capabilities/discover", FOLLOWER, Some(&json!({}))).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let discovered: Value = r.json().unwrap();
    assert_eq!(discovered["lists"][0]["id"], "upcoming");
    let shown: Vec<&str> =
        discovered["lists"][0]["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(shown, ["Orbit Line", "Orbit Line II"]);
    assert_eq!(discovered["lists"][0]["items"][0]["image"], "plugin-image:relay/artwork/movie/films/poster/1.jpg");

    assert_eq!(discovered["lists"][0]["items"][0]["content_rating"]["min_age"], 12);

    let start = Utc::now().date_naive();
    let month = json!({ "start": start, "end": start + Duration::days(30) });
    let r = requests.call(Post, "/v1/capabilities/calendar", FOLLOWER, Some(&month)).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let entries: Value = r.json().unwrap();
    let dated: Vec<&str> = entries.as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
    assert_eq!(dated, ["Orbit Line"], "only what's dated in the range");
    assert_eq!(entries[0]["label"], "Following collection:Orbit Line Collection");
}

#[tokio::test]
async fn another_users_follows_are_theirs() {
    let server = FakeServer::start().await;
    let requests = server.serve(Requests).await;
    follow(&requests, "genre", "Horror", "show").await;
    let bos = json!({ "prefix": "genre", "value": "Horror", "mode": "notify",
                      "created_at": "2026-01-01T00:00:00Z" });
    server.host().store_of(BO).put("tag-follows", "genre:horror", &bos, Expect::Any).await.unwrap().unwrap();
    assert_eq!(follows(&requests).await["tags"].as_array().unwrap().len(), 1, "Ada's alone");

    answering(&server, vec![film("1", "Night Tide", Some("2027-10-31"))]);
    run(&requests).await;
    let told = titled(&server);
    assert_eq!(told.len(), 1, "Bo is told; Ada, following to be shown, isn't");
    assert_eq!((told[0].0.owner.as_str(), told[0].1.clone()), (BO, vec![BO.to_owned()]));
}

#[tokio::test]
async fn a_catalogue_limiting_palantarr_is_not_asked_again_before_its_time() {
    let server = FakeServer::start().await;
    server.answer_providers(|capability, _| match capability {
        "catalogue.tagged" => vec!["films".into(), "books".into()],
        _ => vec![],
    });
    let requests = server.serve(Requests).await;
    follow(&requests, "author", "Bo Lund", "notify").await;
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        kept.lock().unwrap().push(req.clone());
        let until = Utc::now() + Duration::hours(1);
        Ok(BrokerResponse {
            answers: vec![],
            failures: vec![Failure::because("films", "slow down", Why::limited(Some(until)))],
        })
    });
    run(&requests).await;
    assert_eq!(tagged(&asked).len(), 1);
    let error = &follows(&requests).await["tags"][0]["error"];
    assert!(error.as_str().is_some_and(|e| e.contains("films")), "the failure is shown: {error}");

    lapse(&server, ADA).await;
    run(&requests).await;
    let calls = tagged(&asked);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[1].plugin.as_deref(), Some("books"), "only the catalogue not limiting it");

    // Its time come, it's asked with the rest.
    let rested = server.host().store().list_all::<Value>("catalogue-rest", "", None).await.unwrap();
    assert_eq!(rested.len(), 1);
    let over = json!({ "until": "2000-01-01T00:00:00Z" });
    server.host().store().put("catalogue-rest", &rested[0].key, &over, Expect::Any).await.unwrap().unwrap();
    lapse(&server, ADA).await;
    run(&requests).await;
    assert_eq!(tagged(&asked).last().unwrap().plugin, None);
}
