//! A plugin's storage, through the SDK against a real server: its own data,
//! and what it keeps per user, each out of every other plugin's reach.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, DocFilter, DocQuery, Manifest, MediaType, OfferedCapability, StoreBound, StoreIndex,
    runtime::{self, Expect, Host, HostError, Plugin, PluginError, caller},
    service,
};
use serde_json::{Value, json};

/// Counts, per user, how often it's been asked for a calendar, in what it
/// keeps for that user, and answers with the count.
#[derive(Default)]
struct Counter {
    host: OnceLock<Host>,
}

#[async_trait]
impl Plugin for Counter {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "counter".into(),
            name: "Counter".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("film", "Films")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            store_indexes: vec![StoreIndex::new("titles", &["monitored", "status"])],
            store_bounds: vec![StoreBound::new("cache", 1)],
            ..Default::default()
        }
    }
    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let mine = self.host.get().unwrap().user_store();
        let seen = mine.get::<u32>("visits", "calendar").await?;
        let (n, expect) = match &seen {
            Some(d) => (d.value + 1, Expect::Version(d.version)),
            None => (1, Expect::Absent),
        };
        mine.put("visits", "calendar", &n, expect).await?.map_err(|c| PluginError::Upstream(c.error))?;
        Ok(vec![CalendarEntry {
            content_rating: None,
            id: "n".into(),
            media_type: "film".into(),
            title: format!("{} visit {n}", caller().unwrap().user),
            subtitle: None,
            label: "Visit".into(),
            at: Utc.with_ymd_and_hms(2026, 12, 3, 0, 0, 0).unwrap(),
            all_day: true,
            available: false,
            image: None,
            link: None,
            ..Default::default()
        }])
    }
}

/// Serves `plugin` and registers it through its own Host.
async fn start<P: Plugin>(s: &common::Server, plugin: Arc<P>) -> Host {
    let url = common::spawn(runtime::router(plugin)).await;
    let host = Host::new(&s.plugins, &url, None);
    host.register().await.unwrap();
    host
}

#[tokio::test]
async fn a_plugin_keeps_its_own_documents() {
    let s = common::Server::start(None, true).await;
    let counter = Arc::new(Counter::default());
    let host = start(&s, counter.clone()).await;
    let own = host.store();

    assert_eq!(own.put("config", "auto-approve", &json!(true), Expect::Absent).await.unwrap(), Ok(1));
    let again = own.put("config", "auto-approve", &json!(false), Expect::Absent).await.unwrap();
    assert_eq!(again.unwrap_err().current, Some(1));
    assert_eq!(own.put("config", "auto-approve", &json!(false), Expect::Version(1)).await.unwrap(), Ok(2));
    let doc = own.get::<bool>("config", "auto-approve").await.unwrap().unwrap();
    assert_eq!((doc.value, doc.version), (false, 2));
    assert!(own.get::<Value>("config", "nothing").await.unwrap().is_none());

    for k in ["b", "a", "c", "a key/with slashes"] {
        own.put("things", k, &json!(k), Expect::Any).await.unwrap().unwrap();
    }
    let page = own.list::<String>("things", None, Some(2)).await.unwrap();
    let keys: Vec<_> = page.items.iter().map(|d| d.key.as_str()).collect();
    assert_eq!(keys, ["a", "a key/with slashes"]);
    let rest = own.list::<String>("things", page.next.as_deref(), Some(2)).await.unwrap();
    assert_eq!(rest.items.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    assert!(rest.next.is_none());

    assert_eq!(own.delete("things", "b", Expect::Version(9)).await.unwrap().unwrap_err().current, Some(1));
    assert_eq!(own.delete("things", "b", Expect::Any).await.unwrap(), Ok(true));
    assert_eq!(own.delete("things", "b", Expect::Any).await.unwrap(), Ok(false));

    // Another plugin has a store of its own: the same names, other documents.
    let other = start(&s, Arc::new(Other)).await;
    assert!(other.store().get::<Value>("config", "auto-approve").await.unwrap().is_none());

    // Data for a user only while answering a call for one.
    assert!(matches!(host.user_store().get::<Value>("visits", "calendar").await, Err(HostError::NoCaller)));
}

#[tokio::test]
async fn a_collection_with_a_bound_lets_go_what_was_written_longest_ago() {
    let s = common::Server::start(None, true).await;
    let host = start(&s, Arc::new(Counter::default())).await;
    let own = host.store();
    let large = "x".repeat(200 * 1024);
    for n in 0..12 {
        for collection in ["cache", "kept"] {
            own.put(collection, &format!("k{n:02}"), &large, Expect::Any).await.unwrap().unwrap();
        }
    }
    let keys = async |collection: &str| {
        let docs = own.list_all::<Value>(collection, "", None).await.unwrap();
        docs.into_iter().map(|d| d.key).collect::<Vec<_>>()
    };
    let cache = keys("cache").await;
    assert!(cache.len() <= 5 && cache.last().unwrap() == "k11", "within its 1 MiB, the newest there: {cache:?}");
    assert_eq!(keys("kept").await.len(), 12, "a collection with no bound");
}

#[tokio::test]
async fn a_plugin_queries_its_documents() {
    let s = common::Server::start(None, true).await;
    let host = start(&s, Arc::new(Counter::default())).await;
    let own = host.store();
    for (k, monitored, status) in
        [("c", true, "wanted"), ("a", true, "owned"), ("b", false, "wanted"), ("d", true, "wanted")]
    {
        let doc = json!({ "title": k.to_uppercase(), "monitored": monitored, "status": status });
        own.put("titles", k, &doc, Expect::Any).await.unwrap().unwrap();
    }
    let wanted = DocQuery::default().and(DocFilter::eq("monitored", true)).and(DocFilter::eq("status", "wanted"));
    let page = own.query::<Value>("titles", &wanted.clone().by_desc("title").only(&["title"])).await.unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(
        page.items.iter().map(|d| &d.value).collect::<Vec<_>>(),
        [&json!({ "title": "D" }), &json!({ "title": "C" })]
    );
    assert_eq!(own.count("titles", &wanted).await.unwrap(), 2);
    // Every match, read a page at a time.
    let all = own.query_all::<Value>("titles", &DocQuery::default().by("title").limit(1)).await.unwrap();
    assert_eq!(all.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    // Only its own.
    let other = start(&s, Arc::new(Other)).await;
    assert_eq!(other.store().count("titles", &DocQuery::default()).await.unwrap(), 0);
    // A query the store can't answer says why.
    let bad = DocQuery::default().and(DocFilter::eq("a'b", 1));
    let refused = own.query::<Value>("titles", &bad).await.unwrap_err().to_string();
    assert!(refused.contains("a'b"), "{refused}");
}

struct Other;

#[async_trait]
impl Plugin for Other {
    fn manifest(&self) -> Manifest {
        Manifest { id: "other".into(), name: "Other".into(), version: "0".into(), ..Default::default() }
    }
}

#[tokio::test]
async fn what_a_plugin_keeps_for_a_user_is_theirs() {
    let s = common::Server::start(None, true).await;
    let counter = Arc::new(Counter::default());
    let host = start(&s, counter.clone()).await;
    counter.host.set(host).ok().unwrap();
    let calendar = |who| calendar_for(&s, who);
    assert_eq!(calendar("ada@example.com").await, "ada@example.com visit 1");
    assert_eq!(calendar("ada@example.com").await, "ada@example.com visit 2");
    assert_eq!(calendar("bo@example.com").await, "bo@example.com visit 1");
}

#[tokio::test]
async fn a_plugin_reaches_a_users_data_with_no_call_for_them() {
    let s = common::Server::start(None, true).await;
    let counter = Arc::new(Counter::default());
    let host = start(&s, counter.clone()).await;
    counter.host.set(host.clone()).ok().unwrap();
    let calendar = |who| calendar_for(&s, who);
    calendar("ada@example.com").await;

    // A job, for no one: what it kept for Ada, read and written by her id.
    let ada = host.store_of("ada@example.com");
    let seen = ada.get::<u32>("visits", "calendar").await.unwrap().unwrap();
    assert_eq!(seen.value, 1);
    assert_eq!(ada.put("visits", "calendar", &5, Expect::Version(seen.version)).await.unwrap(), Ok(2));
    assert_eq!(calendar("ada@example.com").await, "ada@example.com visit 6");
    assert_eq!(calendar("bo@example.com").await, "bo@example.com visit 1");
    let bo = host.store_of("bo@example.com");
    assert_eq!(bo.put("visits", "calendar", &9, Expect::Version(1)).await.unwrap(), Ok(2));
    assert_eq!(calendar("bo@example.com").await, "bo@example.com visit 10");
    assert_eq!(host.store_users("visits").await.unwrap(), ["ada@example.com", "bo@example.com"]);
    assert_eq!(ada.list::<u32>("visits", None, None).await.unwrap().items.len(), 1);
    // Its own data isn't anyone's.
    host.store().put("visits", "total", &16, Expect::Any).await.unwrap().unwrap();
    assert!(ada.get::<u32>("visits", "total").await.unwrap().is_none());

    // Another plugin reaches only its own.
    let other = start(&s, Arc::new(Other)).await;
    assert!(other.store_of("ada@example.com").get::<u32>("visits", "calendar").await.unwrap().is_none());
    assert!(other.store_users("visits").await.unwrap().is_empty());
    assert_eq!(ada.delete("visits", "calendar", Expect::Any).await.unwrap(), Ok(true));
}

/// Asks for `who`'s calendar, the counter answering: its one entry's title.
async fn calendar_for(s: &common::Server, who: &str) -> String {
    let v: Value = palantarr_sdk::testing::client()
        .get(format!("{}/api/v1/calendar?start=2026-12-01&end=2026-12-31", s.ui))
        .header("X-Auth-Request-Email", who)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["failures"], json!([]), "{v}");
    v["entries"][0]["title"].as_str().unwrap().to_owned()
}

/// By a user's id alone, a plugin reaches only users it already keeps
/// something for: it starts keeping something for one only in a call for
/// them, so what it keeps never vouches for a user who never used it.
#[tokio::test]
async fn by_id_a_plugin_starts_keeping_nothing_for_a_user() {
    let s = common::Server::start(None, true).await;
    let counter = Arc::new(Counter::default());
    let host = start(&s, counter.clone()).await;
    counter.host.set(host.clone()).ok().unwrap();
    let bo = host.store_of("bo@example.com");

    let refused = bo.put("prefs", "notify", &json!({}), Expect::Any).await.unwrap_err().to_string();
    assert!(refused.contains("bo@example.com"), "{refused}");
    assert!(host.store_users("prefs").await.unwrap().is_empty());
    // Reading what isn't there tells nothing.
    assert!(bo.get::<Value>("prefs", "notify").await.unwrap().is_none());
    assert!(bo.list::<Value>("prefs", None, None).await.unwrap().items.is_empty());

    // Once kept in a call for him, by his id in any collection.
    calendar_for(&s, "bo@example.com").await;
    assert_eq!(bo.put("prefs", "notify", &json!({}), Expect::Absent).await.unwrap(), Ok(1));
    // Nor for anyone who never called it.
    let cy = host.store_of("cy@example.com").put("prefs", "notify", &json!({}), Expect::Any).await;
    assert!(cy.is_err(), "{cy:?}");
}

#[tokio::test]
async fn the_store_refuses_what_it_cant_take() {
    let s = common::Server::start(None, true).await;
    let r: Value = s
        .register_url(&common::spawn(runtime::router(Arc::new(Counter::default()))).await, None)
        .await
        .json()
        .await
        .unwrap();
    let key = r["key"].as_str().unwrap().to_owned();
    let put = |path: &str| palantarr_sdk::testing::client().put(format!("{}/api/v1/store/{path}", s.plugins));

    let anonymous = put("plugin/things/a").json(&json!(1)).send().await.unwrap();
    assert_eq!(anonymous.status(), 401);
    let bad_collection = put("plugin/Things/a").bearer_auth(&key).json(&json!(1)).send().await.unwrap();
    assert_eq!(bad_collection.status(), 400);
    let bad_version =
        put("plugin/things/a").bearer_auth(&key).header("If-Match", "soon").json(&json!(1)).send().await.unwrap();
    assert_eq!(bad_version.status(), 400);
    // Too large by what it says it is, refused before its body is read: a
    // body that never comes (one sent while it's refused can end in a
    // reset, not an answer).
    let never = futures::stream::pending::<Result<Vec<u8>, std::io::Error>>();
    let huge = put("plugin/things/a")
        .bearer_auth(&key)
        .header("content-type", "application/json")
        .header("content-length", (2 * 1024 * 1024).to_string())
        .body(reqwest::Body::wrap_stream(never))
        .send();
    let huge = palantarr_sdk::testing::comes("an answer before the body", huge).await;
    assert_eq!(huge.unwrap().status(), 413);
    // A user's data needs the grant for them.
    let no_grant = put("user/things/a").bearer_auth(&key).json(&json!(1)).send().await.unwrap();
    assert_eq!(no_grant.status(), 401);
    // A named user's, the plugin's key.
    let no_key = put("users/ada@example.com/things/a").json(&json!(1)).send().await.unwrap();
    assert_eq!(no_key.status(), 401);
    // And none of it is on the app's port.
    let ui = palantarr_sdk::testing::client().get(format!("{}/api/v1/store/plugin/things", s.ui)).send().await.unwrap();
    assert_eq!(ui.status(), 404);
}

/// The SDK's largest document is the server's: one that size is kept.
#[tokio::test]
async fn a_document_the_size_of_the_sdks_largest_is_kept() {
    let s = common::Server::start(None, true).await;
    let r: Value = s
        .register_url(&common::spawn(runtime::router(Arc::new(Counter::default()))).await, None)
        .await
        .json()
        .await
        .unwrap();
    let key = r["key"].as_str().unwrap();
    // A string's JSON is its two quotes more.
    let largest = serde_json::to_vec(&json!("A".repeat(palantarr_sdk::DOC_MAX_BYTES - 2))).unwrap();
    let put = palantarr_sdk::testing::client()
        .put(format!("{}/api/v1/store/plugin/things/a", s.plugins))
        .bearer_auth(key)
        .header("content-type", "application/json")
        .body(largest)
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), 200);
}
