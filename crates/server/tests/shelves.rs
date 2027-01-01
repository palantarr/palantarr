//! The library by shelf, through real servers: what its user is partway
//! through, has finished, and what came lately, each title once with the
//! latest place in it, saved here or said by a plugin; only what the
//! library page shows that user; and the same on a device, offline.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

mod common;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use common::{
    Server,
    followed::{Followed, Vault, device, get, keep},
};
use palantarr_sdk::{
    FileRelease, Item, ItemFile, LibraryQuery, Manifest, MediaType, OfferedCapability, PolicyAnswer, PolicyQuery,
    Progress, ProgressItem,
    runtime::{Plugin, PluginError},
    service,
    testing::TempDir,
};
use palantarr_server::follow;
use reqwest::StatusCode;
use serde_json::{Value, json};

fn day(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, day, 9, 0, 0).unwrap()
}

/// A plugin with a library, if it has items, and places, if it has those.
#[derive(Default)]
struct Shelf {
    id: &'static str,
    items: Vec<Item>,
    places: Option<Vec<ProgressItem>>,
}

#[async_trait]
impl Plugin for Shelf {
    fn manifest(&self) -> Manifest {
        let mut offers = vec![];
        if !self.items.is_empty() {
            offers.push(OfferedCapability::new(service::LIBRARY));
        }
        if self.places.is_some() {
            offers.push(OfferedCapability::new(service::PROGRESS));
        }
        Manifest {
            media_types: vec![MediaType::new("film", "Films"), MediaType::new("book", "Books")],
            offers,
            ..Manifest::new(self.id, self.id, "1")
        }
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        Ok(self.items.clone())
    }

    async fn handle_capability(&self, _: &str, _: Value) -> Result<Value, PluginError> {
        Ok(serde_json::to_value(Progress { items: self.places.clone().unwrap_or_default() }).unwrap())
    }
}

fn item(media_type: &str, id: &str, title: &str) -> Item {
    Item {
        id: id.into(),
        media_type: media_type.into(),
        title: title.into(),
        available: true,
        external_ids: [("ref".to_owned(), title.to_lowercase())].into(),
        ..Default::default()
    }
}

/// `position` into film `id`, reached on `at`, as a plugin says it.
fn reached(id: &str, position: f64, at: Option<u32>) -> ProgressItem {
    ProgressItem {
        item_id: id.into(),
        media_type: "film".into(),
        finished: position >= 1.0,
        position: (position < 1.0).then_some(position),
        last_at: at.map(day),
        ..Default::default()
    }
}

/// Films and a book of `films`', behind a login.
async fn server() -> Server {
    let s = Server::start(None, true).await;
    let items = vec![
        item("film", "1", "Alpha"),
        item("film", "2", "Beta"),
        item("film", "3", "Gamma"),
        item("book", "1", "Delta"),
    ];
    assert!(s.register(Shelf { id: "films", items, places: None }, None).await.status().is_success());
    s
}

const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";

/// `user` got to `position` in `films`' item.
async fn save(s: &Server, user: &str, of: &str, position: f64) {
    let place = json!({ "finished": position >= 1.0, "position": position, "cursor": format!("at-{position}") });
    let url = format!("{}/api/v1/progress/films/{of}", s.ui);
    let r = reqwest::Client::new().put(url).header("X-Auth-Request-Email", user).json(&place).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

async fn page(s: &Server, user: &str, query: &str) -> Value {
    let url = format!("{}/api/v1/library/page?{query}", s.ui);
    let r = reqwest::Client::new().get(url).header("X-Auth-Request-Email", user).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    r.json().await.unwrap()
}

fn titles(page: &Value) -> Vec<&str> {
    page["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn what_was_started_and_not_finished_is_in_progress() {
    let s = server().await;
    save(&s, ADA, "film/1", 0.2).await;
    save(&s, ADA, "film/2", 1.0).await;
    save(&s, ADA, "book/1", 0.5).await;
    save(&s, ADA, "film/3", 0.0).await;

    let started = page(&s, ADA, "shelf=in_progress").await;
    assert_eq!(titles(&started), ["Delta", "Alpha"], "of every type, the latest first; opened at its start is not");
    assert_eq!(started["total"], 2);
    let place = &started["rows"][0]["progress"];
    assert_eq!((&place["position"], &place["cursor"]), (&json!(0.5), &json!("at-0.5")));
    assert_eq!(titles(&page(&s, ADA, "shelf=finished").await), ["Beta"]);
    // It's the library page: its types, filters, order and paging.
    assert_eq!(titles(&page(&s, ADA, "shelf=in_progress&media_types=film").await), ["Alpha"]);
    assert_eq!(titles(&page(&s, ADA, "shelf=in_progress&sort=title").await), ["Alpha", "Delta"]);
    assert_eq!(titles(&page(&s, ADA, "shelf=in_progress&q=del").await), ["Delta"]);
    let second = page(&s, ADA, "shelf=in_progress&limit=1&offset=1").await;
    assert_eq!((titles(&second), &second["total"]), (vec!["Alpha"], &json!(2)));
    // Finished later: moved from one to the other.
    save(&s, ADA, "film/1", 1.0).await;
    assert_eq!(titles(&page(&s, ADA, "shelf=in_progress").await), ["Delta"]);
    assert_eq!(titles(&page(&s, ADA, "shelf=finished").await), ["Alpha", "Beta"]);
    // The library itself says no one's places.
    assert!(page(&s, ADA, "").await["rows"][0].get("progress").is_none());
}

#[tokio::test]
async fn a_title_the_server_and_plugins_know_is_there_once_with_the_latest_place() {
    let s = server().await;
    // Its own library, the same films by other ids: 1 is Beta there.
    let theirs = Shelf {
        id: "player",
        items: vec![item("film", "1", "Beta"), item("film", "9", "Alpha")],
        places: Some(vec![reached("1", 0.7, Some(3)), reached("9", 0.9, Some(1)), reached("404", 0.4, Some(9))]),
    };
    s.register(theirs, None).await;
    // One with no library names them by what they are elsewhere, undated;
    // its own id for one is nobody else's item.
    let gamma = ProgressItem { external_ids: [("REF".into(), "gamma".into())].into(), ..reached("2", 1.0, None) };
    s.register(Shelf { id: "diary", items: vec![], places: Some(vec![gamma]) }, None).await;
    save(&s, ADA, "film/1", 0.2).await;
    for plugin in ["player", "diary"] {
        let url = format!("{}/api/v1/plugins/{plugin}/account", s.ui);
        let hers = reqwest::Client::new().put(url).header("X-Auth-Request-Email", ADA).json(&json!({ "user": ADA }));
        assert_eq!(hers.send().await.unwrap().status(), StatusCode::OK);
    }

    let started = page(&s, ADA, "shelf=in_progress").await;
    assert_eq!(titles(&started), ["Alpha", "Beta"]);
    assert_eq!(started["total"], 2, "one entry a title: {started}");
    assert_eq!(started["rows"][0]["progress"]["position"], 0.2, "saved here, later than the player's");
    assert_eq!(started["rows"][1]["progress"]["position"], 0.7);
    assert_eq!(titles(&page(&s, ADA, "shelf=finished").await), ["Gamma"]);
}

/// Where `user` opens `of` (`<plugin>/<type>/<id>`): its first place.
async fn opens_at(s: &Server, user: &str, of: &str) -> Value {
    let url = format!("{}/api/v1/progress/{of}", s.ui);
    let r = reqwest::Client::new().get(url).header("X-Auth-Request-Email", user).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    r.json::<Value>().await.unwrap().pointer("/items/0").cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_title_opens_where_its_user_got_to_whichever_copy_that_was_in() {
    let s = server().await;
    save(&s, ADA, "film/1", 0.2).await;
    // Held by another plugin since, by its own id, 1 being Beta there.
    let theirs = Shelf {
        id: "player",
        items: vec![item("film", "1", "Beta"), Item { overview: Some("Longer.".into()), ..item("film", "9", "Alpha") }],
        places: None,
    };
    s.register(theirs, None).await;

    let place = opens_at(&s, ADA, "player/film/9").await;
    assert_eq!((&place["cursor"], &place["item_id"]), (&json!("at-0.2"), &json!("9")), "{place}");
    assert_eq!(opens_at(&s, ADA, "player/film/1").await, Value::Null, "another title, whose id it has");
    assert_eq!(opens_at(&s, BO, "player/film/9").await, Value::Null, "nobody else's");

    // Further on in the other copy: that's where both open.
    let url = format!("{}/api/v1/progress/player/film/9", s.ui);
    let further = json!({ "finished": false, "position": 0.6, "cursor": "at-0.6" });
    let put = async |url: &str, place: &Value| {
        let r = reqwest::Client::new().put(url).header("X-Auth-Request-Email", ADA).json(place).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        r.json::<Value>().await.unwrap()
    };
    put(&url, &further).await;
    // One reached before that, sent late from the first copy, gives way.
    let before =
        json!({ "finished": false, "position": 0.4, "cursor": "at-0.4", "reached_at": "2020-01-01T00:00:00Z" });
    let late = put(&format!("{}/api/v1/progress/films/film/1", s.ui), &before).await;
    assert_eq!(late["later"]["cursor"], "at-0.6", "{late}");
    for copy in ["films/film/1", "player/film/9"] {
        assert_eq!(opens_at(&s, ADA, copy).await["cursor"], "at-0.6", "{copy}");
    }
}

/// Hides what's titled so from everyone but Ada.
struct Hides(&'static str);

#[async_trait]
impl Plugin for Hides {
    fn manifest(&self) -> Manifest {
        Manifest {
            media_types: vec![MediaType::new("film", "Films")],
            offers: vec![OfferedCapability::new(service::POLICY)],
            ..Manifest::new("hides", "Hides", "1")
        }
    }

    async fn policy(&self, q: PolicyQuery) -> Result<PolicyAnswer, PluginError> {
        Ok(PolicyAnswer { allowed: q.items.iter().map(|i| q.user.id == ADA || i.item_id != self.0).collect() })
    }
}

#[tokio::test]
async fn a_shelf_shows_only_what_its_user_may_see() {
    let s = server().await;
    for user in [ADA, BO] {
        save(&s, user, "film/1", 0.2).await;
        save(&s, user, "film/2", 0.4).await;
    }
    assert_eq!(titles(&page(&s, "cy@example.com", "shelf=in_progress").await), Vec::<&str>::new(), "no one else's");
    assert_eq!(titles(&page(&s, BO, "shelf=in_progress").await), ["Beta", "Alpha"]);
    // A policy since: the place is kept, the title not shown.
    s.register(Hides("2"), None).await;
    let bos = page(&s, BO, "shelf=in_progress").await;
    assert_eq!((titles(&bos), &bos["total"]), (vec!["Alpha"], &json!(1)));
    assert_eq!(titles(&page(&s, ADA, "shelf=in_progress").await), ["Beta", "Alpha"]);
}

#[tokio::test]
async fn what_came_lately_is_by_when_it_arrived_the_first_copy_of_it() {
    let s = Server::start(None, true).await;
    let from = |on: u32| ItemFile {
        release: Some(FileRelease { imported_at: Some(day(on).to_rfc3339()), ..FileRelease::named("a release") }),
        ..ItemFile::new("a file", None)
    };
    let films = vec![
        Item { files: vec![from(2), from(8)], ..item("film", "1", "Alpha") },
        Item { added_at: Some(day(5)), ..item("film", "2", "Beta") },
        Item { added_at: Some(day(3)), ..item("film", "3", "Gamma") },
        item("film", "4", "Undated"),
    ];
    s.register(Shelf { id: "films", items: films, places: None }, None).await;
    let found_since = Item { added_at: Some(day(20)), ..item("film", "x", "Gamma") };
    s.register(Shelf { id: "player", items: vec![found_since], places: None }, None).await;

    let lately = page(&s, ADA, "shelf=added").await;
    assert_eq!(titles(&lately), ["Alpha", "Beta", "Gamma"], "{lately}");
}

#[tokio::test]
async fn shelves_open_offline() {
    let tmp = TempDir::new("shelves-offline");
    let mut followed = Followed::with(Vault::default()).await;
    let (dev, state) = device(&followed.ui, tmp.path()).await;
    assert_eq!(follow::pass(&state).await.error, None);
    keep(&dev, "1").await;
    let put = async |server: &str, id: &str, finished: bool| {
        let place = json!({ "finished": finished, "position": if finished { 1.0 } else { 0.5 }, "cursor": "c" });
        let url = format!("{server}/api/v1/progress/vault/film/{id}");
        assert_eq!(reqwest::Client::new().put(url).json(&place).send().await.unwrap().status(), StatusCode::OK);
    };
    put(&followed.ui, "2", true).await;
    assert_eq!(follow::pass(&state).await.error, None);
    followed.stop().await;
    put(&dev, "1", false).await;

    let shelf = async |id: &str| get(&format!("{dev}/api/v1/library/page?shelf={id}")).await;
    let started = shelf("in_progress").await;
    assert_eq!(titles(&started), ["Kept Film"], "{started}");
    assert_eq!(started["rows"][0]["available"], true);
    assert_eq!(titles(&shelf("finished").await), ["Unkept Film"], "known here, though its file isn't");
}
