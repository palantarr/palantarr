//! The conformance check, against a plugin written with the SDK and against
//! plain JSON servers that get the contract right or wrong.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;

use async_trait::async_trait;
use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::time::Duration;

use palantarr_conformance::{Finding, StandIn, Writes, check};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Dataset, DatasetRows, Manifest, MediaType, OfferedCapability,
    runtime::{self, PluginError},
    service,
};
use serde_json::{Value, json};

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn failed(findings: &[Finding]) -> Vec<String> {
    findings.iter().filter_map(|f| f.problem.as_ref().map(|p| format!("{}: {p}", f.check))).collect()
}

struct Films;

#[async_trait]
impl runtime::Plugin for Films {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "films".into(),
            name: "Films".into(),
            version: "1.0.0".into(),
            media_types: vec![MediaType::new("movie", "Movies")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            datasets: vec![Dataset {
                id: "films".into(),
                label: "Films".into(),
                description: None,
                fields: vec![],
                needs: None,
            }],
            ..Default::default()
        }
    }

    async fn calendar(&self, _query: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![])
    }

    async fn dataset(&self, _id: &str) -> Result<DatasetRows, PluginError> {
        Ok(DatasetRows { rows: vec![] })
    }
}

#[tokio::test]
async fn a_plugin_written_with_the_sdk_conforms() {
    let url = serve(runtime::router(std::sync::Arc::new(Films))).await;
    let findings = check(&url, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    for what in ["healthz", "manifest", "calendar", "dataset films", "an unknown service"] {
        assert!(findings.iter().any(|f| f.check == what), "checked {what}: {findings:?}");
    }
}

/// A plugin in no particular language: its manifest, and each service's
/// answer, as given.
fn plain(manifest: Value, answers: Value) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/manifest", get(move || async move { Json(manifest) }))
        .route(
            "/v1/capabilities/{service}",
            post(move |axum::extract::Path(s): axum::extract::Path<String>| async move {
                match answers.get(&s) {
                    Some(a) => (StatusCode::OK, Json(a.clone())),
                    None => (StatusCode::NOT_FOUND, Json(json!({ "error": "no such service" }))),
                }
            }),
        )
        .route("/v1/images/{*reference}", get(film_image))
}

/// The images of a [`plain`] plugin.
async fn film_image(axum::extract::Path(reference): axum::extract::Path<String>) -> Response {
    let image = |kind: &'static str, bytes: &'static str| ([("content-type", kind)], bytes).into_response();
    match reference.as_str() {
        "films/1/cover" | "films/a%20b/cover" | "art/Show/S01E01-thumb.jpg" => image("image/jpeg", "jpeg"),
        "films/empty" => image("image/jpeg", ""),
        "films/page" => image("text/html", "<html>"),
        "films/down" => (StatusCode::BAD_GATEWAY, Json(json!({ "error": "its upstream is down" }))).into_response(),
        _ => (StatusCode::NOT_FOUND, Json(json!({ "error": "no such image" }))).into_response(),
    }
}

fn manifest() -> Value {
    json!({ "id": "plain", "name": "Plain", "version": "1.0.0", "api_version": "v1",
            "media_types": [{ "id": "movie", "name": "Movies" }],
            "offers": [{ "capability": "calendar" }] })
}

#[tokio::test]
async fn a_plugin_in_any_language_conforms_by_its_json() {
    let url = serve(plain(manifest(), json!({ "calendar": [] }))).await;
    assert_eq!(failed(&check(&url, None, Writes::Send).await), Vec::<String>::new());
}

#[tokio::test]
async fn what_a_plugin_says_it_holds_of_a_user_is_in_its_shape() {
    let mut m = manifest();
    m["user_data"] = json!(true);
    for (answer, right) in [(json!({ "records": [] }), true), (json!({ "records": "none" }), false)] {
        let app = plain(m.clone(), json!({ "calendar": [] }))
            .route("/v1/user-data/take", post(move || async move { Json(answer) }));
        let failed = failed(&check(&serve(app).await, None, Writes::Send).await);
        assert_eq!(failed.is_empty(), right, "{failed:?}");
    }
}

#[tokio::test]
async fn a_plugin_says_which_features_it_cant_do_without() {
    let mut m = manifest();
    m["media_types"][0]["fields"] = json!([{ "id": "plays", "label": "Plays", "kind": "number", "personal": true }]);
    for (requires, wrong) in [
        (json!([]), Some("requires: uses personal, and doesn't say so")),
        (json!(["personal"]), None),
        (json!(["personal", "something-newer"]), Some("requires: Plain can't do without something-newer")),
    ] {
        m["requires"] = requires;
        let failed =
            failed(&check(&serve(plain(m.clone(), json!({ "calendar": [] }))).await, None, Writes::Send).await);
        assert_eq!(failed.len(), usize::from(wrong.is_some()), "{failed:?}");
        assert!(wrong.is_none_or(|w| failed[0].starts_with(w)), "{failed:?}");
    }
}

#[tokio::test]
async fn a_manifest_the_server_would_refuse_fails() {
    let mut m = manifest();
    m["id"] = json!("Not An Id");
    let url = serve(plain(m, json!({ "calendar": [] }))).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("manifest: ") && f.contains("plugin id")), "{failed:?}");
}

#[tokio::test]
async fn a_settings_default_outside_its_options_fails() {
    let shade = |default: &str| {
        json!({ "id": "shade", "label": "Shade", "kind": "text", "default": default,
                "options": [{ "value": "red", "label": "Red" }, { "value": "blue", "label": "Blue" }] })
    };
    let list = |field: Value| json!({ "id": "walls", "label": "Walls", "kind": "list", "fields": [field] });
    for (setting, right) in
        [(shade("blue"), true), (shade("pink"), false), (list(shade("red")), true), (list(shade("pink")), false)]
    {
        let mut m = manifest();
        m["settings"] = json!([setting]);
        let failed = failed(&check(&serve(plain(m, json!({ "calendar": [] }))).await, None, Writes::Send).await);
        assert_eq!(failed.is_empty(), right, "{setting}: {failed:?}");
        assert!(right || failed[0].contains("the default isn't one of: red, blue"), "{failed:?}");
    }
}

#[tokio::test]
async fn an_answer_of_the_wrong_shape_fails() {
    let url = serve(plain(manifest(), json!({ "calendar": { "entries": [] } }))).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("calendar: ")), "{failed:?}");
}

#[tokio::test]
async fn what_a_library_added_last_says_which_title_each_line_is() {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "library" }]);
    m["fills"] = json!([{ "id": "recent", "slot": "home.widget", "label": "Added", "content": { "kind": "list" } }]);
    let listing = async |line: Value| {
        let app = plain(m.clone(), json!({ "library": [] }))
            .route("/v1/fills/recent", get(move || async move { Json(json!({ "kind": "list", "items": [line] })) }));
        failed(&check(&serve(app).await, None, Writes::Send).await)
    };
    let said = listing(json!({ "title": "Orbit Line" })).await;
    assert!(said.iter().any(|f| f.starts_with("fill recent: ") && f.contains("Orbit Line")), "{said:?}");
    let item = json!({ "id": "1", "media_type": "movie" });
    assert_eq!(listing(json!({ "title": "Orbit Line", "item": item })).await, Vec::<String>::new());
}

/// The server answers everyone from one user's library when a plugin says
/// it's `everyones`, so one that differs by who asks would show another's.
#[tokio::test]
async fn a_library_said_to_be_everyones_is_the_same_for_two_users() {
    let asked = async |everyones: bool, theirs: bool| {
        let mut m = manifest();
        m["offers"] = json!([{ "capability": "library", "everyones": everyones }]);
        let library = move |headers: axum::http::HeaderMap| async move {
            let user = headers.get(palantarr_sdk::USER_HEADER).map(|u| u.to_str().unwrap().to_owned());
            let id = user.filter(|_| theirs).unwrap_or_default();
            Json(json!([{ "id": format!("1{id}"), "media_type": "movie", "title": "Orbit Line", "available": true }]))
        };
        let app = Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .route("/v1/manifest", get(move || async move { Json(m) }))
            .route("/v1/capabilities/library", post(library))
            .fallback(|| async { (StatusCode::NOT_FOUND, Json(json!({ "error": "no such service" }))) });
        failed(&check(&serve(app).await, None, Writes::Send).await)
    };
    let said = asked(true, true).await;
    assert!(said.len() == 1 && said[0].starts_with("library everyones: "), "{said:?}");
    assert_eq!(asked(true, false).await, Vec::<String>::new());
    assert_eq!(asked(false, true).await, Vec::<String>::new(), "each user's own, as it says");
}

/// A fill in no slot is never shown, and nothing else says so.
#[tokio::test]
async fn a_fill_for_a_slot_the_shell_hasnt_got_fails() {
    let filling = async |slot: &str| {
        let mut m = manifest();
        m["fills"] =
            json!([{ "id": "f", "slot": slot, "label": "F", "media_types": [], "content": { "kind": "stat" } }]);
        let app = plain(m, json!({ "calendar": [] }))
            .route("/v1/fills/f", get(|| async { Json(json!({ "kind": "stat", "value": "1" })) }));
        failed(&check(&serve(app).await, None, Writes::Send).await)
    };
    let said = filling("home.widgets").await;
    assert!(said.iter().any(|f| f.starts_with("fills-placed: ") && f.contains("home.widgets")), "{said:?}");
    let said = filling("plain.unsaid").await;
    assert!(said.iter().any(|f| f.starts_with("fills-placed: ") && f.contains("plain.unsaid")), "{said:?}");
    // Another plugin's slot is for a check of both together.
    for fine in ["home.widget", "elsewhere.badge"] {
        assert_eq!(filling(fine).await, Vec::<String>::new(), "{fine}");
    }
}

#[test]
fn plugins_checked_together_fill_only_slots_one_of_them_or_the_shell_has() {
    let slot = json!({ "id": "shelf.badge", "label": "Badge", "accepts": ["stat"] });
    let shelf = Manifest { slots: vec![serde_json::from_value(slot).unwrap()], ..Manifest::new("shelf", "Shelf", "1") };
    let filler = |slot: &str| {
        let fill = json!({ "id": "f", "slot": slot, "label": "F", "content": { "kind": "stat" } });
        Manifest { fills: vec![serde_json::from_value(fill).unwrap()], ..Manifest::new("filler", "Filler", "1") }
    };
    let said = |slot: &str| failed(&palantarr_conformance::fills_placed(&[shelf.clone(), filler(slot)]));
    assert_eq!(said("shelf.badge"), Vec::<String>::new());
    assert_eq!(said("home.widget"), Vec::<String>::new());
    for nowhere in ["shelf.badges", "gone.badge", "home.widgets"] {
        let said = said(nowhere);
        assert!(said.len() == 1 && said[0].contains("filler") && said[0].contains(nowhere), "{said:?}");
    }
}

#[tokio::test]
async fn an_error_is_an_answer_when_it_says_why() {
    let app = plain(manifest(), json!({ "calendar": [] })).route(
        "/v1/capabilities/calendar",
        post(|| async { (StatusCode::BAD_GATEWAY, Json(json!({ "error": "upstream down" }))) }),
    );
    let url = serve(app).await;
    assert_eq!(failed(&check(&url, None, Writes::Send).await), Vec::<String>::new());

    let app = plain(manifest(), json!({ "calendar": [] }))
        .route("/v1/capabilities/calendar", post(|| async { (StatusCode::BAD_GATEWAY, "upstream down") }));
    let url = serve(app).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("calendar: ")), "{failed:?}");
}

#[tokio::test]
async fn an_offered_service_answering_unsupported_fails() {
    let app = plain(manifest(), json!({ "calendar": [] })).route(
        "/v1/capabilities/calendar",
        post(|| async { (StatusCode::NOT_IMPLEMENTED, Json(json!({ "error": "not supported" }))) }),
    );
    let url = serve(app).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("calendar: ") && f.contains("501")), "{failed:?}");
}

#[tokio::test]
async fn a_registered_plugin_refuses_calls_without_its_key() {
    let url = serve(plain(manifest(), json!({ "calendar": [] }))).await;
    let failed = failed(&check(&url, Some("its-key"), Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("the key: ")), "answered without the key: {failed:?}");
}

#[tokio::test]
async fn a_brokered_service_is_held_to_its_payloads_shape() {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "queue" }, { "capability": "history" }, { "capability": "indexer.search" }]);
    let answers = json!({
        "queue": { "items": [] },
        "history": { "items": "none" },
        "indexer.search": { "results": [] },
    });
    let failed = failed(&check(&serve(plain(m, answers)).await, None, Writes::Send).await);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].starts_with("history: "), "{failed:?}");
}

#[tokio::test]
async fn an_items_image_is_its_own_images_reference_or_none() {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "library" }, { "capability": "search" }, { "capability": "lookup" }]);
    let item = |image: Value| json!({ "id": "1", "media_type": "movie", "title": "A Film", "image": image });
    let answers = |image: Value| {
        json!({
            "library": [item(image.clone())],
            "search": [item(image.clone())],
            "lookup": item(image),
        })
    };
    for fine in [json!("plugin-image:films/1/cover"), Value::Null] {
        let url = serve(plain(m.clone(), answers(fine.clone()))).await;
        assert_eq!(failed(&check(&url, None, Writes::Send).await), Vec::<String>::new(), "{fine}");
    }
    let url = serve(plain(m.clone(), answers(json!("https://images.example/1.jpg")))).await;
    let mut failed = failed(&check(&url, None, Writes::Send).await);
    failed.sort();
    assert_eq!(failed.len(), 3, "{failed:?}");
    for (f, service) in failed.iter().zip(["library", "lookup", "search"]) {
        assert!(f.starts_with(&format!("{service}: ")) && f.contains("https://images.example/1.jpg"), "{f}");
    }
}

/// Every image it gave, wherever it did, is asked of it: one it doesn't
/// know is a cover no one sees. One its upstream fails to give isn't its
/// fault, and says why.
#[tokio::test]
async fn an_image_it_gives_is_one_it_serves() {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "library" }, { "capability": "search" }]);
    m["fills"] = json!([{ "id": "recent", "slot": "home.widget", "label": "Recent", "content": { "kind": "list" } }]);
    let given = |reference: &str| json!([{ "id": "1", "media_type": "movie", "title": "A Film", "image": reference }]);
    let app = |library: &str, listed: &str| {
        let list = json!({ "kind": "list", "items": [{ "title": "A Film", "image": listed,
            "item": { "id": "1", "media_type": "movie", "title": "A Film" } }] });
        let answers = json!({ "library": given(library), "search": given("plugin-image:films/a%20b/cover") });
        plain(m.clone(), answers).route("/v1/fills/recent", get(move || async move { Json(list) }))
    };
    let images = async |library: &str, listed: &str| {
        let findings = check(&serve(app(library, listed)).await, None, Writes::Send).await;
        assert!(findings.iter().any(|f| f.check == "images"), "checked: {findings:?}");
        failed(&findings)
    };
    assert_eq!(images("plugin-image:films/1/cover", "plugin-image:films/down").await, Vec::<String>::new());
    for (wrong, why) in [
        ("plugin-image:plain:films/1/cover", "404"),
        ("plugin-image:films/empty", "empty"),
        ("plugin-image:films/page", "text/html"),
    ] {
        for (failed, from) in [
            (images(wrong, "plugin-image:films/1/cover").await, "library"),
            (images("plugin-image:films/1/cover", wrong).await, "fills/recent"),
        ] {
            assert_eq!(failed.len(), 1, "{failed:?}");
            let f = &failed[0];
            assert!(f.starts_with("images: ") && [wrong, why, from].iter().all(|said| f.contains(said)), "{f}");
        }
    }
}

#[tokio::test]
async fn a_parts_image_is_its_own_images_reference_or_none() {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "library" }]);
    let library = |image: Value| {
        json!({ "library": [{ "id": "1", "media_type": "series", "title": "A Show", "parts": [
            { "id": "s1", "label": "Season 1", "parts": [{ "id": "s1e1", "label": "E01", "image": image }] }
        ] }] })
    };
    for fine in [json!("plugin-image:art/Show/S01E01-thumb.jpg"), Value::Null] {
        let url = serve(plain(m.clone(), library(fine.clone()))).await;
        assert_eq!(failed(&check(&url, None, Writes::Send).await), Vec::<String>::new(), "{fine}");
    }
    let url = serve(plain(m, library(json!("https://images.example/1.jpg")))).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].starts_with("library: ") && failed[0].contains("https://images.example/1.jpg"), "{failed:?}");
}

#[tokio::test]
async fn a_discovered_titles_and_a_calendar_entrys_image_is_its_own_images_reference_or_none() {
    let discovered = |image: Value| {
        json!({ "lists": [{ "id": "recent", "label": "Recent", "items": [
            { "id": "1", "media_type": "movie", "title": "A Film", "image": image }
        ] }] })
    };
    let calendar = |image: Value| {
        json!([{ "id": "1", "media_type": "movie", "title": "A Film", "label": "Release",
            "at": "2026-01-01T00:00:00Z", "image": image }])
    };
    for (service, answer) in [("discover", &discovered as &dyn Fn(Value) -> Value), ("calendar", &calendar)] {
        let mut m = manifest();
        m["offers"] = json!([{ "capability": service }]);
        for fine in [json!("plugin-image:films/1/cover"), Value::Null] {
            let url = serve(plain(m.clone(), json!({ service: answer(fine.clone()) }))).await;
            assert_eq!(failed(&check(&url, None, Writes::Send).await), Vec::<String>::new(), "{service} {fine}");
        }
        let url = serve(plain(m, json!({ service: answer(json!("/v1/images/films/1/cover")) }))).await;
        let failed = failed(&check(&url, None, Writes::Send).await);
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert!(
            failed[0].starts_with(&format!("{service}: ")) && failed[0].contains("/v1/images/films/1/cover"),
            "{failed:?}"
        );
    }
}

/// An identifier's answer, made from the keys it was asked.
type IdentifyAnswer = fn(&[String]) -> Value;

/// An identifier answering as `answer` says.
fn identifier(answer: IdentifyAnswer) -> Router {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "identify" }]);
    plain(m, json!({})).route(
        "/v1/capabilities/identify",
        post(move |Json(asked): Json<Value>| async move {
            let keys: Vec<String> = asked["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| i["key"].as_str().unwrap().to_owned())
                .collect();
            Json(answer(&keys))
        }),
    )
}

fn film(confidence: u8) -> Value {
    json!({ "media_type": "movie", "title": "A Film", "confidence": confidence,
            "evidence": [{ "signal": "name", "agrees": true }] })
}

#[tokio::test]
async fn identify_answers_each_item_asked_with_its_candidates_best_first() {
    let url = serve(identifier(|keys| {
        json!({ "items": keys.iter().map(|k| json!({ "key": k, "candidates": [film(80), film(20)] })).collect::<Vec<_>>() })
    }))
    .await;
    let findings = check(&url, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    assert!(findings.iter().any(|f| f.check == "identify"), "{findings:?}");
}

#[tokio::test]
async fn identify_held_to_its_contract() {
    let wrong: [(&str, IdentifyAnswer); 6] = [
        ("an item left out", |keys| json!({ "items": [{ "key": keys[0] }] })),
        ("an item not asked", |keys| {
            let mut items: Vec<Value> = keys.iter().map(|k| json!({ "key": k })).collect();
            items.push(json!({ "key": "not-asked" }));
            json!({ "items": items })
        }),
        (
            "an item twice",
            |keys| json!({ "items": keys.iter().chain(keys).map(|k| json!({ "key": k })).collect::<Vec<_>>() }),
        ),
        (
            "over 100",
            |keys| json!({ "items": keys.iter().map(|k| json!({ "key": k, "candidates": [film(101)] })).collect::<Vec<_>>() }),
        ),
        (
            "worse first",
            |keys| json!({ "items": keys.iter().map(|k| json!({ "key": k, "candidates": [film(20), film(80)] })).collect::<Vec<_>>() }),
        ),
        ("another media type", |keys| {
            let mut c = film(80);
            c["media_type"] = json!("book");
            json!({ "items": keys.iter().map(|k| json!({ "key": k, "candidates": [c.clone()] })).collect::<Vec<_>>() })
        }),
    ];
    for (what, answer) in wrong {
        let failed = failed(&check(&serve(identifier(answer)).await, None, Writes::Send).await);
        assert!(failed.iter().any(|f| f.starts_with("identify: ")), "{what}: {failed:?}");
    }
}

/// What a tagger says of a file, from its key.
type TagAnswer = fn(&str) -> Value;

/// A plugin tagging each file asked about as `answer` says.
fn tagger(answer: TagAnswer) -> Router {
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "file.tags" }]);
    plain(m, json!({})).route(
        "/v1/capabilities/file.tags",
        post(move |Json(asked): Json<Value>| async move {
            let files = asked["files"].as_array().into_iter().flatten();
            Json(json!({ "files": files.map(|f| answer(f["key"].as_str().unwrap())).collect::<Vec<_>>() }))
        }),
    )
}

#[tokio::test]
async fn file_tags_held_to_its_contract() {
    fn tagged(key: &str, tags: &[(&str, u16)]) -> Value {
        let tags: Vec<Value> = tags.iter().map(|(tag, sure)| json!({ "tag": tag, "confidence": sure })).collect();
        json!({ "key": key, "tags": tags })
    }
    let right = |key: &str| tagged(key, &[("format:mkv", 50), ("shape:round", 20)]);
    let findings = check(&serve(tagger(right)).await, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    assert!(findings.iter().any(|f| f.check == "file.tags"), "{findings:?}");

    let wrong: [(&str, TagAnswer); 6] = [
        ("one answer for them all", |_| tagged("0", &[])),
        ("a tag that's no prefix and value", |key| tagged(key, &[("mkv", 50)])),
        ("over 100", |key| tagged(key, &[("format:mkv", 101)])),
        ("the least sure first", |key| tagged(key, &[("format:mkv", 20), ("format:avi", 50)])),
        ("sure as if it were read", |key| tagged(key, &[("format:mkv", 95)])),
        ("no answer", |_| json!("nothing")),
    ];
    for (what, answer) in wrong {
        let failed = failed(&check(&serve(tagger(answer)).await, None, Writes::Send).await);
        assert!(failed.iter().any(|f| f.starts_with("file.tags: ")), "{what}: {failed:?}");
    }
}

#[tokio::test]
async fn a_plugin_registered_with_a_stand_in_is_checked_with_its_key() {
    let server = StandIn::start("127.0.0.1:0", Default::default()).await.unwrap();
    let bound = runtime::bind().await.unwrap();
    let url = bound.url.clone();
    let served = bound.serve(Films, server.url(), None);
    let findings = server.check(&url, Duration::from_secs(10), Writes::Send).await;
    served.stop();
    assert_eq!(failed(&findings), Vec::<String>::new());
    for what in ["registers", "calendar", "the key"] {
        assert!(findings.iter().any(|f| f.check == what), "checked {what}: {findings:?}");
    }
}

#[tokio::test]
async fn a_plugin_that_never_registers_fails() {
    let server = StandIn::start("127.0.0.1:0", Default::default()).await.unwrap();
    let url = serve(plain(manifest(), json!({ "calendar": [] }))).await;
    let failed = failed(&server.check(&url, Duration::from_millis(200), Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("registers: ")), "{failed:?}");
}

/// A plain plugin offering `services`, answering each as given.
fn offering(services: &[&str], answers: Value) -> Router {
    let mut m = manifest();
    m["offers"] = Value::Array(services.iter().map(|s| json!({ "capability": s })).collect());
    plain(m, answers)
}

const CORE: [&str; 6] = ["request", "request.status", "lookup", "policy", "artwork", "llm"];

fn core_answers() -> Value {
    json!({
        "request": { "status": "requested" },
        "request.status": [],
        "lookup": null,
        "policy": { "allowed": [true] },
        "artwork": [{}],
        "llm": { "text": "" },
    })
}

#[tokio::test]
async fn every_core_service_is_asked() {
    let findings = check(&serve(offering(&CORE, core_answers())).await, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    for what in CORE {
        assert!(findings.iter().any(|f| f.check == what), "checked {what}: {findings:?}");
    }
}

#[tokio::test]
async fn a_core_service_is_held_to_its_shape() {
    let wrong = [
        ("request", json!({ "message": "no status" })),
        ("request.status", json!({ "items": [] })),
        ("lookup", json!([])),
        ("policy", json!({ "allowed": "yes" })),
        ("artwork", json!({})),
        ("llm", json!("not an object")),
    ];
    for (service, answer) in wrong {
        let mut answers = core_answers();
        answers[service] = answer;
        let failed = failed(&check(&serve(offering(&CORE, answers)).await, None, Writes::Send).await);
        assert_eq!(failed.len(), 1, "{service}: {failed:?}");
        assert!(failed[0].starts_with(&format!("{service}: ")), "{service}: {failed:?}");
    }
}

#[tokio::test]
async fn llm_is_asked_a_typed_question_and_held_to_a_typed_answer() {
    // Answers as an `LlmAnswer` only when asked an `LlmRequest` with
    // something to answer.
    let typed = |answer: Value| {
        let mut m = manifest();
        m["offers"] = json!([{ "capability": "llm" }]);
        Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .route("/v1/manifest", get(move || async move { Json(m) }))
            .route(
                "/v1/capabilities/llm",
                post(move |Json(asked): Json<Value>| async move {
                    match serde_json::from_value::<palantarr_sdk::LlmRequest>(asked) {
                        Ok(q) if !q.task.is_empty() && !q.prompt.trim().is_empty() => Json(answer),
                        _ => Json(json!("not a typed question")),
                    }
                }),
            )
            .route(
                "/v1/capabilities/{service}",
                post(|| async { (StatusCode::NOT_FOUND, Json(json!({ "error": "no such service" }))) }),
            )
    };
    let findings = check(&serve(typed(json!({ "text": "OK", "model": "m" }))).await, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    assert!(findings.iter().any(|f| f.check == "llm"), "{findings:?}");
    let failed = failed(&check(&serve(typed(json!({ "text": 5 }))).await, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("llm: ")), "{failed:?}");
}

#[tokio::test]
async fn policy_and_artwork_answer_each_item_asked() {
    for (service, answer) in [("policy", json!({ "allowed": [] })), ("artwork", json!([{}, {}]))] {
        let mut answers = core_answers();
        answers[service] = answer;
        let failed = failed(&check(&serve(offering(&CORE, answers)).await, None, Writes::Send).await);
        assert!(failed.iter().any(|f| f.starts_with(&format!("{service}: "))), "{service}: {failed:?}");
    }
}

#[tokio::test]
async fn assets_are_held_to_their_shape() {
    let good = offering(&["assets"], json!({}))
        .route("/v1/assets/{media_type}/{id}", get(|| async { Json(json!({ "assets": [] })) }));
    let findings = check(&serve(good).await, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    assert!(findings.iter().any(|f| f.check == "assets"), "{findings:?}");

    let bad = offering(&["assets"], json!({}))
        .route("/v1/assets/{media_type}/{id}", get(|| async { Json(json!({ "assets": "none" })) }));
    let failed = failed(&check(&serve(bad).await, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("assets: ")), "{failed:?}");
}

/// A plain plugin subscribed to `subscriptions`, answering an event with
/// `status` and `body`.
fn subscriber(subscriptions: Value, status: StatusCode, body: &'static str) -> Router {
    let mut m = manifest();
    m["subscriptions"] = subscriptions;
    plain(m, json!({ "calendar": [] })).route(
        "/v1/events",
        post(move |Json(event): Json<Value>| async move {
            let well_formed = event["kind"].is_string() && event["id"].is_string() && event["at"].is_string();
            match well_formed {
                true => (status, body),
                false => (StatusCode::UNPROCESSABLE_ENTITY, "not an event"),
            }
        }),
    )
}

#[tokio::test]
async fn an_event_is_delivered_for_each_kind_subscribed() {
    let url = serve(subscriber(json!(["media.*", "request.updated", "*"]), StatusCode::OK, "{\"ok\":true}")).await;
    let findings = check(&url, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    let events: Vec<&str> =
        findings.iter().filter(|f| f.check.starts_with("event ")).map(|f| f.check.as_str()).collect();
    assert_eq!(events.len(), 3, "{findings:?}");
    assert!(events.contains(&"event request.updated"), "{events:?}");

    let url = serve(subscriber(json!(["media.*"]), StatusCode::INTERNAL_SERVER_ERROR, "broke")).await;
    let failed = failed(&check(&url, None, Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("event media.")), "{failed:?}");
}

#[tokio::test]
async fn a_registered_plugin_refuses_a_wrong_key() {
    // Refuses a call with no key, but takes any key at all.
    let app = plain(manifest(), json!({ "calendar": [] })).layer(axum::middleware::from_fn(
        |req: axum::extract::Request, next: axum::middleware::Next| async move {
            let keyed = req.headers().contains_key(palantarr_sdk::KEY_HEADER);
            let open = matches!(req.uri().path(), "/healthz" | "/v1/manifest");
            match keyed || open {
                true => next.run(req).await,
                false => axum::response::IntoResponse::into_response(StatusCode::UNAUTHORIZED),
            }
        },
    ));
    let failed = failed(&check(&serve(app).await, Some("its-key"), Writes::Send).await);
    assert!(failed.iter().any(|f| f.starts_with("a wrong key: ")), "{failed:?}");
    assert!(!failed.iter().any(|f| f.starts_with("the key: ")), "{failed:?}");
}

/// A plain plugin offering `request` and subscribed to every event,
/// recording each call's path.
fn recorder() -> (Router, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let mut m = manifest();
    m["offers"] = json!([{ "capability": "calendar" }, { "capability": "request" }]);
    m["subscriptions"] = json!(["*"]);
    let record = seen.clone();
    let app = plain(m, json!({ "calendar": [], "request": { "status": "requested" } }))
        .route("/v1/events", post(|| async { Json(json!({ "ok": true })) }))
        .layer(axum::middleware::from_fn(move |req: axum::extract::Request, next: axum::middleware::Next| {
            record.lock().unwrap().push(req.uri().path().to_owned());
            next.run(req)
        }));
    (app, seen)
}

#[tokio::test]
async fn without_writes_nothing_that_could_act_is_sent() {
    let (app, seen) = recorder();
    let findings = check(&serve(app).await, None, Writes::Skip).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|p| p == "/v1/capabilities/calendar"), "{seen:?}");
    for write in ["/v1/capabilities/request", "/v1/events"] {
        assert!(!seen.iter().any(|p| p == write), "sent {write}: {seen:?}");
    }
}

#[tokio::test]
async fn with_writes_the_request_and_events_are_sent() {
    let (app, seen) = recorder();
    let findings = check(&serve(app).await, None, Writes::Send).await;
    assert_eq!(failed(&findings), Vec::<String>::new());
    let seen = seen.lock().unwrap().clone();
    for write in ["/v1/capabilities/request", "/v1/events"] {
        assert!(seen.iter().any(|p| p == write), "didn't send {write}: {seen:?}");
    }
}

/// The checker given `manifests` on its standard input: whether it passed,
/// and what it said.
fn agree(manifests: &Value) -> (bool, String) {
    use std::{io::Write, process::Stdio};
    let mut checker = std::process::Command::new(env!("CARGO_BIN_EXE_palantarr-conformance"))
        .args(["--manifests", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    checker.stdin.take().unwrap().write_all(manifests.to_string().as_bytes()).unwrap();
    let out = checker.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn plugins_declaring_a_field_two_ways_in_one_media_type_fail() {
    let declaring = |id: &str, kind: &str, label: &str| {
        json!({"api_version": "v1", "id": id, "name": id, "version": "1", "media_types": [
            {"id": "thing", "name": "Things", "fields": [{"id": "score", "label": label, "kind": kind}]}
        ]})
    };
    let (ok, said) = agree(&json!([declaring("one", "rating", "Score"), declaring("two", "rating", "Score")]));
    assert!(ok && said.starts_with("ok   fields-agree"), "{said}");
    let (ok, said) = agree(&json!([declaring("one", "rating", "Score"), declaring("two", "number", "Stars")]));
    assert!(!ok);
    assert_eq!(
        said,
        "FAIL fields-agree: thing score kind: number (two) or rating (one)\n\
         FAIL fields-agree: thing score label: \"Score\" (one) or \"Stars\" (two)\n\
         ok   libraries-browsed\n\
         ok   files-rated\n\
         ok   requests-described\n\
         ok   fills-placed\n"
    );
}

/// A plugin offering `capability` for zines browsed by `by`.
fn of_zines(id: &str, capability: &str, by: Option<&str>) -> palantarr_sdk::Manifest {
    use palantarr_sdk::{Field, FieldKind, Manifest, MediaType, OfferedCapability};
    let zine = MediaType::new("zine", "Zines").field(Field::new("mood", "Mood", FieldKind::Enum));
    Manifest {
        media_types: vec![MediaType { browse_by: by.map(str::to_owned), ..zine }],
        offers: vec![OfferedCapability::new(capability)],
        ..Manifest::new(id, id, "0")
    }
}

#[test]
fn a_library_names_the_field_its_browsed_by() {
    let named = of_zines("shelf", "library", Some("mood"));
    let catalogue = of_zines("catalogue", "search", None);
    let said = palantarr_conformance::libraries_browsed(&[named.clone(), catalogue]);
    assert_eq!(palantarr_conformance::report(&said), "ok   libraries-browsed\n");
    let said = palantarr_conformance::libraries_browsed(&[named, of_zines("bare", "library", None)]);
    let report = palantarr_conformance::report(&said);
    assert_eq!(report, "FAIL libraries-browsed: bare: media type \"zine\" names no browse_by\n");
}

#[test]
fn a_plugin_taking_requests_says_what_each_title_is() {
    use palantarr_sdk::OfferedCapability;
    let mut shelf = of_zines("shelf", "request", None);
    let said = |m: &palantarr_sdk::Manifest| {
        palantarr_conformance::report(&palantarr_conformance::requests_described(std::slice::from_ref(m)))
    };
    assert_eq!(
        said(&shelf),
        "FAIL requests-described: shelf: offers request without lookup, so a limit can refuse what it shows\n"
    );
    shelf.offers.push(OfferedCapability::new("lookup"));
    assert_eq!(said(&shelf), "ok   requests-described\n");
}

#[test]
fn a_library_giving_files_says_what_each_title_is() {
    use palantarr_sdk::OfferedCapability;
    let mut shelf = of_zines("shelf", "library", Some("mood"));
    let said = |m: &palantarr_sdk::Manifest| {
        palantarr_conformance::report(&palantarr_conformance::files_rated(std::slice::from_ref(m)))
    };
    assert_eq!(said(&shelf), "ok   files-rated\n", "one with no files to give");
    shelf.offers.push(OfferedCapability::new("assets"));
    assert_eq!(said(&shelf), "FAIL files-rated: shelf: offers assets without lookup, so no rating holds on them\n");
    shelf.offers.push(OfferedCapability::new("lookup"));
    assert_eq!(said(&shelf), "ok   files-rated\n");
}
