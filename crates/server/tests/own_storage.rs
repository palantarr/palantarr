//! Copies of a user's data in storage of their own: made there by the
//! server through a plugin that reaches it, and brought back to another
//! server with nothing but that storage.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use common::{
    arcade::{ADA, BO, STATE, There, of},
    shelf::{link, reaching, shelf},
};
use palantarr_sdk::{
    testing::{COMES_IN, cut_off, eventually_within},
    under_way::CUT_OFF,
};
use palantarr_store::user_files::digest_of;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

#[tokio::test]
async fn a_save_is_opened_from_the_copy_and_the_account_is_whole_on_another_server() {
    let shelf = shelf();
    let old = reaching(&shelf, true).await;
    old.linked(&json!({})).await;
    let one = old.rested().await;
    assert!(one["failure"].is_null() && one["copied_at"].is_string(), "{one}");
    drop(old);

    // The storage alone: the save, as another program opens it.
    let copies = shelf.whole();
    assert_eq!(copies.len(), 1, "{:?}", shelf.names());
    let file = |name: &str| shelf.0.lock().unwrap().files[&format!("{}/{name}", copies[0])].clone();
    assert_eq!(file("files/Micro City/Micro City.srm"), b"SRAM");
    assert_eq!(file("files/Micro City/Micro City.state"), STATE);
    let all: Vec<u8> = shelf.0.lock().unwrap().files.values().flatten().copied().collect();
    let all = String::from_utf8_lossy(&all);
    assert!(!all.contains("right-key") && !all.contains(BO), "no secret, and no one else");

    // Another server, where she only links it.
    let new = reaching(&shelf, false).await;
    let id = new.linked(&json!({ "when": "asked" })).await;
    let there = new.get(ADA, &format!("my-data/storage/{id}/copies")).await;
    assert_eq!((&there["copies"][0]["name"], &there["copies"][0]["ours"]), (&json!(copies[0]), &json!(false)));
    let done = new.brought(&id, &copies[0]).await;
    assert_eq!((&done["line"], &done["waiting"]), (&json!("brought"), &json!([])), "{done}");
    assert_eq!(new.doc(ADA, "saves", "g1").await.unwrap()["data"], BASE64.encode(b"SRAM"));
    let state = new.store.user_file_part(of(ADA), &digest_of(STATE), 0, 100).await.unwrap();
    assert_eq!(state.as_deref(), Some(STATE));
    assert_eq!(new.get(ADA, "settings").await["theme"], "dusk");
    assert_eq!(new.get(ADA, "progress/arcade/game/g1").await["items"][0]["cursor"], "level-2");
    assert_eq!(new.copied(&id).await["failure"], Value::Null);
    assert_eq!(shelf.whole().len(), 2, "the other server's copy is left alone");
    assert_eq!(shelf.0.lock().unwrap().open, 0, "all that was opened is closed");
}

#[tokio::test]
async fn a_link_is_tried_first_and_its_secret_is_told_to_no_one() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let offered = s.get(ADA, "my-data/storage").await;
    assert_eq!(offered["offered"][0]["kinds"][0]["fields"][1]["kind"], "secret");
    assert_eq!(s.get(ADA, "my-data/storage/trouble").await["uncopied"], true);
    let r = s.send(ADA, Method::POST, "my-data/storage", Some(link("wrong-key", &json!({})))).await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "the key isn't the shelf's");
    assert_eq!(s.get(ADA, "my-data/storage").await["linked"], json!([]));

    let id = s.linked(&json!({ "when": "asked", "keep": 0 })).await;
    assert_eq!(shelf.names(), Vec::<String>::new(), "what it was tried with is gone");
    let one = s.rested().await;
    assert_eq!((&one["values"], &one["secrets"]), (&json!({ "room": "attic" }), &json!(["key"])));
    assert_eq!((&one["label"], &one["options"]["keep"]), (&json!("A shelf"), &json!(1)));
    let kept = format!("{:?}", s.store.all_storage().await.unwrap());
    assert!(!kept.contains("right-key") && !kept.contains("attic"), "sealed whole: {kept}");
    assert!(!s.get(ADA, "my-data").await.to_string().contains("right-key"));
    assert_eq!(s.get(ADA, "my-data/storage/trouble").await, json!({ "failing": [], "uncopied": false }));

    // Bo's isn't it, by any way to it.
    let at = format!("my-data/storage/{id}");
    assert_eq!(s.get(BO, "my-data/storage").await["linked"], json!([]));
    let name = "my-data-20270304T050607Z-ab";
    for (method, path, body) in [
        (Method::PATCH, at.clone(), Some(json!({ "options": { "when": "daily" } }))),
        (Method::DELETE, at.clone(), None),
        (Method::POST, format!("{at}/copy"), None),
        (Method::GET, format!("{at}/copies"), None),
        (Method::POST, format!("{at}/bring"), Some(json!({ "copy": name }))),
    ] {
        let r = s.send(BO, method, &path, body).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "{path}");
    }

    // Elsewhere, the secret is asked for again: never sent where it wasn't given for.
    let change = async |body| s.send(ADA, Method::PATCH, &at, Some(body)).await;
    let r = change(json!({ "values": { "room": "cellar" } })).await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(r.text().await.unwrap().contains("enter Key again"));
    assert_eq!(change(json!({ "values": { "room": "attic" } })).await.status(), StatusCode::OK);
    let moved = change(json!({ "values": { "room": "cellar", "key": "right-key" }, "options": { "keep": 3 } })).await;
    let moved: Value = moved.json().await.unwrap();
    assert_eq!((&moved["values"]["room"], &moved["options"]["keep"]), (&json!("cellar"), &json!(3)));

    assert_eq!(s.send(ADA, Method::DELETE, &at, None).await.status(), StatusCode::NO_CONTENT);
    assert!(s.store.all_storage().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_link_leaves_out_what_its_user_says_from_the_next_copy_on() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({ "leave_out": ["arcade/states"] })).await;
    let one = s.rested().await;
    assert_eq!(one["options"]["leave_out"], json!(["arcade/states"]));
    let holds = |ending: &str| shelf.names().iter().any(|n| n.ends_with(ending));
    assert!(holds("Micro City.srm") && !holds("Micro City.state"), "{:?}", shelf.names());

    // Nothing of hers changed, but what's to be in it: it's due.
    let options = json!({ "options": { "leave_out": ["arcade/saves"] } });
    let r = s.send(ADA, Method::PATCH, &format!("my-data/storage/{id}"), Some(options)).await;
    let changed: Value = r.json().await.unwrap();
    assert!(changed["checked_at"].is_null(), "{changed}");
    s.copied(&id).await;
    assert!(!holds("Micro City.srm") && holds("Micro City.state"), "the day's one: {:?}", shelf.names());
}

#[tokio::test]
async fn a_copy_is_made_only_of_what_changed_and_a_day_has_one() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({})).await;
    let first = s.rested().await;
    let copies = shelf.whole();
    let again = s.copied(&id).await;
    assert_eq!((shelf.whole(), &again["copied_at"]), (copies.clone(), &first["copied_at"]), "nothing changed");
    assert!(again["checked_at"].as_str() > first["checked_at"].as_str());

    s.write(ADA, "saves", "g1", &json!({ "data": BASE64.encode(b"LATER") }), 9).await;
    // One of another day stays, and one cut short of this link's goes.
    let old = format!("my-data-20260101T000000Z-{id}/palantarr.json");
    let begun = format!("my-data-20260102T000000Z-{id}/README.txt");
    shelf.0.lock().unwrap().files.extend([old, begun].map(|n| (n, b"{}".to_vec())));
    s.copied(&id).await;
    let now = shelf.whole();
    assert_eq!((now.len(), now.contains(&copies[0])), (2, false), "{now:?}");
    let save = |n: &String| n.ends_with("Micro City.srm");
    assert_eq!(shelf.names().iter().filter(|n| save(n)).count(), 1);

    // Deleted there by hand: it's made again.
    shelf.0.lock().unwrap().files.clear();
    s.copied(&id).await;
    assert_eq!(shelf.whole().len(), 1);

    // As one zip, which reads back too.
    let zip = json!({ "options": { "form": "zip", "when": "asked", "keep": 7 } });
    assert!(s.send(ADA, Method::PATCH, &format!("my-data/storage/{id}"), Some(zip)).await.status().is_success());
    s.copied(&id).await;
    let zipped = shelf.names().into_iter().find(|n| n.ends_with(".zip")).unwrap();
    s.store.delete_doc(of(ADA), "saves", "g1", None).await.unwrap().unwrap();
    assert_eq!(s.brought(&id, &zipped).await["line"], "brought");
    assert_eq!(s.doc(ADA, "saves", "g1").await.unwrap()["data"], BASE64.encode(b"LATER"));
}

#[tokio::test]
async fn a_renewed_sign_in_is_kept_and_a_refused_one_is_said() {
    let shelf = shelf();
    shelf.0.lock().unwrap().renews = true;
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({ "when": "daily" })).await;
    assert!(s.rested().await["failure"].is_null());
    assert!(s.copied(&id).await["failure"].is_null(), "by the key it became");

    shelf.0.lock().unwrap().key = "another".into();
    let one = s.copied(&id).await;
    assert_eq!(
        (&one["failure"]["error"], &one["failure"]["refused"]),
        (&json!("the key isn't the shelf's"), &json!(true))
    );
    assert!(one["failure"]["next"].is_string() && one["copied_at"].is_string());
    assert_eq!(s.get(ADA, "my-data/storage/trouble").await["failing"][0]["label"], "A shelf");
    let r = s.send(ADA, Method::GET, &format!("my-data/storage/{id}/copies"), None).await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);

    shelf.0.lock().unwrap().renews = false;
    let values = json!({ "values": { "room": "attic", "key": "another" } });
    let mended = s.send(ADA, Method::PATCH, &format!("my-data/storage/{id}"), Some(values)).await;
    assert!(mended.json::<Value>().await.unwrap()["failure"].is_null());
}

#[tokio::test]
async fn storage_that_loses_a_file_is_told_of_and_the_copy_isnt_taken_for_one() {
    let shelf = shelf();
    shelf.0.lock().unwrap().loses = Some(".srm");
    let s = reaching(&shelf, true).await;
    s.linked(&json!({})).await;
    let one = s.rested().await;
    let why = one["failure"]["error"].as_str().unwrap();
    assert!(why.contains("didn't keep") && why.contains("one zip"), "{why}");
    assert_eq!(shelf.whole(), Vec::<String>::new());
}

#[tokio::test]
async fn unlinking_ends_a_copy_being_made_and_leaves_what_is_there() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({ "when": "asked" })).await;
    shelf.0.lock().unwrap().held = true;
    let r = s.send(ADA, Method::POST, &format!("my-data/storage/{id}/copy"), None).await;
    let begun: Value = r.json().await.unwrap();
    assert!(begun["running"]["step"].is_string(), "{begun}");
    let at = format!("my-data/storage/{id}");
    assert_eq!(s.send(ADA, Method::DELETE, &at, None).await.status(), StatusCode::NO_CONTENT);
    shelf.0.lock().unwrap().held = false;
    palantarr_sdk::testing::eventually(async || shelf.0.lock().unwrap().open, |open| *open == 0).await;
    assert_eq!(shelf.whole(), Vec::<String>::new(), "it never became whole");
    assert!(s.store.all_storage().await.unwrap().is_empty(), "and nothing of it came back");
}

#[tokio::test]
async fn a_copy_a_stopped_server_was_making_has_failed_and_can_be_made_again() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    let id = s.linked(&json!({ "when": "asked" })).await;
    shelf.0.lock().unwrap().held = true;
    let (state, at) = (s.state.clone(), format!("api/v1/my-data/storage/{id}/copy"));
    let putting = shelf.clone();
    cut_off(async move {
        let stopped = common::Server::serve(state).await;
        let ask =
            palantarr_sdk::testing::client().post(format!("{}/{at}", stopped.ui)).header("x-auth-request-email", ADA);
        assert!(ask.send().await.unwrap().status().is_success());
        eventually_within(
            COMES_IN,
            Duration::from_millis(5),
            async || putting.0.lock().unwrap().open,
            |open| *open > 0,
        )
        .await;
    })
    .await;
    let one = s.rested().await;
    assert_eq!((&one["failure"]["error"], &one["copied_at"]), (&json!(CUT_OFF), &Value::Null), "{one}");
    assert_eq!(one["failure"]["refused"], false);

    shelf.0.lock().unwrap().held = false;
    let one = s.copied(&id).await;
    assert!(one["failure"].is_null() && copied(&one), "{one}");
}

/// The server's own round, its first at once.
#[tokio::test]
async fn copies_due_are_made_unasked_and_one_that_fails_is_kept_to_be_said() {
    let shelf = shelf();
    let s = reaching(&shelf, true).await;
    for when in ["daily", "soon", "asked"] {
        s.linked(&json!({ "when": when })).await;
    }
    let first = eventually(&s, |l| l["running"].is_null() && (l["options"]["when"] == "asked" || copied(l))).await;
    // As if long ago: a day's is due, one that waits on a change has one.
    let long_ago = json!({ "checked_at": "2026-01-01T00:00:00Z", "copied_at": "2026-01-01T00:00:00Z" }).to_string();
    for l in &first {
        s.store.set_storage_state(ADA, l["id"].as_str().unwrap(), &long_ago).await.unwrap();
    }
    let round = tokio::spawn(palantarr_server::my_data::tend(s.state.clone()));
    let unasked = |l: &Value| (l["options"]["when"] == "asked") != (l["checked_at"] != "2026-01-01T00:00:00Z");
    eventually(&s, unasked).await;
    round.abort();

    // Its key is another's now: said as refused, and only of those due.
    shelf.0.lock().unwrap().key = "another".into();
    for l in &first {
        s.store.set_storage_state(ADA, l["id"].as_str().unwrap(), &long_ago).await.unwrap();
    }
    let round = tokio::spawn(palantarr_server::my_data::tend(s.state.clone()));
    let said = |l: &Value| (l["options"]["when"] == "asked") != (l["failure"]["refused"] == true);
    eventually(&s, said).await;
    round.abort();
}

fn copied(linked: &Value) -> bool {
    linked["copied_at"].is_string()
}

/// The storage linked, once each `is`.
async fn eventually(s: &There, is: impl Fn(&Value) -> bool) -> Vec<Value> {
    let all = || async { s.get(ADA, "my-data/storage").await["linked"].as_array().unwrap().clone() };
    let whole = |all: &Vec<Value>| all.iter().all(&is);
    let last = eventually_within(COMES_IN, Duration::from_millis(20), all, whole).await;
    assert!(whole(&last), "{last:?}");
    last
}
