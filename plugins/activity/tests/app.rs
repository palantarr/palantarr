//! The plugin's routes and Home widgets, called as the server calls them:
//! over HTTP, for a signed-in user (or none), with what they may do, and
//! the plugins it asks answering through the broker as each test says.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use chrono::{Duration, Utc};
use palantarr_plugin_activity::Activity;
use palantarr_sdk::{
    BrokerRequest, BrokerResponse, GRANT_HEADER, KEY_HEADER, USER_HEADER, USER_PERMISSIONS_HEADER, http,
    runtime::Served, testing::FakeServer,
};
use serde_json::{Value, json};

/// Who a call is for: a user and what they may do; `None`, no one.
type Who<'a> = Option<(&'a str, &'a str)>;

const ADMIN: Who = Some(("ada", "browse,manage_plugins"));
const APPROVER: Who = Some(("al", "browse,approve_requests"));
const VIEWER: Who = Some(("vi", "browse"));

/// The plugin, served and registered with a server whose broker answers each
/// capability as `answers` says (`Err`: the server failing), keeping what it
/// was asked.
struct Stack {
    server: FakeServer,
    plugin: String,
    asked: Arc<Mutex<Vec<BrokerRequest>>>,
    _served: Served,
}

async fn stack(answers: impl Fn(&str) -> Result<Value, String> + Send + Sync + 'static) -> Stack {
    let server = FakeServer::start().await;
    let asked: Arc<Mutex<Vec<BrokerRequest>>> = Arc::default();
    let kept = asked.clone();
    server.answer_broker(move |req| {
        kept.lock().unwrap().push(req.clone());
        answers(&req.capability).map(|v| serde_json::from_value::<BrokerResponse>(v).unwrap())
    });
    let bound = palantarr_sdk::runtime::bind().await.unwrap();
    let plugin = bound.url.clone();
    let served = bound.serve(Activity::default(), server.url(), None);
    served.host.register().await.unwrap();
    Stack { server, plugin, asked, _served: served }
}

impl Stack {
    /// Calls `method path` (`/v1/{path}`, with its query) as `who`: its
    /// status and JSON.
    async fn call(&self, method: &str, path: &str, who: Who<'_>, body: Option<Value>) -> (u16, Value) {
        let url = format!("{}/v1/{path}", self.plugin);
        let client = http::Client::new();
        let mut req = if method == "POST" { client.post(url) } else { client.get(url) };
        req = req.header(KEY_HEADER, "fake-key");
        if let Some((user, permissions)) = who {
            req = req.header(USER_HEADER, user).header(USER_PERMISSIONS_HEADER, permissions).header(GRANT_HEADER, "g");
        }
        if let Some(b) = body {
            req = req.json(&b).unwrap();
        }
        let r = req.send().await.unwrap();
        (r.status(), r.json().unwrap_or(Value::Null))
    }

    /// Its image `reference` (`/v1/images/{reference}`), as the server reads it.
    async fn image(&self, reference: &str) -> http::Response {
        let path = http::image_path("x", reference);
        let path = path.strip_prefix("/api/v1/plugins/x/").unwrap();
        http::Client::new()
            .get(format!("{}/v1/{path}", self.plugin))
            .header(KEY_HEADER, "fake-key")
            .send()
            .await
            .unwrap()
    }

    /// The last thing the broker was asked.
    fn last_asked(&self) -> BrokerRequest {
        self.asked.lock().unwrap().last().cloned().unwrap()
    }
}

/// Every capability answered by one plugin with `payload`.
fn one(plugin: &str, payload: &Value) -> Result<Value, String> {
    Ok(json!({ "answers": [{ "plugin": plugin, "payload": payload }], "failures": [] }))
}

fn answers(capability: &str) -> Result<Value, String> {
    let watched = (Utc::now() - Duration::days(60)).to_rfc3339();
    match capability {
        "queue" => Ok(json!({
            "answers": [{ "plugin": "client", "payload": { "items": [
                { "id": "q1", "title": "Dune", "media_type": "movie", "status": "downloading", "progress": 64.4 },
                { "id": "q2", "title": "Shogun", "media_type": "series", "status": "failed", "progress": 10.0 },
            ]}}],
            "failures": [{ "plugin": "other", "error": "timeout" }],
        })),
        "history" => Ok(json!({
            "answers": [
                { "plugin": "films", "payload": { "items": [
                    { "id": "h1", "title": "Dune", "media_type": "movie", "event_type": "imported", "at": Utc::now() },
                ]}},
                { "plugin": "shows", "payload": { "items": [
                    { "id": "h2", "title": "Shogun", "media_type": "series", "event_type": "grabbed", "at": Utc::now() },
                ]}},
            ],
            "failures": [],
        })),
        "discover" => one(
            "films",
            &json!({ "lists": [
                { "id": "trending", "label": "Trending", "items": [
                    { "id": "d1", "media_type": "movie", "title": "Dune", "year": 2021 },
                    { "id": "d2", "media_type": "movie", "title": "Arrival", "subtitle": "Villeneuve" },
                ]},
                { "id": "popular", "label": "Popular", "items": [
                    { "id": "d3", "media_type": "movie", "title": "Heat" },
                ]},
            ]}),
        ),
        "discover.personal" => Ok(json!({ "answers": [], "failures": [] })),
        "progress" => one(
            "player",
            &json!({ "items": [
                { "item_id": "m1", "media_type": "movie", "title": "Old Film", "finished": true, "count": 1,
                  "last_at": watched, "size_bytes": 20_000_000_000u64 },
            ]}),
        ),
        "download.remove" => one("client", &json!({ "removed": true })),
        _ => Ok(json!({ "answers": [], "failures": [] })),
    }
}

#[tokio::test]
async fn the_queue_is_merged_problems_first_for_those_who_may_browse() {
    let s = stack(answers).await;
    assert_eq!(s.call("GET", "app/queue", None, None).await.0, 403);

    let (status, got) = s.call("GET", "app/queue", VIEWER, None).await;
    assert_eq!(status, 200, "{got}");
    let ids: Vec<&str> = got["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["q2", "q1"]);
    assert_eq!(got["failures"][0]["plugin"], "other");
    assert_eq!(got["can_remove"], false);
    assert_eq!(s.last_asked().payload, json!({}));

    // Who may remove is told so; a media type is asked of its own plugins.
    let (_, got) = s.call("GET", "app/queue?media_type=series", APPROVER, None).await;
    assert_eq!(got["can_remove"], true);
    assert_eq!(got["items"].as_array().unwrap().len(), 1);
    let asked = s.last_asked();
    assert_eq!((asked.capability.as_str(), asked.media_type.as_deref()), ("queue", Some("series")));
    assert_eq!(asked.payload, json!({ "media_type": "series" }));
    assert_eq!(s.call("GET", "app/queue", ADMIN, None).await.1["can_remove"], true);
}

#[tokio::test]
async fn a_download_is_removed_only_by_who_may_and_only_when_named() {
    let s = stack(answers).await;
    let remove = json!({ "plugin": "client", "id": "q1", "delete_files": true, "media_type": "movie", "tag": "films" });
    assert_eq!(s.call("POST", "app/queue/remove", VIEWER, Some(remove.clone())).await.0, 403);
    assert_eq!(s.call("POST", "app/queue/remove", None, Some(remove.clone())).await.0, 403);
    for bad in [None, Some(json!({ "delete_files": true })), Some(json!({ "id": "  " }))] {
        assert_eq!(s.call("POST", "app/queue/remove", APPROVER, bad.clone()).await.0, 422, "{bad:?}");
    }

    let (status, got) = s.call("POST", "app/queue/remove", APPROVER, Some(remove)).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["removed"], "q1");
    assert_eq!(got["answers"][0]["plugin"], "client");
    let asked = s.last_asked();
    assert_eq!(asked.capability, "download.remove");
    assert_eq!(asked.plugin.as_deref(), Some("client"), "another client's word for it is nothing");
    assert_eq!((asked.media_type.as_deref(), asked.tag.as_deref()), (Some("movie"), Some("films")));
    assert_eq!(asked.payload, json!({ "id": "q1", "delete_files": true }));
}

#[tokio::test]
async fn a_removal_nobody_answers_says_who_failed_or_that_none_could() {
    let nobody = stack(|_| Ok(json!({ "answers": [], "failures": [] }))).await;
    let (status, why) = nobody.call("POST", "app/queue/remove", ADMIN, Some(json!({ "id": "q1" }))).await;
    assert_eq!(status, 502);
    assert!(why.to_string().contains("no plugin here can remove it"), "{why}");

    let failing =
        stack(|_| Ok(json!({ "answers": [], "failures": [{ "plugin": "client", "error": "locked" }] }))).await;
    let (status, why) = failing.call("POST", "app/queue/remove", ADMIN, Some(json!({ "id": "q1" }))).await;
    assert_eq!(status, 502);
    assert!(why.to_string().contains("client: locked"), "{why}");

    let down = stack(|_| Err("the broker is down".into())).await;
    assert_eq!(down.call("POST", "app/queue/remove", ADMIN, Some(json!({ "id": "q1" }))).await.0, 502);
    assert_eq!(down.call("GET", "app/queue", VIEWER, None).await.0, 502);
}

#[tokio::test]
async fn history_passes_its_filters_on_and_keeps_to_the_plugin_asked_for() {
    let s = stack(answers).await;
    assert_eq!(s.call("GET", "app/history", None, None).await.0, 403);

    let (status, got) = s.call("GET", "app/history", VIEWER, None).await;
    assert_eq!(status, 200);
    assert_eq!(got["items"].as_array().unwrap().len(), 2);
    assert_eq!(s.last_asked().payload, json!({}));

    let path = "app/history?event_type=grabbed&media_type=series&limit=5&offset=10&plugin=shows";
    let (_, got) = s.call("GET", path, VIEWER, None).await;
    let ids: Vec<&str> = got["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["h2"]);
    let asked = s.last_asked();
    assert_eq!(asked.media_type.as_deref(), Some("series"));
    assert_eq!(asked.payload, json!({ "event_type": "grabbed", "media_type": "series", "limit": 5, "offset": 10 }));

    // What isn't a number isn't passed on.
    s.call("GET", "app/history?limit=many&offset=", VIEWER, None).await;
    assert_eq!(s.last_asked().payload, json!({}));
}

#[tokio::test]
async fn discover_passes_its_filters_on_and_says_who_administers() {
    let s = stack(answers).await;
    assert_eq!(s.call("GET", "app/discover", None, None).await.0, 403);

    let (status, got) = s.call("GET", "app/discover?list=popular&media_type=movie&limit=3", VIEWER, None).await;
    assert_eq!(status, 200);
    assert_eq!(got["lists"].as_array().unwrap().len(), 1);
    assert_eq!(got["lists"][0]["id"], "popular");
    assert_eq!(got["is_admin"], false);
    assert_eq!(s.last_asked().payload, json!({ "list": "popular", "media_type": "movie", "limit": 3 }));

    let (_, got) = s.call("GET", "app/discover", ADMIN, None).await;
    assert_eq!(got["is_admin"], true);
    assert_eq!(got["lists"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn discover_leaves_out_what_the_policies_hide_from_the_caller_cached_or_not() {
    let s = stack(|capability| match capability {
        "discover" => one(
            "films",
            &json!({ "lists": [
                { "id": "trending", "label": "Trending", "items": [
                    { "id": "d1", "media_type": "movie", "title": "Dune", "content_rating": { "min_age": 13 } },
                    { "id": "d2", "media_type": "movie", "title": "Alien", "content_rating": { "min_age": 17 } },
                ]},
                { "id": "popular", "label": "Popular", "items": [
                    { "id": "d2", "media_type": "movie", "title": "Alien", "content_rating": { "min_age": 17 } },
                ]},
            ]}),
        ),
        other => answers(other),
    })
    .await;
    let shown = async || {
        let (_, got) = s.call("GET", "app/discover", VIEWER, None).await;
        let lists = got["lists"].as_array().unwrap().clone();
        let titles = lists.iter().flat_map(|l| l["items"].as_array().unwrap().clone());
        titles.map(|i| i["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(shown().await, ["Dune", "Alien", "Alien"]);
    s.server.limit(|i| i.plugin == "films" && i.min_age().is_some_and(|a| a <= 13));
    assert_eq!(shown().await, ["Dune"], "from the cache, by the limit as it is now");
    let (_, widget) = s.call("GET", "fills/discover-list", VIEWER, None).await;
    assert_eq!(widget["items"].as_array().unwrap().len(), 1, "{widget}");
    assert_eq!(widget["items"][0]["title"], "Dune");
}

#[tokio::test]
async fn a_discovered_cover_is_one_of_its_own_images_streamed_from_the_plugin_that_listed_it() {
    // A screen in a frame shows only its own plugin's images: each title's
    // cover is handed out as activity's, and read from the plugin that
    // listed it, through the server, as activity's need of discover allows.
    let s = stack(|capability| match capability {
        "discover" => one(
            "films",
            &json!({ "lists": [{ "id": "trending", "label": "Trending", "items": [
                { "id": "d1", "media_type": "movie", "title": "Dune", "image": "plugin-image:poster/d 1.jpg" },
                { "id": "d2", "media_type": "movie", "title": "Arrival", "image": "https://img.example/2.jpg" },
            ]}]}),
        ),
        other => answers(other),
    })
    .await;
    let cover = "relay/discover/movie/films/poster/d 1.jpg";
    let mut image = palantarr_sdk::runtime::ImageResponse::new("image/jpeg", b"jpeg bytes".to_vec());
    image.cache_control = Some("public, max-age=86400".into());
    image.etag = Some("\"v1\"".into());
    s.server.serve_image("films", "poster/d 1.jpg", image);

    let (_, got) = s.call("GET", "app/discover", VIEWER, None).await;
    let items = &got["lists"][0]["items"];
    assert_eq!(items[0]["image"], "/api/v1/plugins/activity/images/relay/discover/movie/films/poster/d%201.jpg");
    assert_eq!(items[1]["image"], "https://img.example/2.jpg", "a URL is the browser's to load");

    let served = s.image(cover).await;
    assert_eq!(served.status(), 200);
    assert_eq!(served.header("content-type"), Some("image/jpeg"));
    assert_eq!(served.header("cache-control"), Some("public, max-age=86400"), "the source's caching, passed on");
    assert_eq!(served.header("etag"), Some("\"v1\""));
    assert_eq!(served.bytes(), b"jpeg bytes");
    let (plugin, reference, query) = s.server.image_reads().pop().unwrap();
    assert_eq!((plugin.as_str(), reference.as_str()), ("films", "poster/d 1.jpg"));
    assert_eq!(query.get("capability").map(String::as_str), Some("discover"));
    assert_eq!(query.get("media_type").map(String::as_str), Some("movie"));

    // Only what it relays: no other capability's images, nor one the source hasn't.
    assert_eq!(s.image("relay/queue/-/client/a").await.status(), 404);
    assert_eq!(s.server.image_reads().len(), 1, "never asked");
    assert_eq!(s.image("relay/discover/movie/films/poster/gone.jpg").await.status(), 404);
}

#[tokio::test]
async fn discover_caches_each_users_lists_until_refreshed() {
    // Each discover call is answered with a different title: what a user is
    // shown depends on who asks (their lists, their age limits).
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let s = stack(move |capability| {
        if capability != "discover" {
            return answers(capability);
        }
        let n = counted.fetch_add(1, Ordering::SeqCst);
        one(
            "films",
            &json!({ "lists": [
                { "id": "trending", "label": "Trending", "items": [
                    { "id": format!("d{n}"), "media_type": "movie", "title": format!("Answer {n}") },
                ]},
            ]}),
        )
    })
    .await;
    let title = |got: &Value| got["lists"][0]["items"][0]["title"].as_str().unwrap().to_owned();

    let (status, viewer) = s.call("GET", "app/discover", VIEWER, None).await;
    assert_eq!(status, 200);
    assert_eq!((viewer["cached"].clone(), title(&viewer)), (json!(false), "Answer 0".to_owned()));

    // Another user is asked for afresh, never served the first one's lists.
    let (status, admin) = s.call("GET", "app/discover", ADMIN, None).await;
    assert_eq!(status, 200);
    assert_eq!((admin["cached"].clone(), title(&admin)), (json!(false), "Answer 1".to_owned()));
    assert_eq!(admin["is_admin"], true);

    // The same user again, the same parameters: their own lists, from the cache.
    let (_, again) = s.call("GET", "app/discover", VIEWER, None).await;
    assert_eq!((again["cached"].clone(), title(&again)), (json!(true), "Answer 0".to_owned()));
    assert_eq!(again["is_admin"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Refresh asks again.
    let (_, refreshed) = s.call("GET", "app/discover?refresh=1", VIEWER, None).await;
    assert_eq!((refreshed["cached"].clone(), title(&refreshed)), (json!(false), "Answer 2".to_owned()));
}

#[tokio::test]
async fn the_callers_own_lists_are_merged_in_and_why_they_arent_said_beside_the_rest() {
    let list = |title: &str| {
        json!({ "lists": [{ "id": "recommended", "label": "Recommended", "items": [
            { "id": title, "media_type": "movie", "title": title },
        ]}]})
    };
    let unset = json!([{ "plugin": "unset", "error": "not set up" }]);
    let s = stack(move |capability| match capability {
        "discover" => Ok(json!({ "answers": [{ "plugin": "films", "payload": list("Heat") }], "failures": unset })),
        "discover.personal" => {
            Ok(json!({ "answers": [{ "plugin": "server", "payload": list("Arrival") }], "failures": unset }))
        }
        other => answers(other),
    })
    .await;
    let (_, got) = s.call("GET", "app/discover?media_type=movie", VIEWER, None).await;
    let titles: Vec<&str> =
        got["lists"][0]["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Heat", "Arrival"]);
    assert_eq!(got["failures"].as_array().unwrap().len(), 1, "said once: {got}");
    let asked = s.last_asked();
    assert_eq!((asked.capability.as_str(), asked.media_type.as_deref()), ("discover.personal", Some("movie")));
    assert_eq!(asked.payload, json!({ "media_type": "movie" }));

    // Not approved for them, say: the rest still shows, and why is said.
    let refused = stack(|capability| match capability {
        "discover.personal" => Err("not approved".into()),
        other => answers(other),
    })
    .await;
    let (status, got) = refused.call("GET", "app/discover", VIEWER, None).await;
    assert_eq!((status, got["lists"].as_array().unwrap().len()), (200, 2), "{got}");
    assert!(got["failures"].to_string().contains("your own lists"), "{got}");
}

#[tokio::test]
async fn an_admin_saves_retention_rules_that_hold_and_reads_them_back() {
    let s = stack(answers).await;
    for (method, path) in [("GET", "app/retention/rules"), ("POST", "app/retention/rules")] {
        assert_eq!(s.call(method, path, VIEWER, Some(json!({ "rules": [] }))).await.0, 403, "{method}");
    }
    let (status, got) = s.call("GET", "app/retention/rules", ADMIN, None).await;
    assert_eq!((status, got), (200, json!({ "rules": [] })));

    let rule = json!({ "id": "old", "name": "Watched a month ago", "min_days_since_watched": 30 });
    // The screen saves with POST, the one write the server passes on.
    let (status, saved) = s.call("POST", "app/retention/rules", ADMIN, Some(json!({ "rules": [rule] }))).await;
    assert_eq!(status, 200, "{saved}");
    let (_, got) = s.call("GET", "app/retention/rules", ADMIN, None).await;
    assert_eq!(got["rules"][0]["id"], "old");
    // Armed only when said: a rule is a dry run by default.
    assert_eq!(got["rules"][0]["dry_run"], true);

    for bad in [
        None,
        Some(json!({ "rules": "all" })),
        Some(json!({ "rules": [{ "id": "", "name": "x", "require_watched": true }] })),
        Some(json!({ "rules": [{ "id": "x", "name": "no condition" }] })),
    ] {
        assert_eq!(s.call("POST", "app/retention/rules", ADMIN, bad.clone()).await.0, 422, "{bad:?}");
    }
    let (_, got) = s.call("GET", "app/retention/rules", ADMIN, None).await;
    assert_eq!(got["rules"].as_array().unwrap().len(), 1, "a refused save keeps what was saved");

    s.server.fail_store(Some("down"));
    assert_eq!(s.call("GET", "app/retention/rules", ADMIN, None).await.0, 502);
}

#[tokio::test]
async fn a_preview_shows_what_rules_would_remove_without_removing_it() {
    let s = stack(answers).await;
    assert_eq!(s.call("POST", "app/retention/preview", VIEWER, None).await.0, 403);

    // No rules given, none saved: nothing would go.
    let (status, got) = s.call("POST", "app/retention/preview", ADMIN, None).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!((got["candidates"].clone(), got["watched_count"].clone()), (json!([]), json!(1)));

    let rules =
        json!({ "rules": [{ "id": "big", "name": "Big and watched", "require_watched": true, "min_size_gb": 10 }] });
    let (_, got) = s.call("POST", "app/retention/preview", ADMIN, Some(rules.clone())).await;
    assert_eq!(got["candidates"][0]["item_id"], "m1");
    assert_eq!(got["candidates"][0]["rule_id"], "big");
    assert!(s.asked.lock().unwrap().iter().all(|a| a.capability != "media.remove"), "a preview removed something");

    // The saved rules, when none are given.
    s.call("POST", "app/retention/rules", ADMIN, Some(rules)).await;
    let (_, got) = s.call("POST", "app/retention/preview", ADMIN, Some(json!({}))).await;
    assert_eq!(got["candidates"].as_array().unwrap().len(), 1);

    let bad = json!({ "rules": [{ "id": "x", "name": "no condition" }] });
    assert_eq!(s.call("POST", "app/retention/preview", ADMIN, Some(bad)).await.0, 422);
}

#[tokio::test]
async fn retention_reads_only_titles_taken_up_unless_a_rule_goes_by_size_alone() {
    let s = stack(answers).await;
    let watched = json!({ "id": "w", "name": "Watched", "require_watched": true, "min_size_gb": 10 });
    let since = json!({ "id": "s", "name": "A month ago", "min_days_since_watched": 30 });
    let big = json!({ "id": "b", "name": "Big", "min_size_gb": 10 });
    let off = json!({ "id": "o", "name": "Big, off", "min_size_gb": 10, "enabled": false });
    let taken_up = json!({ "taken_up": true });
    for (rules, asked) in [(json!([watched, since, off]), taken_up), (json!([watched, big]), json!({}))] {
        let rules = json!({ "rules": rules });
        s.call("POST", "app/retention/preview", ADMIN, Some(rules.clone())).await;
        assert_eq!((s.last_asked().capability.as_str(), s.last_asked().payload), ("progress", asked.clone()));

        let (status, saved) = s.call("POST", "app/retention/rules", ADMIN, Some(rules)).await;
        assert_eq!(status, 200, "{saved}");
        s.asked.lock().unwrap().clear();
        Activity::default().run_retention_at(&s._served.host, Utc::now()).await.unwrap();
        let first = s.asked.lock().unwrap()[0].clone();
        assert_eq!((first.capability.as_str(), first.payload), ("progress", asked), "the job asks as its preview does");
    }
}

#[tokio::test]
async fn the_home_widgets_list_downloads_and_a_discovery_list() {
    let s = stack(answers).await;
    assert_eq!(s.call("GET", "fills/active-downloads", None, None).await.0, 403);
    assert_eq!(s.call("GET", "fills/nothing", VIEWER, None).await.0, 422);

    let (status, got) = s.call("GET", "fills/active-downloads", VIEWER, None).await;
    assert_eq!(status, 200, "{got}");
    assert_eq!(got["items"][0]["title"], "Shogun");
    assert_eq!(got["items"][1]["subtitle"], "downloading · 64% · client");
    assert_eq!(got["items"][1]["link"], "#view?plugin=activity&id=activity");

    // None listed, and one that didn't answer: said, not shown as none.
    let silent =
        stack(|_| Ok(json!({ "answers": [], "failures": [{ "plugin": "client", "error": "timeout" }] }))).await;
    let (status, why) = silent.call("GET", "fills/active-downloads", VIEWER, None).await;
    assert!(status == 502 && why.to_string().contains("client: timeout"), "{status} {why}");

    let (_, got) = s.call("GET", "fills/discover-list", VIEWER, None).await;
    let titles: Vec<&str> = got["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Dune", "Arrival"]);
    assert_eq!(got["items"][0]["subtitle"], "2021");
    assert_eq!(got["items"][1]["subtitle"], "Villeneuve");
    assert_eq!(s.last_asked().payload, json!({ "list": "trending", "limit": 8 }));

    let (_, got) = s.call("GET", "fills/discover-list?param.list=popular", VIEWER, None).await;
    assert_eq!(got["items"][0]["title"], "Heat");
}

#[tokio::test]
async fn a_route_it_doesnt_have_is_refused() {
    let s = stack(answers).await;
    let (status, why) = s.call("GET", "app/nowhere", ADMIN, None).await;
    assert_eq!(status, 422);
    assert!(why.to_string().contains("no GET nowhere"), "{why}");
}
