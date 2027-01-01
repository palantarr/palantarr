//! Whose a plugin's upstream account is: where that account got to is its
//! user's alone, read and written, and so is what else the plugin says it
//! draws from that account. Two users behind a login, a real server.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use common::Server;
use palantarr_sdk::{
    BrokerAnswer, BrokerRequest, BrokerResponse, Dataset, DatasetRows, DiscoverList, Discovered, Field, FieldKind,
    GRANT_HEADER, Item, LibraryQuery, Manifest, MediaType, NeededCapability, OfferedCapability, PluginReport, Progress,
    ProgressItem, ProgressUpdate, SearchQuery, SearchResult,
    runtime::{Plugin, PluginError},
    service,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

/// The first to sign in, so the admin.
const ADA: &str = "ada@example.com";
const BO: &str = "bo@example.com";

/// Two films on one upstream account: it's halfway into the first, an hour
/// ago, and finished the second, which it played seven times. What's
/// written to it is kept.
#[derive(Clone, Default)]
struct Upstream {
    written: Arc<Mutex<Vec<ProgressUpdate>>>,
}

fn an_hour_ago() -> DateTime<Utc> {
    Utc::now() - Duration::hours(1)
}

fn plays() -> Field {
    Field::new("plays", "Plays", FieldKind::Number).personal()
}

#[async_trait]
impl Plugin for Upstream {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "upstream".into(),
            name: "Upstream".into(),
            version: "0.1.0".into(),
            media_types: vec![MediaType::new("film", "Films").field(Field::year()).field(plays())],
            offers: [service::LIBRARY, service::SEARCH, service::PROGRESS, service::PROGRESS_WRITE, service::DISCOVER]
                .map(OfferedCapability::new)
                .into_iter()
                .chain([OfferedCapability::new(service::DISCOVER_PERSONAL).personal()])
                .collect(),
            datasets: vec![Dataset {
                id: "films".into(),
                label: "Films".into(),
                fields: vec![Field::year(), plays()],
                ..Default::default()
            }],
            reports: vec![
                PluginReport { id: "by-year".into(), name: "By year".into(), ..Default::default() },
                PluginReport {
                    id: "most-played".into(),
                    name: "Most played".into(),
                    personal: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    async fn search(&self, _: SearchQuery) -> Result<Vec<SearchResult>, PluginError> {
        let found = self.library(LibraryQuery::default()).await?;
        Ok(found.into_iter().map(|item| SearchResult { item, in_library: true }).collect())
    }

    async fn dataset(&self, _: &str) -> Result<DatasetRows, PluginError> {
        Ok(DatasetRows { rows: vec![[("year".into(), json!(1999)), ("plays".into(), json!(7))].into()] })
    }

    async fn library(&self, _: LibraryQuery) -> Result<Vec<Item>, PluginError> {
        let film = |id: &str, title: &str| Item {
            id: id.into(),
            media_type: "film".into(),
            title: title.into(),
            available: true,
            fields: [("year".into(), json!(1999)), ("plays".into(), json!(7))].into(),
            ..Default::default()
        };
        Ok(vec![film("1", "Alpha"), film("2", "Beta")])
    }

    async fn handle_capability(&self, capability: &str, payload: Value) -> Result<Value, PluginError> {
        if capability == service::PROGRESS_WRITE {
            self.written.lock().unwrap().push(serde_json::from_value(payload).unwrap());
            return Ok(json!({}));
        }
        if [service::DISCOVER, service::DISCOVER_PERSONAL].contains(&capability) {
            let list = DiscoverList { id: "recent".into(), label: capability.into(), items: vec![] };
            return Ok(json!(Discovered { lists: vec![list], failures: vec![] }));
        }
        let place = |id: &str, finished| ProgressItem {
            item_id: id.into(),
            media_type: "film".into(),
            finished,
            position: (!finished).then_some(0.5),
            cursor: Some("theirs".into()),
            last_at: Some(an_hour_ago()),
            ..Default::default()
        };
        Ok(serde_json::to_value(Progress { items: vec![place("1", false), place("2", true)] }).unwrap())
    }
}

/// A call to `path` as `user`: its status and answer.
async fn call(s: &Server, user: &str, (method, path): (Method, &str), body: Option<Value>) -> (StatusCode, Value) {
    let mut req = palantarr_sdk::testing::client()
        .request(method, format!("{}/api/v1/{path}", s.ui))
        .header("X-Auth-Request-Email", user);
    if let Some(body) = body {
        req = req.json(&body);
    }
    let r = req.send().await.unwrap();
    (r.status(), r.json().await.unwrap_or_default())
}

async fn get(s: &Server, user: &str, path: &str) -> Value {
    let (status, answer) = call(s, user, (Method::GET, path), None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {answer}");
    answer
}

const FILM: &str = "progress/upstream/film/1";

/// The cursors a viewer of the first film is given, the one it opens at first.
async fn cursors(s: &Server, user: &str) -> Vec<String> {
    let read = get(s, user, FILM).await;
    assert_eq!(read["failures"], json!([]), "nothing's wrong, nor named: it isn't theirs");
    read["items"].as_array().unwrap().iter().map(|i| i["cursor"].as_str().unwrap().to_owned()).collect()
}

async fn on_shelf(s: &Server, user: &str, shelf: &str) -> Vec<String> {
    let page = get(s, user, &format!("library/page?shelf={shelf}")).await;
    assert_eq!(page["failures"], json!([]));
    page["rows"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap().to_owned()).collect()
}

/// `user` saves a place at `cursor`, now or `reached` before.
async fn save(s: &Server, user: &str, cursor: &str, reached: Option<DateTime<Utc>>) -> Value {
    let place = json!({ "finished": false, "position": 0.1, "cursor": cursor, "reached_at": reached });
    let (status, answer) = call(s, user, (Method::PUT, FILM), Some(place)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer
}

/// An admin says the account is `whose`.
async fn link(s: &Server, as_user: &str, whose: Value) -> (StatusCode, Value) {
    call(s, as_user, (Method::PUT, "plugins/upstream/account"), Some(json!({ "user": whose }))).await
}

/// A server behind a login that both have signed in to, and the plugin.
async fn server() -> (Server, Upstream) {
    let s = Server::start(None, true).await;
    let upstream = Upstream::default();
    assert!(s.register(upstream.clone(), None).await.status().is_success());
    for user in [ADA, BO] {
        get(&s, user, "me").await;
    }
    (s, upstream)
}

#[tokio::test]
async fn an_account_no_one_is_said_to_have_is_nobodys() {
    let (s, upstream) = server().await;
    for user in [ADA, BO] {
        assert_eq!(cursors(&s, user).await, [""; 0]);
        assert_eq!(on_shelf(&s, user, "in_progress").await, [""; 0]);
        assert_eq!(on_shelf(&s, user, "finished").await, [""; 0]);
        assert_eq!(save(&s, user, "own", None).await["updated"], json!([]));
    }
    assert!(upstream.written.lock().unwrap().is_empty());
}

#[tokio::test]
async fn only_the_accounts_user_reads_its_places() {
    let (s, _) = server().await;
    assert_eq!(link(&s, ADA, json!(ADA)).await.0, StatusCode::OK);

    assert_eq!(cursors(&s, ADA).await, ["theirs"]);
    assert_eq!(on_shelf(&s, ADA, "in_progress").await, ["Alpha"]);
    assert_eq!(on_shelf(&s, ADA, "finished").await, ["Beta"]);

    assert_eq!(cursors(&s, BO).await, [""; 0]);
    assert_eq!(on_shelf(&s, BO, "in_progress").await, [""; 0]);
    assert_eq!(on_shelf(&s, BO, "finished").await, [""; 0]);
    save(&s, BO, "bos", None).await;
    assert_eq!(cursors(&s, BO).await, ["bos"], "their own is kept here");
    assert_eq!(on_shelf(&s, BO, "in_progress").await, ["Alpha"]);
    assert_eq!(cursors(&s, ADA).await, ["theirs"]);
}

#[tokio::test]
async fn only_the_accounts_user_writes_to_it() {
    let (s, upstream) = server().await;
    link(&s, ADA, json!(ADA)).await;

    assert_eq!(save(&s, BO, "bos", None).await["updated"], json!([]));
    assert!(upstream.written.lock().unwrap().is_empty());
    assert_eq!(save(&s, ADA, "adas", None).await["updated"], json!(["upstream"]));
    let written: Vec<_> = upstream.written.lock().unwrap().iter().map(|u| u.cursor.clone().unwrap()).collect();
    assert_eq!(written, ["adas"]);
}

#[tokio::test]
async fn a_late_place_is_judged_against_ones_own_account_only() {
    let (s, upstream) = server().await;
    link(&s, ADA, json!(ADA)).await;
    let earlier = Some(Utc::now() - Duration::hours(2));

    let bos = save(&s, BO, "bos", earlier).await;
    assert_eq!(bos["later"], Value::Null, "the account got further since, but it isn't Bo's: {bos}");
    assert_eq!(cursors(&s, BO).await, ["bos"]);
    assert_eq!(save(&s, ADA, "adas", earlier).await["later"]["cursor"], "theirs");
    assert!(upstream.written.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_admin_says_whose_it_is_and_changes_it() {
    let (s, _) = server().await;
    let account = async |user: &str| get(&s, user, "plugins/upstream/settings").await["account"].clone();
    assert_eq!(account(ADA).await, json!({ "user": null, "everyones": false }));

    assert_eq!(link(&s, BO, json!(BO)).await.0, StatusCode::FORBIDDEN, "not theirs to say");
    let (status, why) = link(&s, ADA, json!("bob@example.com")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(why["error"].as_str().unwrap().contains("bob@example.com"), "{why}");
    assert_eq!(cursors(&s, BO).await, [""; 0]);

    let (status, view) = link(&s, ADA, json!(" Bo@Example.com ")).await;
    assert_eq!((status, &view["account"]["user"]), (StatusCode::OK, &json!(BO)), "as they sign in, in any case");
    assert_eq!((cursors(&s, BO).await, cursors(&s, ADA).await), (vec!["theirs".to_owned()], vec![]));

    link(&s, ADA, Value::Null).await;
    assert_eq!(cursors(&s, BO).await, [""; 0], "nobody's again");

    // One with no such account has none to say.
    let plain = common::Fixed(Manifest { id: "plain".into(), name: "Plain".into(), ..Default::default() });
    s.register(plain, None).await;
    assert_eq!(get(&s, ADA, "plugins/plain/settings").await["account"], Value::Null);
    let (status, _) = call(&s, ADA, (Method::PUT, "plugins/plain/account"), Some(json!({ "user": ADA }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn with_no_login_the_account_is_the_one_users() {
    let s = Server::start(None, false).await;
    let upstream = Upstream::default();
    s.register(upstream.clone(), None).await;
    assert_eq!(get(&s, ADA, "plugins/upstream/settings").await["account"], json!({ "user": null, "everyones": true }));
    assert_eq!(cursors(&s, ADA).await, ["theirs"]);
    assert_eq!(on_shelf(&s, ADA, "finished").await, ["Beta"]);
    assert!(shown_plays(&s, ADA).await);
    assert_eq!(save(&s, ADA, "own", None).await["updated"], json!(["upstream"]));
}

#[tokio::test]
async fn a_plugin_approved_for_progress_still_reads_it_as_itself() {
    let (s, _) = server().await;
    let retention = common::Fixed(Manifest {
        id: "retention".into(),
        name: "Retention".into(),
        needs: vec![NeededCapability::new(service::PROGRESS)],
        ..Default::default()
    });
    let registered: Value = s.register(retention, None).await.json().await.unwrap();
    let grant = Some(json!({ "approved": true }));
    call(&s, ADA, (Method::PUT, "broker/grants/retention/progress"), grant).await;

    let answers = brokered(&s, registered["key"].as_str().unwrap(), None, service::PROGRESS).await;
    let [BrokerAnswer { plugin, payload }] = answers.as_slice() else { panic!("{answers:?}") };
    assert_eq!((plugin.as_str(), payload["items"].as_array().unwrap().len()), ("upstream", 2), "whoever's it is");
}

/// What the plugin holding `key` is answered for `capability`, as itself or
/// for the user `grant` is of.
async fn brokered(s: &Server, key: &str, grant: Option<&str>, capability: &str) -> Vec<BrokerAnswer> {
    let ask = BrokerRequest { capability: capability.into(), payload: json!({}), ..Default::default() };
    let mut req =
        palantarr_sdk::testing::client().post(format!("{}/api/v1/broker/call", s.plugins)).bearer_auth(key).json(&ask);
    if let Some(grant) = grant {
        req = req.header(GRANT_HEADER, grant);
    }
    let answer: BrokerResponse = req.send().await.unwrap().json().await.unwrap();
    assert_eq!(answer.failures, [], "nothing's wrong, nor named: it isn't theirs");
    answer.answers
}

/// A plugin listing what the others say to discover: its key, and a grant
/// to act for each of `users`.
async fn lister<const N: usize>(s: &Server, users: [&str; N]) -> (String, [String; N]) {
    let seen = Arc::new(Mutex::new(vec![]));
    let lists = [service::DISCOVER, service::DISCOVER_PERSONAL];
    let url = common::spawn(common::grabber("lister", &lists, seen.clone())).await;
    let registered: Value = s.register_url(&url, None).await.json().await.unwrap();
    for capability in lists {
        let grant = format!("broker/grants/lister/{capability}");
        let (status, why) = call(s, ADA, (Method::PUT, &grant), Some(json!({ "approved": true }))).await;
        assert_eq!(status, StatusCode::OK, "{why}");
    }
    for user in users {
        get(s, user, "calendar").await;
    }
    let grants = seen.lock().unwrap().clone();
    (registered["key"].as_str().unwrap().to_owned(), grants.try_into().unwrap())
}

#[tokio::test]
async fn lists_drawn_from_an_account_reach_its_user_alone_and_the_rest_everyone() {
    let (s, _) = server().await;
    let (key, [ada, bo]) = lister(&s, [ADA, BO]).await;
    let asked = async |grant: Option<&str>, capability| brokered(&s, &key, grant, capability).await.len();

    for grant in [Some(ada.as_str()), Some(&bo), None] {
        assert_eq!(asked(grant, service::DISCOVER).await, 1, "anyone's");
        assert_eq!(asked(grant, service::DISCOVER_PERSONAL).await, 0, "nobody's until it's said whose");
    }

    link(&s, ADA, json!(BO)).await;
    assert_eq!(asked(Some(&bo), service::DISCOVER_PERSONAL).await, 1);
    assert_eq!(asked(Some(&ada), service::DISCOVER_PERSONAL).await, 0, "an admin, but it isn't theirs");
    assert_eq!(
        asked(None, service::DISCOVER_PERSONAL).await,
        0,
        "asking as itself, the plugin could show it to anyone"
    );
    assert_eq!(asked(Some(&ada), service::DISCOVER).await, 1);

    link(&s, ADA, json!(ADA)).await;
    assert_eq!(asked(Some(&bo), service::DISCOVER_PERSONAL).await, 0, "no longer theirs");
}

/// Whether `user` is shown how often the account played the films,
/// everywhere a title's fields or the plugin's own rows are read.
async fn shown_plays(s: &Server, user: &str) -> bool {
    let has = |fields: &Value| fields.as_array().unwrap().iter().any(|f| f["id"] == "plays");
    let page = get(s, user, "library/page").await;
    let found = get(s, user, "search?q=a").await;
    let datasets = get(s, user, "datasets").await;
    let shown = [
        has(&page["fields"]),
        page["rows"][0]["fields"]["plays"] == 7,
        has(&get(s, user, "media-types").await[0]["fields"]),
        found["results"][0]["fields"]["plays"] == 7,
        has(&datasets[0]["fields"]),
        get(s, user, "datasets/upstream/films").await["rows"][0]["plays"] == 7,
        get(s, user, "contributions").await["reports"].as_array().unwrap().iter().any(|r| r["id"] == "most-played"),
    ];
    // What isn't the account's own is there for anyone.
    assert_eq!(
        (&page["rows"][0]["fields"]["year"], &found["results"][0]["fields"]["year"]),
        (&json!(1999), &json!(1999))
    );
    assert_eq!(get(s, user, "datasets/upstream/films").await["rows"][0]["year"], 1999);
    assert!(shown.iter().all(|one| *one == shown[0]), "shown in one place and not another: {shown:?}");
    shown[0]
}

#[tokio::test]
async fn fields_and_reports_drawn_from_an_account_are_its_users_alone() {
    let (s, _) = server().await;
    assert!(!shown_plays(&s, ADA).await && !shown_plays(&s, BO).await, "nobody's until it's said whose");
    link(&s, ADA, json!(BO)).await;
    assert!(shown_plays(&s, BO).await && !shown_plays(&s, ADA).await);
    link(&s, ADA, json!(ADA)).await;
    assert!(shown_plays(&s, ADA).await && !shown_plays(&s, BO).await, "at once, whatever was kept");
}
