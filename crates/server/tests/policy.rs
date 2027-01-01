//! Policies through a real server: a fake plugin with rated, unrated and
//! adult items, and a fake policy that limits one user and fails for
//! another. Every merged view is filtered for the user; a policy that can't
//! answer hides everything (fail closed).

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Field, FillContext, FillData, Item, ItemRef, LibraryQuery, ListItem, Manifest,
    MediaType, NeededCapability, OfferedCapability, PolicyAnswer, PolicyQuery, RequestOutcome, RequestStatus,
    SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use serde_json::Value;

mod common;

fn item(id: &str, min_age: Option<u32>) -> Item {
    Item {
        id: id.into(),
        media_type: "thing".into(),
        title: id.into(),
        subtitle: None,
        overview: None,
        image: None,
        link: None,
        available: true,
        fields: [("genre".to_owned(), serde_json::json!([id]))].into(),
        content_rating: palantarr_sdk::ContentRating::of(min_age.map(|a| format!("{a}+")), min_age),
        ..Default::default()
    }
}

fn shelf() -> Vec<Item> {
    vec![item("everyone", Some(0)), item("teen", Some(13)), item("adult", Some(18)), item("unrated", None)]
}

/// Things, rated and not.
struct Shelf;

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "shelf".into(),
            name: "Shelf".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things").field(Field::genre()).browsed_by("genre")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::CALENDAR),
                OfferedCapability::new(service::REQUEST),
                OfferedCapability::new(service::LOOKUP),
            ],
            fills: vec![palantarr_sdk::integration::recent_fill("Added", 0)],
            ..Default::default()
        }
    }

    /// A line for each thing, and one about none of them.
    async fn fill(&self, _: &str, _: FillContext) -> Result<FillData, PluginError> {
        let line = |title: &str| ListItem { title: title.into(), ..Default::default() };
        let of = |i: Item| ListItem { item: Some(i.clone().into()), ..line(&i.id) };
        Ok(FillData::List { items: shelf().into_iter().map(of).chain([line("4 things")]).collect() })
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(shelf())
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(shelf().into_iter().find(|i| i.id == id))
    }

    /// Taken, saying whom for: none, asked by the server itself.
    async fn request(&self, _: ItemRef) -> Result<RequestOutcome, PluginError> {
        let whom = palantarr_sdk::runtime::caller().map(|c| c.user);
        Ok(RequestOutcome { status: RequestStatus::Requested, message: whom })
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(shelf().into_iter().map(|item| SearchResult { item, in_library: false }).collect())
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(shelf().into_iter().map(dated).collect())
    }
}

/// `i` as a calendar entry on 2026-01-01.
fn dated(i: Item) -> CalendarEntry {
    CalendarEntry {
        id: i.id,
        media_type: i.media_type,
        title: i.title,
        label: "Out".into(),
        at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        all_day: true,
        content_rating: i.content_rating,
        external_ids: i.external_ids,
        ..Default::default()
    }
}

/// One plugin's copy of one thing.
struct Holder(&'static str, Item);

#[async_trait]
impl Plugin for Holder {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: self.0.into(),
            name: self.0.into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::CALENDAR),
            ],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![self.1.clone()])
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(vec![SearchResult { item: self.1.clone(), in_library: false }])
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(vec![dated(self.1.clone())])
    }
}

/// Limits kid@example.com to 12 and hides their unrated items; limits
/// teen@example.com to under 18, unrated allowed; can't answer for
/// broken@example.com.
struct Gate;

#[async_trait]
impl Plugin for Gate {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "gate".into(),
            name: "Gate".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        match q.user.id.as_str() {
            "broken@example.com" => Err(PluginError::Upstream("limits unreadable".into())),
            "kid@example.com" => {
                Ok(PolicyAnswer { allowed: q.items.iter().map(|i| i.min_age().is_some_and(|a| a <= 12)).collect() })
            }
            "teen@example.com" => {
                Ok(PolicyAnswer { allowed: q.items.iter().map(|i| i.min_age().is_none_or(|a| a < 18)).collect() })
            }
            _ => Ok(PolicyAnswer { allowed: vec![true; q.items.len()] }),
        }
    }
}

async fn get(server: &common::Server, user: &str, path: &str) -> Value {
    reqwest::Client::new()
        .get(format!("{}{path}", server.ui))
        .header("X-Auth-Request-Email", user)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

fn ids(list: &Value, at: &str) -> Vec<String> {
    let mut v: Vec<String> =
        list[at].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_owned()).collect();
    v.sort();
    v
}

#[tokio::test]
async fn every_merged_view_is_filtered_for_the_user() {
    let server = common::Server::start(None, true).await;
    server.register(Shelf, None).await;
    server.register(Gate, None).await;

    let grown = "grown@example.com";
    assert_eq!(
        ids(&get(&server, grown, "/api/v1/library/page").await, "rows"),
        ["adult", "everyone", "teen", "unrated"]
    );

    let kid = "kid@example.com";
    let library = get(&server, kid, "/api/v1/library/page").await;
    assert_eq!(ids(&library, "rows"), ["everyone"]);
    assert_eq!(library["failures"], Value::Array(vec![]));
    assert_eq!(ids(&get(&server, kid, "/api/v1/search?q=a").await, "results"), ["everyone"]);
    assert_eq!(
        ids(&get(&server, kid, "/api/v1/calendar?start=2025-12-01&end=2026-02-01").await, "entries"),
        ["everyone"]
    );
    // Counts are of what they can see.
    let summary = get(&server, kid, "/api/v1/library/summary").await;
    assert_eq!(summary["counts"][0]["total"], 1);
}

#[tokio::test]
async fn a_widgets_list_leaves_out_the_titles_the_user_may_not_see() {
    let server = common::Server::start(None, true).await;
    server.register(Shelf, None).await;
    server.register(Gate, None).await;
    let lines = async |who: &str| -> Vec<String> {
        let list = get(&server, who, "/api/v1/fills/shelf/recent").await;
        assert!(!list.to_string().contains("content_rating"), "the browser isn't told: {list}");
        list["items"].as_array().unwrap().iter().map(|l| l["title"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(lines("grown@example.com").await, ["everyone", "teen", "adult", "unrated", "4 things"]);
    assert_eq!(lines("teen@example.com").await, ["everyone", "teen", "unrated", "4 things"]);
    assert_eq!(lines("kid@example.com").await, ["everyone", "4 things"]);
    assert_eq!(lines("broken@example.com").await, ["4 things"], "a policy that can't say hides them");
}

#[tokio::test]
async fn a_library_is_browsed_by_the_values_of_what_the_user_may_see() {
    let server = common::Server::start(None, true).await;
    server.register(Shelf, None).await;
    server.register(Gate, None).await;
    let values = async |who: &str| -> Vec<String> {
        let summary = get(&server, who, "/api/v1/library/summary").await;
        let listed = summary["counts"][0]["browse"]["values"].as_array().cloned().unwrap_or_default();
        listed.iter().map(|v| v["value"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(values("grown@example.com").await, ["adult", "everyone", "teen", "unrated"]);
    assert_eq!(values("teen@example.com").await, ["everyone", "teen", "unrated"]);
    assert_eq!(values("kid@example.com").await, Vec::<String>::new(), "one value splits nothing");
}

#[tokio::test]
async fn a_merged_item_is_seen_only_if_every_copy_is() {
    let server = common::Server::start(None, true).await;
    let copy = |id: &str, min_age| Item { external_ids: [("ref".into(), "one".into())].into(), ..item(id, min_age) };
    server.register(Holder("rated", copy("rated-copy", Some(18))), None).await;
    server.register(Holder("unrated", copy("unrated-copy", None)), None).await;
    server.register(Gate, None).await;

    // Merged, for someone who may see both copies.
    assert_eq!(get(&server, "grown@example.com", "/api/v1/library/page").await["rows"].as_array().unwrap().len(), 1);

    let teen = "teen@example.com";
    let page = get(&server, teen, "/api/v1/library/page").await;
    assert_eq!((page["rows"].clone(), page["total"].clone()), (Value::Array(vec![]), 0.into()));
    let summary = get(&server, teen, "/api/v1/library/summary").await;
    assert_eq!(summary["counts"][0]["total"], 0);
}

#[tokio::test]
async fn search_and_the_calendar_show_a_copy_only_if_every_copy_may_be_seen() {
    let server = common::Server::start(None, true).await;
    let copy = |id: &str, min_age| Item { external_ids: [("ref".into(), "one".into())].into(), ..item(id, min_age) };
    server.register(Holder("rated", copy("rated-copy", Some(18))), None).await;
    server.register(Holder("unrated", copy("unrated-copy", None)), None).await;
    server.register(Gate, None).await;
    let calendar = "/api/v1/calendar?start=2025-12-01&end=2026-02-01";

    // Each plugin's copy, for someone who may see both.
    let grown = "grown@example.com";
    assert_eq!(ids(&get(&server, grown, "/api/v1/search?q=a").await, "results"), ["rated-copy", "unrated-copy"]);
    assert_eq!(ids(&get(&server, grown, calendar).await, "entries"), ["rated-copy", "unrated-copy"]);

    let teen = "teen@example.com";
    assert_eq!(get(&server, teen, "/api/v1/search?q=a").await["results"], Value::Array(vec![]));
    assert_eq!(get(&server, teen, calendar).await["entries"], Value::Array(vec![]));
}

#[tokio::test]
async fn a_policy_that_cant_answer_hides_everything() {
    let server = common::Server::start(None, true).await;
    server.register(Shelf, None).await;
    server.register(Gate, None).await;

    let library = get(&server, "broken@example.com", "/api/v1/library/page").await;
    assert_eq!(library["rows"], Value::Array(vec![]));
    assert_eq!(library["failures"][0]["plugin"], "gate");
    assert!(library["failures"][0]["error"].as_str().unwrap().contains("nothing it covers is shown"));
    let search = get(&server, "broken@example.com", "/api/v1/search?q=a").await;
    assert_eq!(search["results"], Value::Array(vec![]));
}

#[tokio::test]
async fn a_plugin_can_ask_the_policies_about_its_own_items() {
    let server = common::Server::start(None, true).await;
    server.register(Gate, None).await;
    // Without a grant for a user, a plugin can't ask.
    let anonymous = reqwest::Client::new()
        .post(format!("{}/api/v1/policy/check", server.plugins))
        .json(&serde_json::json!([]))
        .send()
        .await
        .unwrap();
    assert!(anonymous.status().is_client_error());
}

/// Lets grown@example.com see everything and anyone else what's rated up to
/// the limit it keeps; counts how often it's asked.
#[derive(Clone)]
struct Counted {
    asked: Arc<AtomicUsize>,
    limit: Arc<AtomicU32>,
}

#[async_trait]
impl Plugin for Counted {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "gate".into(),
            name: "Gate".into(),
            version: "0".into(),
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Default::default()
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let limit = self.limit.load(Ordering::SeqCst);
        let grown = q.user.id == "grown@example.com";
        Ok(PolicyAnswer { allowed: q.items.iter().map(|i| grown || i.min_age().is_some_and(|a| a <= limit)).collect() })
    }
}

#[tokio::test]
async fn a_page_asks_the_policies_again_only_when_what_they_decide_on_changes() {
    let state = palantarr_server::api::AppState::new(
        palantarr_server::registry::Registry::new(),
        palantarr_store::Store::in_memory().await.unwrap(),
        None,
        true,
    )
    .with_login_secret(common::LOGIN_SECRET);
    let server = common::Server::serve(state.clone()).await;
    server.register(Shelf, None).await;
    let gate = Counted { asked: Arc::default(), limit: Arc::new(AtomicU32::new(12)) };
    let served = palantarr_sdk::runtime::bind().await.unwrap().serve(gate.clone(), &server.plugins, None);
    served.host.register().await.unwrap();
    let asked = || gate.asked.load(Ordering::SeqCst);
    let (kid, grown) = ("kid@example.com", "grown@example.com");
    let page = |who: &'static str, query: &'static str| {
        let server = &server;
        async move { ids(&get(server, who, &format!("/api/v1/library/page{query}")).await, "rows") }
    };

    assert_eq!(page(kid, "").await, ["everyone"]);
    assert_eq!(asked(), 1);
    assert_eq!(page(kid, "?sort=title&dir=desc").await, ["everyone"], "another page of the same: not asked again");
    assert_eq!(asked(), 1);
    assert_eq!(page(grown, "").await, ["adult", "everyone", "teen", "unrated"], "another user: asked");
    assert_eq!(asked(), 2);

    // The policy keeps a new limit in its data: asked again.
    gate.limit.store(13, Ordering::SeqCst);
    served.host.store().put("limits", "all", &13, palantarr_sdk::runtime::Expect::Any).await.unwrap().unwrap();
    assert_eq!(page(kid, "").await, ["everyone", "teen"]);
    assert_eq!(asked(), 3);

    // Its settings or version change: asked again.
    gate.limit.store(18, Ordering::SeqCst);
    state.changed("gate");
    assert_eq!(page(kid, "").await, ["adult", "everyone", "teen"]);
    assert_eq!(asked(), 4);

    // The library changes: asked again.
    state.changed("shelf");
    assert_eq!(page(kid, "").await, ["adult", "everyone", "teen"]);
    assert_eq!(asked(), 5);
    assert_eq!(page(kid, "").await, ["adult", "everyone", "teen"]);
    assert_eq!(asked(), 5);

    // Past its lifetime: asked again.
    state.clock().advance(palantarr_server::media::CACHE_TTL);
    page(kid, "").await;
    assert!(asked() > 5, "asked again once kept past its lifetime");
    served.stop();
}

/// How many calls a policy is asked at once, whoever they're for.
const TOGETHER: usize = 4;
/// Titles for twice as many calls.
const CROWD: usize = 8_000;

/// Things numbered to [`CROWD`], every other one for grown-ups.
struct Crowd;

#[async_trait]
impl Plugin for Crowd {
    fn manifest(&self) -> Manifest {
        Manifest { id: "crowd".into(), name: "Crowd".into(), ..Shelf.manifest() }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok((0..CROWD).map(|n| item(&format!("{n:04}"), Some(if n % 2 == 0 { 0 } else { 18 }))).collect())
    }
}

/// Answers a call only once [`TOGETHER`] of them wait, the earlier titles'
/// last.
struct Slow {
    waiting: tokio::sync::Barrier,
    now: AtomicUsize,
    most: Arc<AtomicUsize>,
}

#[async_trait]
impl Plugin for Slow {
    fn manifest(&self) -> Manifest {
        Gate.manifest()
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        self.most.fetch_max(self.now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        self.waiting.wait().await;
        let first: u64 = q.items[0].item_id.parse().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis((CROWD as u64 - first) / 100)).await;
        self.now.fetch_sub(1, Ordering::SeqCst);
        Ok(PolicyAnswer { allowed: q.items.iter().map(|i| i.min_age() == Some(0)).collect() })
    }
}

#[tokio::test]
async fn a_policy_is_asked_about_a_large_library_a_few_calls_at_once_and_each_title_gets_its_own_verdict() {
    let server = common::Server::start(None, true).await;
    server.register(Crowd, None).await;
    let most = Arc::<AtomicUsize>::default();
    let slow = Slow { waiting: tokio::sync::Barrier::new(TOGETHER), now: AtomicUsize::default(), most: most.clone() };
    server.register(slow, None).await;
    let family = ["kid@example.com", "teen@example.com", "grown@example.com"];
    let query = "/api/v1/library/page?limit=500&offset=3500";
    for page in futures::future::join_all(family.map(|user| get(&server, user, query))).await {
        assert_eq!(page["failures"], serde_json::json!([]));
        assert_eq!(page["total"], CROWD / 2);
        assert_eq!(ids(&page, "rows"), (3500..4000).map(|n| format!("{:04}", n * 2)).collect::<Vec<_>>());
    }
    assert_eq!(most.load(Ordering::SeqCst), TOGETHER);
}

/// Needs `request`, to ask for things for its users on its own account;
/// keeps a visit for whoever reads its calendar.
struct Asker;

#[async_trait]
impl Plugin for Asker {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "asker".into(),
            name: "Asker".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![OfferedCapability::new(service::CALENDAR)],
            needs: vec![NeededCapability::new(service::REQUEST)],
            ..Default::default()
        }
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        let mine = palantarr_sdk::runtime::host().unwrap().user_store();
        mine.put("visits", "calendar", &1, palantarr_sdk::runtime::Expect::Any).await?.unwrap();
        Ok(vec![])
    }
}

#[tokio::test]
async fn a_plugin_asks_for_a_user_it_keeps_something_for_on_its_own_account_by_their_policies() {
    let server = common::Server::start(None, true).await;
    let admin = "admin@example.com";
    let _ = get(&server, admin, "/api/v1/me").await;
    server.register(Shelf, None).await;
    server.register(Gate, None).await;
    let served = palantarr_sdk::runtime::bind().await.unwrap().serve(Asker, &server.plugins, None);
    served.host.register().await.unwrap();
    let host = &served.host;
    let (kid, grown) = ("kid@example.com", "grown@example.com");
    let thing = |id: &str| ItemRef::new("thing", id);

    // Not before an admin approves its need.
    let refused = host.request_for(kid, "shelf", &thing("everyone")).await.unwrap_err().to_string();
    assert!(refused.contains("request"), "{refused}");
    let approved = reqwest::Client::new()
        .put(format!("{}/api/v1/broker/grants/asker/{}", server.ui, service::REQUEST))
        .header("X-Auth-Request-Email", admin)
        .json(&serde_json::json!({ "approved": true }))
        .send()
        .await
        .unwrap();
    assert!(approved.status().is_success(), "{}", approved.status());

    // Nor for a user it keeps nothing for, or who never signed in.
    let _ = get(&server, kid, "/api/v1/me").await;
    assert!(host.request_allowed_for(kid, "shelf", &thing("everyone")).await.is_err(), "it keeps nothing for them");
    assert!(host.request_for("nobody@example.com", "shelf", &thing("everyone")).await.is_err());
    for who in [kid, grown] {
        let _ = get(&server, who, "/api/v1/calendar?start=2026-01-01&end=2026-01-02").await;
    }

    // By their policies, the item rated by the plugin taking it.
    assert!(host.request_allowed_for(kid, "shelf", &thing("everyone")).await.unwrap());
    assert!(!host.request_allowed_for(kid, "shelf", &thing("adult")).await.unwrap());
    assert!(host.request_allowed_for(grown, "shelf", &thing("adult")).await.unwrap());
    assert!(host.request_for(kid, "shelf", &thing("adult")).await.is_err(), "refused as if it weren't there");
    let taken = host.request_for(grown, "shelf", &thing("adult")).await.unwrap();
    assert_eq!(
        (taken.status, taken.message),
        (RequestStatus::Requested, None),
        "taken, asked by the server: no one's grant"
    );
    served.stop();
}

/// What a user writes in a document kept for them (`sync/docs`) says nothing
/// of who they are: the plugin asks the server when it acts.
#[tokio::test]
async fn a_plugin_is_told_who_a_user_it_keeps_something_for_is_now() {
    let server = common::Server::start(None, true).await;
    let (admin, kid) = ("admin@example.com", "kid@example.com");
    let _ = get(&server, admin, "/api/v1/me").await;
    let served = palantarr_sdk::runtime::bind().await.unwrap().serve(Asker, &server.plugins, None);
    served.host.register().await.unwrap();
    let host = &served.host;
    let _ = get(&server, kid, "/api/v1/me").await;
    assert!(host.me_of(kid).await.is_err(), "it keeps nothing for them");
    assert!(host.me_of("nobody@example.com").await.is_err());

    let put = async |who: &str, path: &str, body: serde_json::Value| {
        let to = reqwest::Client::new().put(format!("{}/api/v1/{path}", server.ui));
        let answer = to.header("X-Auth-Request-Email", who).json(&body).send().await.unwrap();
        assert!(answer.status().is_success(), "{path}: {}", answer.status());
    };
    let theirs = serde_json::json!({ "group": "admin", "owner": admin }).to_string();
    let written = serde_json::json!({ "body": theirs, "written_at": "2026-01-01T00:00:00Z" });
    put(kid, "sync/docs/asker/visits/calendar", written).await;
    let me = host.me_of(kid).await.unwrap();
    assert_eq!((me.id.as_str(), me.group.as_str()), (kid, "user"));
    assert!(me.permissions.iter().any(|p| p == "request"), "{me:?}");

    put(admin, &format!("users/{kid}"), serde_json::json!({ "group": "admin" })).await;
    let me = host.me_of(kid).await.unwrap();
    assert_eq!(me.group, "admin", "as they are now");
    assert!(!me.permissions.iter().any(|p| p == "manage_users"), "only what the plugin may use of theirs: {me:?}");
    served.stop();
}
