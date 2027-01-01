//! What a large library costs the server's memory, through a real server: a
//! generated library of twenty thousand titles, several users and a policy,
//! with every byte the process holds counted (the plugins here answer from
//! what they made before, so what's counted is the server's).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing,
};
use futures::future::join_all;
use palantarr_sdk::testing::memory::Counting;
use serde::Deserialize;
use serde_json::{Value, json};

#[global_allocator]
static COUNTING: Counting = Counting;

const MIB: usize = 1 << 20;
const TITLES: usize = 20_000;
/// The users asking at once: a family's.
const FAMILY: [&str; 8] = ["ada", "bob", "cleo", "dov", "eda", "finn", "gus", "kid"];
/// The oldest `kid`'s titles are for.
const KIDS_AGE: u64 = 12;

/// The most a title kept may take, over the whole library.
const HELD_PER_TITLE: usize = 1_300;
/// What another user's asking may leave held, a library kept already.
const PER_USER: usize = MIB;
/// The most eight pages at once may take while they're worked out.
const EIGHT_PAGES: usize = 48 * MIB;
/// The most a policy may be sent in one call.
const POLICY_CALL: usize = 2 * MIB;

fn min_age(i: usize) -> u64 {
    [3, 7, 12, 16, 18][i % 5]
}

/// The `i`th made-up title, with what a manager says of one.
fn title(i: usize) -> Value {
    let path = format!("Shelf {:02}/Clockwork Orchard {i:05} (Remaster).bin", i % 40);
    json!({
        "id": format!("orchard-{i:05}"), "media_type": "gizmo",
        "title": format!("Clockwork Orchard {i:05}"),
        "subtitle": format!("SHELF {:02} · {}", i % 40, 1980 + i % 45),
        "overview": format!("Number {i} of a made-up series, in which the {i}th tree is wound by hand each spring, \
            and somebody has to remember where the key was left the year before."),
        "image": format!("plugin-image:Shelf {:02}/art/Clockwork Orchard {i:05}.png", i % 40),
        "available": !i.is_multiple_of(3),
        "fields": {
            "year": 1980 + i % 45, "genre": [format!("Genre {}", i % 12), format!("Genre {}", i % 7)],
            "shelf": format!("s{:02}", i % 40), "status": "available", "rating": (i % 100) as f64 / 10.0,
            "digest": format!("{:040x}", i * 2_654_435_761), "file_path": path, "size_bytes": 40_000 + i,
        },
        "content_rating": { "min_age": min_age(i), "label": format!("{}+", min_age(i)) },
        "external_ids": { "gizmoref": i.to_string(), "orchardref": format!("t{i:07}") },
        "aliases": [{ "title": format!("Orchard Mécanique {i:05}"), "lang": "fr" }],
        "files": [{ "name": path, "size_bytes": 40_000 + i, "release": {
            "name": format!("Clockwork.Orchard.{i:05}.Remaster"), "imported_at": "2026-01-02T03:04:05Z" } }],
        "asset_types": ["application/x-gizmo"],
    })
}

/// A library as sent: `bobs`, the 8th title is called something else.
fn library(bobs: bool) -> Bytes {
    let mut out = b"[".to_vec();
    for i in 0..TITLES {
        let mut t = title(i);
        if bobs && i == 7 {
            t["title"] = "Bob's Own".into();
        }
        if i > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, &t).unwrap();
    }
    out.push(b']');
    out.into()
}

/// How often the library was asked for, and sent whole.
#[derive(Clone, Default)]
struct Asked {
    calls: Arc<AtomicUsize>,
    whole: Arc<AtomicUsize>,
}

/// The library's plugin: bob's isn't everyone's.
fn orchard(asked: Asked) -> Router {
    static ALL: OnceLock<[Bytes; 2]> = OnceLock::new();
    let bodies = ALL.get_or_init(|| [library(false), library(true)]);
    let manifest = json!({
        "id": "orchard", "name": "Orchard", "version": "0", "api_version": "v1",
        "media_types": [{ "id": "gizmo", "name": "Gizmos", "fields": [
            { "id": "genre", "label": "Genre", "kind": "tags", "filter": true },
            { "id": "shelf", "label": "Shelf", "kind": "enum", "filter": true },
        ] }],
        "offers": [{ "capability": "library" }],
    });
    let answer = async move |h: HeaderMap| -> Response {
        asked.calls.fetch_add(1, Ordering::SeqCst);
        let bobs = h.get("x-palantarr-user").is_some_and(|u| u.as_bytes().starts_with(b"bob"));
        let tag = if bobs { "\"bobs\"" } else { "\"everyones\"" };
        if h.get(header::IF_NONE_MATCH).is_some_and(|kept| kept == tag) {
            return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
        }
        asked.whole.fetch_add(1, Ordering::SeqCst);
        let body = bodies[usize::from(bobs)].clone();
        let pieces = (0..body.len())
            .step_by(64 << 10)
            .map(move |at| Ok::<_, std::io::Error>(body.slice(at..body.len().min(at + (64 << 10)))));
        ([(header::ETAG, tag)], Body::from_stream(futures::stream::iter(pieces))).into_response()
    };
    Router::new()
        .route("/v1/manifest", routing::get(async move || Json(manifest)))
        .route("/v1/capabilities/library", routing::post(answer))
}

/// A policy keeping `kid` to what's for [`KIDS_AGE`]; `most`, the longest
/// call it had.
fn gate(most: Arc<AtomicUsize>) -> Router {
    #[derive(Deserialize)]
    struct Rated {
        min_age: u64,
    }
    #[derive(Deserialize)]
    struct Gizmo {
        content_rating: Rated,
    }
    #[derive(Deserialize)]
    struct Who {
        id: String,
    }
    #[derive(Deserialize)]
    struct Query {
        user: Who,
        items: Vec<Gizmo>,
    }
    let manifest = json!({ "id": "gate", "name": "Gate", "version": "0", "api_version": "v1", "media_types": [],
                           "offers": [{ "capability": "policy" }] });
    let answer = async move |body: Bytes| {
        most.fetch_max(body.len(), Ordering::SeqCst);
        let q: Query = serde_json::from_slice(&body).unwrap();
        let grown = !q.user.id.starts_with("kid");
        let allowed: Vec<bool> = q.items.iter().map(|i| grown || i.content_rating.min_age <= KIDS_AGE).collect();
        Json(json!({ "allowed": allowed }))
    };
    Router::new()
        .route("/v1/manifest", routing::get(async move || Json(manifest)))
        .route("/v1/capabilities/policy", routing::post(answer).layer(axum::extract::DefaultBodyLimit::disable()))
}

async fn page(s: &common::Server, user: &str, query: &str) -> Value {
    let r = reqwest::Client::new()
        .get(format!("{}/api/v1/library/page?{query}", s.ui))
        .header("X-Auth-Request-Email", format!("{user}@example.com"))
        .send()
        .await
        .unwrap();
    r.json().await.unwrap()
}

/// What `user` is to see, page by page: right whoever asked before.
async fn right_for(s: &common::Server, user: &str) {
    let shown = |i: &usize| user != "kid" || min_age(*i) <= KIDS_AGE;
    let all: Vec<usize> = (0..TITLES).filter(shown).collect();
    let first = page(s, user, "limit=8&offset=0").await;
    assert_eq!(first["failures"], json!([]), "{user}");
    assert_eq!(first["total"], all.len(), "{user}");
    let named = |i: usize| if user == "bob" && i == 7 { "Bob's Own".into() } else { title(i)["title"].clone() };
    if user == "bob" {
        assert_eq!(first["rows"][0]["title"], "Bob's Own");
    } else {
        let titles: Vec<Value> = first["rows"].as_array().unwrap().iter().map(|r| r["title"].clone()).collect();
        assert_eq!(titles, all[..8].iter().map(|i| named(*i)).collect::<Vec<_>>(), "{user}");
    }

    // The very item, as its plugin sent it.
    let whole = page(s, user, "key=orchard:gizmo:orchard-00010").await;
    let mut row = whole["rows"][0].clone();
    assert_eq!(row.as_object_mut().unwrap().remove("plugin"), Some("orchard".into()));
    row["image"] = title(10)["image"].clone();
    row.as_object_mut().unwrap().remove("artwork"); // the server's own
    assert_eq!(row, title(10), "{user}");

    let shelf = page(s, user, "filter.shelf=S07&sort=year&dir=desc&limit=500").await;
    let on: Vec<usize> = all.iter().copied().filter(|i| i % 40 == 7).collect();
    assert_eq!(shelf["total"], on.len(), "{user}");
    assert_eq!(shelf["facets"]["fields"]["shelf"]["s10"], all.iter().filter(|i| *i % 40 == 10).count(), "{user}");
    let years: Vec<i64> =
        shelf["rows"].as_array().unwrap().iter().map(|r| r["fields"]["year"].as_i64().unwrap()).collect();
    assert!(years.is_sorted_by(|a, b| a >= b), "{user}: {years:?}");
    let found = page(s, user, "q=m%C3%89canique%2000012").await;
    assert_eq!(found["total"], usize::from(shown(&12)), "{user}: by another name, in any case");
}

fn mib(n: usize) -> f64 {
    n as f64 / MIB as f64
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_library_is_held_once_whoever_asks() {
    let s = common::Server::start(None, true).await;
    let (asked, most_policed) = (Asked::default(), Arc::<AtomicUsize>::default());
    let (plugin, policy) =
        (common::spawn(orchard(asked.clone())).await, common::spawn(gate(most_policed.clone())).await);
    assert!(s.register_url(&plugin, None).await.status().is_success());
    assert!(s.register_url(&policy, None).await.status().is_success());

    // The family, all at once, nothing kept yet.
    let before = Counting::from_here();
    let firsts = join_all(FAMILY.iter().map(|u| page(&s, u, "limit=1"))).await;
    assert!(firsts.iter().all(|p| p["failures"] == json!([])), "{firsts:?}");
    let (kept, reading) = (Counting::held().saturating_sub(before), Counting::most() - before);
    eprintln!(
        "{TITLES} titles, first asked by {} at once: {:.1} MiB kept, {:.1} at most",
        FAMILY.len(),
        mib(kept),
        mib(reading)
    );

    for user in FAMILY {
        right_for(&s, user).await;
    }
    let settled = Counting::held().saturating_sub(before);

    let before_pages = Counting::from_here();
    let asks: Vec<String> = (0..8).map(|n| format!("limit=100&offset={}", n * 100)).collect();
    join_all(asks.iter().map(|q| page(&s, "ada", q))).await;
    let pages = Counting::most() - before_pages;
    eprintln!("eight pages at once: {:.1} MiB at most; {:.1} kept after", mib(pages), mib(settled));
    eprintln!(
        "a policy's longest call: {:.2} MiB; the library sent whole {} times",
        mib(most_policed.load(Ordering::SeqCst)),
        asked.whole.load(Ordering::SeqCst)
    );

    let ceiling = TITLES * HELD_PER_TITLE + FAMILY.len() * PER_USER;
    assert!(settled < ceiling, "{:.1} MiB kept of {TITLES} titles for {} users", mib(settled), FAMILY.len());
    assert!(reading < 2 * ceiling, "{:.1} MiB while it's first read", mib(reading));
    assert!(pages < EIGHT_PAGES, "{:.1} MiB for eight pages at once", mib(pages));
    let policed = most_policed.load(Ordering::SeqCst);
    assert!(policed <= POLICY_CALL, "{:.1} MiB in one call to a policy", mib(policed));
}
