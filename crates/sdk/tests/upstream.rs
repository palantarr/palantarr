#![cfg(feature = "testing")]

//! A fake upstream: answers each request as the test says, and keeps what
//! it was asked.

use palantarr_sdk::testing::{Answer, Upstream};
use serde_json::json;

#[tokio::test]
async fn it_answers_as_told_and_keeps_what_it_was_asked() {
    let up = Upstream::start(|asked| {
        if asked.header("x-api-key") != Some("k1") {
            Answer::status(401)
        } else if asked.is("GET", "/api/items") {
            Answer::json(json!({ "q": asked.query_value("q"), "page": asked.query }))
        } else if asked.is("POST", "/api/items") {
            Answer::json(asked.json()).with_status(201)
        } else {
            Answer::text("text/xml", "<nope/>").with_status(404)
        }
    })
    .await;
    let http = reqwest::Client::new();

    let r = http.get(format!("{}/api/items?q=driftmoor&x=1", up.url())).header("X-Api-Key", "k1").send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.json::<serde_json::Value>().await.unwrap(), json!({ "q": "driftmoor", "page": "q=driftmoor&x=1" }));

    let r = http
        .post(format!("{}/api/items", up.url()))
        .header("x-api-key", "k1")
        .json(&json!({ "a": 1 }))
        .send()
        .await
        .unwrap();
    assert_eq!((r.status().as_u16(), r.json::<serde_json::Value>().await.unwrap()), (201, json!({ "a": 1 })));

    let r = http.get(format!("{}/other", up.url())).header("x-api-key", "k1").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (404, "text/xml"));

    assert_eq!(http.get(up.url()).send().await.unwrap().status(), 401);

    let asked = up.asked();
    assert_eq!(asked.len(), 4);
    assert_eq!((asked[1].method.as_str(), asked[1].path.as_str()), ("POST", "/api/items"));
    assert_eq!(asked[3].path, "/");
}

#[tokio::test]
async fn it_may_answer_in_its_own_time_with_a_header_twice() {
    let up = Upstream::serving(|asked| async move {
        tokio::task::yield_now().await;
        Answer::text("text/plain", asked.path).with_header("set-cookie", "a=1").with_header("set-cookie", "b=2")
    })
    .await;
    let r = reqwest::get(format!("{}/later", up.url())).await.unwrap();
    let cookies: Vec<_> = r.headers().get_all("set-cookie").iter().map(|v| v.to_str().unwrap().to_owned()).collect();
    assert_eq!(cookies, ["a=1", "b=2"]);
    assert_eq!(r.text().await.unwrap(), "/later");
}
