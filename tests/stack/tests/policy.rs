//! Policy plugins through a real server: the age restriction limiting a
//! group through its own screen, and what a user couldn't see they can't
//! request (the requests plugin asks the policies first).
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Item, ItemRef, LibraryQuery, Manifest, MediaType, OfferedCapability, PolicyAnswer,
    PolicyQuery, RequestOutcome, RequestStatus, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use palantarr_stack_tests::lists;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
        fields: Default::default(),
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
            media_types: vec![MediaType::new("thing", "Things")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::CALENDAR),
                OfferedCapability::new(service::REQUEST),
                OfferedCapability::new(service::LOOKUP),
            ],
            ..Default::default()
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(shelf())
    }

    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(shelf().into_iter().find(|i| i.id == id))
    }

    async fn request(&self, _: ItemRef) -> Result<RequestOutcome, PluginError> {
        Ok(RequestOutcome { status: RequestStatus::Requested, message: None })
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        Ok(shelf().into_iter().map(|item| SearchResult { item, in_library: false }).collect())
    }

    async fn calendar(&self, _: CalendarQuery) -> Result<Vec<CalendarEntry>, PluginError> {
        Ok(shelf()
            .into_iter()
            .map(|i| CalendarEntry {
                id: i.id.clone(),
                media_type: i.media_type,
                title: i.title,
                subtitle: None,
                label: "Out".into(),
                at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
                all_day: true,
                available: false,
                image: None,
                link: None,
                content_rating: i.content_rating,
                ..Default::default()
            })
            .collect())
    }
}

/// Limits kid@example.com to 12 and hides their unrated items; can't
/// answer for broken@example.com.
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
            _ => Ok(PolicyAnswer { allowed: vec![true; q.items.len()] }),
        }
    }
}

async fn get(server: &palantarr_stack_tests::Server, user: &str, path: &str) -> Value {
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

/// The built-in age-restriction plugin, end to end: an admin limits the
/// `user` group through its own screen's endpoints, and a user then sees
/// only what's rated for their age; the admin, in another group, sees all.
#[tokio::test]
async fn the_built_in_age_restriction_limits_a_group() {
    let server = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(palantarr_plugin_age_restriction::AgeRestriction).await;
        s
    };
    server.register(Shelf, None).await;
    let (admin, user) = ("ada@example.com", "bo@example.com");
    // Ada is first, so admin; Bo joins the user group.
    for who in [admin, user] {
        get(&server, who, "/api/v1/me").await;
    }
    let plugins = eventually(|| get(&server, admin, "/api/v1/plugins"), |p| lists(p, &["age-restriction"])).await;
    assert!(lists(&plugins, &["age-restriction"]), "age-restriction didn't register");

    let client = reqwest::Client::new();
    let app = format!("{}/api/v1/plugins/age-restriction/app/limits", server.ui);
    // Only someone who may manage users sees or sets the limits.
    let refused = client.get(&app).header("X-Auth-Request-Email", user).send().await.unwrap();
    assert_eq!(refused.status(), 403);
    let opened: Value =
        client.get(&app).header("X-Auth-Request-Email", admin).send().await.unwrap().json().await.unwrap();
    assert_eq!(opened["version"], 0);
    assert!(opened["users"].as_array().unwrap().iter().any(|u| u["id"] == user));
    let set = client
        .post(&app)
        .header("X-Auth-Request-Email", admin)
        .json(&serde_json::json!({
            "scope": "group", "id": "user", "version": 0,
            "limit": { "max_age": 13, "hide_unrated": true },
        }))
        .send()
        .await
        .unwrap();
    assert!(set.status().is_success(), "{}", set.text().await.unwrap());

    assert_eq!(ids(&get(&server, user, "/api/v1/library/page").await, "rows"), ["everyone", "teen"]);
    assert_eq!(
        ids(&get(&server, admin, "/api/v1/library/page").await, "rows"),
        ["adult", "everyone", "teen", "unrated"]
    );
}

/// What a user couldn't see, they can't request: through the requests
/// plugin (which asks before keeping a request) and straight to the plugin.
/// The rating comes from the plugin that has the item, not from the asker.
#[tokio::test]
async fn a_user_cant_request_what_they_couldnt_see() {
    let server = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(palantarr_plugin_palantarr_requests::Requests).await;
        s
    };
    server.register(Shelf, None).await;
    server.register(Gate, None).await;
    let (admin, kid) = ("ada@example.com", "kid@example.com");
    for who in [admin, kid] {
        get(&server, who, "/api/v1/me").await;
    }
    eventually(|| get(&server, admin, "/api/v1/plugins"), |p| lists(p, &["palantarr-requests"])).await;
    let ask = |who: &'static str, id: &'static str| {
        let url = format!("{}/api/v1/plugins/palantarr-requests/app/requests", server.ui);
        async move {
            reqwest::Client::new()
                .post(url)
                .header("X-Auth-Request-Email", who)
                .json(&serde_json::json!({ "plugin": "shelf", "media_type": "thing", "item_id": id, "title": id }))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        }
    };
    assert_eq!(ask(kid, "everyone").await, 200);
    assert_eq!(ask(kid, "teen").await, 422);
    assert_eq!(ask(kid, "unrated").await, 422);
    // The admin, with no limit, may; theirs goes straight to the plugin.
    assert_eq!(ask(admin, "adult").await, 200);
}

/// Movies and podcasts, each with its genres and service.
struct TaggedShelf;

#[async_trait]
impl Plugin for TaggedShelf {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "tagged".into(),
            name: "Tagged".into(),
            version: "0".into(),
            media_types: vec![MediaType::new("movie", "Movies"), MediaType::new("podcast", "Podcasts")],
            offers: vec![
                OfferedCapability::new(service::LIBRARY),
                OfferedCapability::new(service::SEARCH),
                OfferedCapability::new(service::LOOKUP),
                OfferedCapability::new(service::REQUEST),
            ],
            ..Default::default()
        }
    }
    async fn item(&self, _: &str, id: &str) -> Result<Option<Item>, PluginError> {
        Ok(self.library(LibraryQuery::default()).await?.into_iter().find(|i| i.id == id))
    }
    async fn request(&self, _: ItemRef) -> Result<RequestOutcome, PluginError> {
        Ok(RequestOutcome { status: RequestStatus::Requested, message: None })
    }
    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(vec![
            Item {
                id: "family-nflx".into(),
                media_type: "movie".into(),
                title: "Family Movie".into(),
                fields: BTreeMap::from([
                    ("genre".into(), json!(["Family", "Comedy"])),
                    ("service".into(), json!("Netflix")),
                ]),
                ..Default::default()
            },
            Item {
                id: "horror-nflx".into(),
                media_type: "movie".into(),
                title: "Horror Movie".into(),
                fields: BTreeMap::from([("genre".into(), json!(["Horror"])), ("service".into(), json!("Netflix"))]),
                ..Default::default()
            },
            Item {
                id: "family-other".into(),
                media_type: "movie".into(),
                title: "Other Service".into(),
                fields: BTreeMap::from([("genre".into(), json!(["Family"])), ("service".into(), json!("Hulu"))]),
                ..Default::default()
            },
            Item {
                id: "pod-1".into(),
                media_type: "podcast".into(),
                title: "Podcast".into(),
                fields: BTreeMap::from([("service".into(), json!("Netflix"))]),
                ..Default::default()
            },
        ])
    }
    async fn search(&self, q: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let items = self.library(LibraryQuery::default()).await?;
        let _ = q;
        Ok(items.into_iter().map(|item| SearchResult { item, in_library: true }).collect())
    }
}

#[tokio::test]
async fn age_restriction_enforces_field_rules_and_hidden_types_through_library_and_search() {
    let server = {
        let s = palantarr_stack_tests::Server::start(None, true).await;
        s.run(palantarr_plugin_age_restriction::AgeRestriction).await;
        s.run(palantarr_plugin_palantarr_requests::Requests).await;
        s
    };
    server.register(TaggedShelf, None).await;
    let (admin, user) = ("ada@example.com", "bo@example.com");
    for who in [admin, user] {
        get(&server, who, "/api/v1/me").await;
    }
    eventually(|| get(&server, admin, "/api/v1/plugins"), |p| lists(p, &["age-restriction", "palantarr-requests"]))
        .await;

    let app = format!("{}/api/v1/plugins/age-restriction/app/limits", server.ui);
    let set = reqwest::Client::new()
        .post(&app)
        .header("X-Auth-Request-Email", admin)
        .json(&json!({
            "scope": "group",
            "id": "user",
            "version": 0,
            "limit": {
                "hidden_types": ["podcast"],
                "field_rules": [
                    { "field": "genre", "mode": "deny", "values": ["Horror"] },
                    { "field": "service", "mode": "allow", "values": ["netflix"] }
                ]
            }
        }))
        .send()
        .await
        .unwrap();
    assert!(set.status().is_success(), "{}", set.text().await.unwrap());

    assert_eq!(ids(&get(&server, user, "/api/v1/library/page").await, "rows"), ["family-nflx"]);
    assert_eq!(ids(&get(&server, user, "/api/v1/search?q=a").await, "results"), ["family-nflx"]);
    assert_eq!(
        ids(&get(&server, admin, "/api/v1/library/page").await, "rows"),
        ["family-nflx", "family-other", "horror-nflx", "pod-1"]
    );

    // PolicyItem::fields also gates requests through `request_allowed`.
    let ask_url = format!("{}/api/v1/plugins/palantarr-requests/app/requests", server.ui);
    let ask = |who: &str, media_type: &str, id: &str| {
        let ask_url = ask_url.clone();
        let who = who.to_owned();
        let media_type = media_type.to_owned();
        let id = id.to_owned();
        async move {
            reqwest::Client::new()
                .post(&ask_url)
                .header("X-Auth-Request-Email", who)
                .json(&json!({ "plugin": "tagged", "media_type": media_type, "item_id": id, "title": id }))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        }
    };
    assert_eq!(ask(user, "movie", "family-nflx").await, 200);
    assert_eq!(ask(user, "movie", "horror-nflx").await, 422, "denied genre cannot be requested");
    assert_eq!(ask(user, "movie", "family-other").await, 422, "non-allowed service cannot be requested");
    assert_eq!(ask(user, "podcast", "pod-1").await, 422, "hidden media type cannot be requested");
    assert_eq!(ask(admin, "movie", "horror-nflx").await, 200);
}
