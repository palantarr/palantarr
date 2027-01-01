//! A manager's app routes as the server calls them: importing another
//! manager's library, and picking a title's release by hand.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use std::collections::BTreeMap;

use palantarr_manager::{
    Collection, History,
    releases::{self, Judged, ReleaseSearch},
};
use palantarr_sdk::{
    AppRequest, BrokerAnswer, BrokerResponse, Manifest, Release,
    http::Method,
    runtime::{Host, Plugin, PluginError},
    testing::FakeServer,
};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Reel {
    id: String,
    title: String,
    profile: String,
    external_ids: BTreeMap<String, String>,
}

impl palantarr_manager::Keyed for Reel {
    const COLLECTION: &'static str = "reels";
    fn key(&self) -> &str {
        &self.id
    }
}

impl palantarr_manager::Title for Reel {
    fn to_item(&self) -> palantarr_sdk::Item {
        palantarr_sdk::Item {
            id: self.id.clone(),
            media_type: "reel".into(),
            title: self.title.clone(),
            ..Default::default()
        }
    }
    fn external_ids(&self) -> &BTreeMap<String, String> {
        &self.external_ids
    }
    fn in_library(&self) -> bool {
        true
    }
    const WORDS: &'static [&'static str] = &["title"];
}

impl palantarr_manager::Importable for Reel {
    type Context = ();
    const MEDIA_TYPE: &'static str = "reel";
    const WHAT: &'static str = "reels";
    fn import_id(t: &palantarr_sdk::ExportedTitle, _: &()) -> String {
        palantarr_manager::slug(&t.title, 20, "reel")
    }
    fn imported(t: palantarr_sdk::ExportedTitle, existing: Option<&Self>, id: String, _: &()) -> Self {
        Reel {
            id,
            title: t.title,
            profile: existing.map(|e| e.profile.clone()).unwrap_or_default(),
            external_ids: t.external_ids,
        }
    }
    fn profile(&self) -> &str {
        &self.profile
    }
    fn judged(self, profile: String, _: bool) -> Self {
        Reel { profile, ..self }
    }
}

/// A manager of reels: `import`, and the releases routes, searching and
/// grabbing as the test says (an id `broken` fails its search).
struct Reels;

#[async_trait::async_trait]
impl Plugin for Reels {
    fn manifest(&self) -> Manifest {
        Manifest { id: "reels".into(), name: "Reels".into(), version: "1".into(), ..Default::default() }
    }

    async fn app(&self, request: AppRequest) -> Result<Value, PluginError> {
        if request.path == "import" {
            return Collection::<Reel>::default().import_asked(&History::default(), request.body, &()).await;
        }
        let search = |_: Host, id: String, query: BTreeMap<String, String>| async move {
            if id == "broken" {
                return Err(PluginError::Upstream("no indexer answered".into()));
            }
            let title = format!("{id} {}", query.get("season").map_or("whole", String::as_str));
            let candidate = Release { title, ..Default::default() };
            Ok(ReleaseSearch {
                releases: vec![Judged { candidate, quality: "HD".into(), score: 7, rejected: None }],
                failures: vec![],
            })
        };
        let grab = |_: Host, pick: releases::Pick| async move { Ok(pick.release.title.contains("1080p")) };
        releases::route(&request, search, grab).await.unwrap_or(Err(PluginError::Unsupported))
    }
}

/// `path` on [`Reels`] (served by `server.serve`), as the server calls it,
/// for a user with `permissions` (`None`: for no one): its status and body.
async fn call(
    reels: &palantarr_sdk::testing::Serving,
    method: Method,
    path: &str,
    permissions: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let resp = reels.call(method, &format!("/v1/app/{path}"), permissions, body.as_ref()).await;
    (resp.status(), resp.json().unwrap_or(Value::Null))
}

/// The capabilities brokered, and the plugin each named.
type Asked = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>)>>>;

/// A broker with one manager exporting `Alpha` and `Beta`, and a quality
/// plugin knowing every profile as `hd`; the capabilities asked, kept.
fn exporting(server: &FakeServer) -> Asked {
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    server.answer_broker(move |r| {
        seen.lock().unwrap().push((r.capability.clone(), r.plugin.clone()));
        let payload = match r.capability.as_str() {
            "catalogue.export" => json!({ "titles": [{ "title": "Alpha" }, { "title": "Beta" }] }),
            _ => json!({ "profile": "hd", "scores": [] }),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: "films".into(), payload }], failures: vec![] })
    });
    asked
}

#[tokio::test]
async fn an_import_is_for_someone_who_manages_plugins_and_takes_what_it_asks() {
    let server = FakeServer::start().await;
    let asked = exporting(&server);
    let reels = server.serve(Reels).await;

    for permissions in [None, Some("browse,request")] {
        let (status, _) = call(&reels, Method::Post, "import", permissions, Some(json!({}))).await;
        assert_eq!(status, 403, "{permissions:?}");
    }
    assert!(asked.lock().unwrap().is_empty(), "refused, nothing asked");

    let (status, why) =
        call(&reels, Method::Post, "import", Some("manage_plugins"), Some(json!({ "dry_run": "yes" }))).await;
    assert_eq!(status, 422);
    assert!(why.to_string().contains("invalid import payload"), "{why}");

    // A dry run, from the one plugin named.
    let dry = json!({ "dry_run": true, "from": "films" });
    let (status, report) = call(&reels, Method::Post, "import", Some("manage_plugins"), Some(dry)).await;
    assert_eq!(status, 200, "{report}");
    assert_eq!((report["dry_run"].as_bool(), report["from"].as_str()), (Some(true), Some("films")));
    assert_eq!((report["total"].as_u64(), report["created"].as_u64()), (Some(2), Some(2)));
    let (capability, from) = asked.lock().unwrap()[0].clone();
    assert_eq!((capability.as_str(), from.as_deref()), ("catalogue.export", Some("films")));

    // No body: the defaults, kept.
    let (status, report) = call(&reels, Method::Post, "import", Some("manage_plugins"), None).await;
    assert_eq!(status, 200, "{report}");
    assert_eq!((report["dry_run"].as_bool(), report["created"].as_u64()), (Some(false), Some(2)));
    let titles: Vec<_> = report["titles"].as_array().unwrap().iter().map(|t| t["title"].clone()).collect();
    assert_eq!(titles, [json!("Alpha"), json!("Beta")]);
}

#[tokio::test]
async fn a_release_is_listed_and_grabbed_by_hand_by_someone_who_manages_plugins() {
    let server = FakeServer::start().await;
    let reels = server.serve(Reels).await;
    let manage = Some("manage_plugins");

    let (status, found) = call(&reels, Method::Get, "releases?id=alpha&season=2", manage, None).await;
    assert_eq!(status, 200, "{found}");
    assert_eq!(found["releases"][0]["candidate"]["title"], "alpha 2", "the query's other parameters passed on");
    assert_eq!(found["releases"][0]["score"], 7);
    let (_, whole) = call(&reels, Method::Get, "releases?id=alpha", manage, None).await;
    assert_eq!(whole["releases"][0]["candidate"]["title"], "alpha whole");
    let (status, _) = call(&reels, Method::Get, "releases?id=broken", manage, None).await;
    assert_eq!(status, 502, "the search's failure, said");

    let pick = |title: &str| Some(json!({ "id": "alpha", "release": { "title": title } }));
    let (status, grabbed) = call(&reels, Method::Post, "grab", manage, pick("Alpha.1080p")).await;
    assert_eq!((status, grabbed), (200, json!({ "grabbed": true })));
    let (_, grabbed) = call(&reels, Method::Post, "grab", manage, pick("Alpha.720p")).await;
    assert_eq!(grabbed, json!({ "grabbed": false }));
    let (status, why) = call(&reels, Method::Post, "grab", manage, Some(json!({ "id": "alpha" }))).await;
    assert_eq!(status, 422);
    assert!(why.to_string().contains("invalid grab payload"), "{why}");

    for permissions in [None, Some("request")] {
        assert_eq!(call(&reels, Method::Get, "releases?id=alpha", permissions, None).await.0, 403);
        assert_eq!(call(&reels, Method::Post, "grab", permissions, pick("Alpha.1080p")).await.0, 403);
    }
    assert_eq!(call(&reels, Method::Post, "releases", manage, None).await.0, 501, "not its route: another's");
    assert_eq!(call(&reels, Method::Get, "grab", manage, None).await.0, 501);
}
