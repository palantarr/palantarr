#![cfg(feature = "testing")]

//! The fake server keeps a plugin's store as the real one does: versions,
//! conflicts, pages; and fails, records and answers as a test says.

use palantarr_sdk::{
    BrokerResponse, DOC_MAX_BYTES, EmitEvent,
    runtime::{self, Expect},
    testing::FakeServer,
};
use serde_json::{Value, json};

#[tokio::test]
async fn it_keeps_a_store_as_the_server_does() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let store = runtime::host().expect("a host within it").store();

            // Written, read, written again only at the version read.
            assert_eq!(store.put("things", "a", &json!(1), Expect::Absent).await.unwrap(), Ok(1));
            assert!(store.put("things", "a", &json!(2), Expect::Absent).await.unwrap().is_err());
            assert_eq!(store.put("things", "a", &json!(2), Expect::Version(1)).await.unwrap(), Ok(2));
            assert!(store.put("things", "a", &json!(3), Expect::Version(1)).await.unwrap().is_err());
            let got = store.get::<Value>("things", "a").await.unwrap().unwrap();
            assert_eq!((got.value, got.version), (json!(2), 2));
            assert!(store.get::<Value>("things", "none").await.unwrap().is_none());

            // Listed in pages, in key order.
            for k in ["b", "c", "d"] {
                store.put("things", k, &json!(k), Expect::Any).await.unwrap().unwrap();
            }
            let first = store.list::<Value>("things", None, Some(3)).await.unwrap();
            let keys: Vec<_> = first.items.iter().map(|d| d.key.as_str()).collect();
            assert_eq!((keys, first.next.as_deref()), (vec!["a", "b", "c"], Some("c")));
            let rest = store.list::<Value>("things", first.next.as_deref(), Some(3)).await.unwrap();
            assert_eq!((rest.items.len(), rest.next), (1, None));

            // Deleted once.
            assert_eq!(store.delete("things", "d", Expect::Any).await.unwrap(), Ok(true));
            assert_eq!(store.delete("things", "d", Expect::Any).await.unwrap(), Ok(false));
        })
        .await;
}

#[tokio::test]
async fn it_keeps_a_document_up_to_the_stores_largest() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let store = runtime::host().unwrap().store();
            // A string's JSON is its two quotes more.
            let of = |bytes: usize| json!("A".repeat(bytes - 2));
            assert_eq!(store.put("things", "a", &of(DOC_MAX_BYTES), Expect::Any).await.unwrap(), Ok(1));
            assert!(store.put("things", "b", &of(DOC_MAX_BYTES + 1), Expect::Any).await.is_err());
            assert!(store.get::<Value>("things", "b").await.unwrap().is_none());
        })
        .await;
}

#[tokio::test]
async fn it_fails_records_and_answers_as_told() {
    let server = FakeServer::start().await;
    server.fail_store(Some("the disk is full"));
    server.answer_broker(|asked| {
        let answer = palantarr_sdk::BrokerAnswer { plugin: "p".into(), payload: json!(asked.capability) };
        Ok(BrokerResponse { answers: vec![answer], failures: vec![] })
    });
    server
        .within(async {
            let host = runtime::host().unwrap();
            let failed = host.store().get::<Value>("things", "a").await.unwrap_err();
            assert!(failed.to_string().contains("the disk is full"), "{failed}");

            host.emit_event(&EmitEvent { kind: "thing.done".into(), ..Default::default() }).await.unwrap();
            let answered = host.call_capability(&palantarr_sdk::BrokerRequest::new("thing.ask")).await.unwrap();
            assert_eq!(answered.answers[0].payload, json!("thing.ask"));
        })
        .await;
    assert_eq!(server.events()[0].kind, "thing.done");
}

#[tokio::test]
async fn a_whole_collection_is_read_across_its_pages() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let store = runtime::host().unwrap().store();
            for k in ["a/1", "a/2", "b/1"] {
                store.put("things", k, &json!(k), Expect::Any).await.unwrap().unwrap();
            }
            let all = store.list_all::<Value>("things", "", Some(1)).await.unwrap();
            let keys: Vec<_> = all.iter().map(|d| d.key.as_str()).collect();
            assert_eq!(keys, ["a/1", "a/2", "b/1"]);
            let under_a = store.list_all::<Value>("things", "a/", Some(1)).await.unwrap();
            assert_eq!(under_a.len(), 2);

            server.fail_store(Some("the disk is full"));
            assert!(store.list_all::<Value>("things", "", None).await.is_err());
        })
        .await;
}

#[tokio::test]
async fn kept_documents_are_none_without_a_server_and_all_of_them_with_one() {
    const SHELF: runtime::Kept<Value> = runtime::Kept::new("shelf");
    assert!(SHELF.all().await.unwrap().is_empty());
    SHELF.keep("lost", &json!("nowhere")).await.unwrap();

    let server = FakeServer::start().await;
    server
        .within(async {
            SHELF.keep("b", &json!("second")).await.unwrap();
            SHELF.keep("a", &json!("first")).await.unwrap();
            assert_eq!(SHELF.all().await.unwrap(), [json!("first"), json!("second")]);
            assert_eq!(SHELF.keys().await.unwrap(), ["a".to_owned(), "b".to_owned()].into());

            server.fail_store(Some("the disk is full"));
            assert!(SHELF.all().await.is_err());
            assert!(SHELF.keep("c", &json!("third")).await.is_err());
        })
        .await;
}

/// Which results are kept, each marked; a store that fails is the
/// answer's failure, never "none kept".
#[tokio::test]
async fn found_results_are_marked_kept_or_not() {
    const SHELF: runtime::Kept<Value> = runtime::Kept::new("shelf");
    let found = || ["a", "b", "c"].map(str::to_owned);
    let unkept = SHELF.marked(found(), |f| f.as_str()).await.unwrap();
    assert!(unkept.iter().all(|(_, kept)| !kept), "without a server, none");

    let server = FakeServer::start().await;
    server
        .within(async {
            SHELF.keep("b", &json!("second")).await.unwrap();
            let marked = SHELF.marked(found(), |f| f.as_str()).await.unwrap();
            let marked: Vec<(&str, bool)> = marked.iter().map(|(f, kept)| (f.as_str(), *kept)).collect();
            assert_eq!(marked, [("a", false), ("b", true), ("c", false)]);

            server.fail_store(Some("the disk is full"));
            assert!(SHELF.marked(found(), |f| f.as_str()).await.is_err());
        })
        .await;
}

/// A request is for one of the media types the plugin's manifest offers,
/// said by its name; another is declined.
#[tokio::test]
async fn a_kept_request_is_for_the_media_types_the_manifest_offers() {
    use palantarr_sdk::{ItemRef, Manifest, MediaType, RequestStatus};
    const SHELF: runtime::Kept<Value> = runtime::Kept::new("shelf");
    let offers = Manifest {
        name: "Driftmoor Press".into(),
        media_types: vec![
            MediaType::new("zine", "Zines"),
            MediaType::new("map", "Maps"),
            MediaType::new("tape", "Tapes"),
        ],
        ..Default::default()
    };
    let item = |media_type: &str| ItemRef::new(media_type, "7");
    let found = async { Ok(Some(("7".to_owned(), json!("kept")))) };
    FakeServer::serving(async {
        let declined = SHELF.request(&offers, &item("film"), found).await.unwrap().unwrap_err();
        assert_eq!(declined.status, RequestStatus::Declined);
        assert_eq!(declined.message.as_deref(), Some("Driftmoor Press only offers zines, maps and tapes"));
        let found = async { Ok(Some(("7".to_owned(), json!("kept")))) };
        assert_eq!(SHELF.request(&offers, &item("map"), found).await.unwrap().unwrap(), json!("kept"));
        assert_eq!(SHELF.all().await.unwrap(), [json!("kept")]);
    })
    .await;
}

#[tokio::test]
async fn it_refuses_a_collection_the_server_would() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let store = runtime::host().unwrap().store();
            let refused = store.put("my_things", "a", &json!(1), Expect::Any).await.unwrap_err();
            assert!(refused.to_string().contains("collection"), "{refused}");
            assert!(store.get::<Value>("my_things", "a").await.is_err());
            assert!(store.list::<Value>("my_things", None, None).await.is_err());
            assert!(store.delete("my_things", "a", Expect::Any).await.is_err());
        })
        .await;
}

/// Keeps what it's sent for the user it's called for.
struct Keeper;

#[async_trait::async_trait]
impl runtime::Plugin for Keeper {
    fn manifest(&self) -> palantarr_sdk::Manifest {
        palantarr_sdk::Manifest {
            id: "keeper".into(),
            name: "Keeper".into(),
            version: "0".into(),
            ..Default::default()
        }
    }

    async fn app(&self, r: palantarr_sdk::AppRequest) -> Result<Value, runtime::PluginError> {
        let host = runtime::host().expect("a host while serving");
        let kept = host.user_store().put("notes", "last", &r.body, Expect::Any).await?;
        Ok(json!(kept.is_ok()))
    }
}

#[tokio::test]
async fn a_users_data_is_theirs_from_a_call_for_them_or_by_their_id() {
    let server = FakeServer::start().await;
    let served = server.serve(Keeper).await;
    let r = served.call(palantarr_sdk::http::Method::Post, "/v1/app/keep", Some("browse"), Some(&json!("hello"))).await;
    assert_eq!(r.status(), 200, "{}", r.text());

    let host = server.host();
    let ada = host.store_of("ada@example.com");
    assert_eq!(ada.get::<Value>("notes", "last").await.unwrap().unwrap().value, json!("hello"));
    assert!(host.store_of("bo@example.com").get::<Value>("notes", "last").await.unwrap().is_none());
    assert!(host.store().get::<Value>("notes", "last").await.unwrap().is_none());
    ada.put("notes", "first", &json!("hi"), Expect::Absent).await.unwrap().unwrap();
    assert_eq!(ada.list_all::<Value>("notes", "", None).await.unwrap().len(), 2);
    assert_eq!(host.store_users("notes").await.unwrap(), ["ada@example.com"]);
    assert!(host.store_users("other").await.unwrap().is_empty());
}
