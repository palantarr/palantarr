#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use palantarr_corpus::{Upstream as Recorded, outcome};
use palantarr_sdk::{
    FailureKind,
    testing::{Answer, Upstream},
};

use super::*;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/upstream");

fn project(entry: &Value) -> Project {
    Project::from_value(entry).unwrap()
}

fn config(api_url: &str, projects: Vec<Project>) -> Config {
    Config { api_url: api_url.into(), token: None, projects }
}

fn asking(query: &str) -> IndexerSearchRequest {
    IndexerSearchRequest { query: query.into(), ..Default::default() }
}

/// A release of one file, as GitHub answers it.
fn release(tag: &str, file: &str) -> Value {
    json!({
        "tag_name": tag, "published_at": "2026-01-02T03:04:05Z",
        "assets": [{ "name": file, "size": 7, "browser_download_url": format!("https://files.example/{tag}/{file}") }],
    })
}

/// A case's input is the search, and the projects listed.
#[tokio::test]
async fn held_to_what_github_answers() {
    // Who published or uploaded is a person, and nothing read here.
    let up = Recorded::start(DIR).await.hiding(&["author", "uploader", "body"]);
    let url = up.url().to_owned();
    up.hold(async |case| {
        let cfg = config(&url, case.input["projects"].as_array().unwrap().iter().map(project).collect());
        let req = serde_json::from_value(case.input["search"].clone()).unwrap();
        outcome(GitHub::default().indexer_search_with(&cfg, &req).await)
    })
    .await;
}

#[test]
fn its_manifest_and_default_project_are_sound() {
    let m = GitHub::default().manifest();
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    assert_eq!(projects(default_projects().as_array().unwrap()).len(), 1);
    assert!(GitHub::default().doc_file("README.md").is_some());
}

#[test]
fn it_indexes_the_media_types_of_its_projects_and_no_other() {
    let book = project(&json!({ "repository": "a/b", "media_type": "book" }));
    let m = manifest_for(&config("", vec![book]));
    assert!(m.offer(service::INDEXER_SEARCH, Some("book"), None).is_some());
    assert!(m.offer(service::INDEXER_SEARCH, Some("movie"), None).is_none());
}

#[tokio::test]
async fn a_draft_is_never_offered_and_a_prerelease_only_where_asked() {
    let up = Upstream::start(|_| {
        let mut draft = release("v3", "draft.epub");
        draft["draft"] = json!(true);
        let mut pre = release("v2", "pre.epub");
        pre["prerelease"] = json!(true);
        Answer::json(json!([draft, pre, release("v1", "out.epub")]))
    })
    .await;
    for (prereleases, offered) in [(false, vec!["out.epub"]), (true, vec!["pre.epub", "out.epub"])] {
        let p = project(&json!({ "repository": "a/b", "media_type": "book", "prereleases": prereleases }));
        let found = GitHub::default().indexer_search_with(&config(up.url(), vec![p]), &asking("")).await.unwrap();
        assert_eq!(found.results.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), offered);
    }
}

#[tokio::test]
async fn a_project_is_asked_once_and_its_releases_stand_while_github_fails() {
    let down = Arc::new(AtomicBool::new(false));
    let is = down.clone();
    let up = Upstream::start(move |_| match is.load(Ordering::SeqCst) {
        false => Answer::json(json!([release("v1", "one.epub")])),
        true => Answer::status(503),
    })
    .await;
    let cfg = config(up.url(), vec![project(&json!({ "repository": "a/b", "media_type": "book" }))]);
    let github = GitHub::default();
    for _ in 0..3 {
        assert_eq!(github.indexer_search_with(&cfg, &asking("one")).await.unwrap().results.len(), 1);
    }
    assert_eq!(up.asked().len(), 1);

    let lapsed = GitHub { listings: LastGood::new(Duration::ZERO, KEPT_FOR, 1), ..GitHub::default() };
    for failing in [false, true] {
        down.store(failing, Ordering::SeqCst);
        assert_eq!(lapsed.indexer_search_with(&cfg, &asking("one")).await.unwrap().results.len(), 1);
    }
}

#[tokio::test]
async fn one_project_failing_hides_no_other_and_all_failing_is_an_error() {
    let up = Upstream::start(|asked| match asked.path.as_str() {
        "/repos/a/good/releases" => Answer::json(json!([release("v1", "one.epub")])),
        _ => Answer::status(404),
    })
    .await;
    let of = |repo: &str| project(&json!({ "repository": repo, "media_type": "book" }));
    let both = config(up.url(), vec![of("a/gone"), of("a/good")]);
    assert_eq!(GitHub::default().indexer_search_with(&both, &asking("")).await.unwrap().results.len(), 1);
    let check = GitHub::default().check_projects(&both).await;
    assert!(!check.ok && check.message.contains("a/gone") && !check.message.contains("a/good"), "{check:?}");
    let gone = config(up.url(), vec![of("a/gone")]);
    assert!(GitHub::default().indexer_search_with(&gone, &asking("")).await.is_err());
}

#[tokio::test]
async fn a_spent_limit_says_when_to_ask_again_and_a_refused_token_is_refused() {
    let up = Upstream::start(|asked| match asked.header("authorization") {
        Some("Bearer bad") => Answer::status(401),
        _ => {
            Answer::status(403).with_header("x-ratelimit-remaining", "0").with_header("x-ratelimit-reset", "4102444800")
        }
    })
    .await;
    let cfg = config(up.url(), vec![project(&json!({ "repository": "a/b", "media_type": "book" }))]);
    let spent = GitHub::default().indexer_search_with(&cfg, &asking("")).await.unwrap_err().why();
    assert_eq!((spent.kind, spent.retry_after.map(|t| t.timestamp())), (FailureKind::Limited, Some(4_102_444_800)));
    let bad = Config { token: Some("bad".into()), ..cfg };
    let refused = GitHub::default().indexer_search_with(&bad, &asking("")).await.unwrap_err();
    assert_eq!(refused.why().kind, FailureKind::Refused);
    assert!(!refused.to_string().contains("bad"));
}

/// A project's cover is a file of its repository, read when it's asked for
/// by the id its releases name.
#[tokio::test]
async fn a_projects_cover_is_streamed_from_its_repository() {
    use palantarr_sdk::{ArtworkRole, testing::artwork_lookup};
    let up = Upstream::start(|asked| match asked.path.as_str() {
        "/repos/a/b/releases" | "/repos/a/plain/releases" => Answer::json(json!([release("v1", "one.epub")])),
        "/repos/a/b/contents/art/box%20art.png" => {
            assert_eq!(asked.header("accept"), Some("application/vnd.github.raw+json"));
            Answer::text("application/vnd.github.raw+json; charset=utf-8", b"png".to_vec())
        }
        _ => Answer::status(404),
    })
    .await;
    let listed =
        |repo: &str, cover: &str| project(&json!({ "repository": repo, "media_type": "book", "cover": cover }));
    let cfg = config(up.url(), vec![listed("a/b", "/art/box art.png"), listed("a/plain", "")]);
    let github = GitHub::default();
    let found = github.indexer_search_with(&cfg, &asking("")).await.unwrap().results;
    let named: Vec<_> = found.iter().map(|r| r.external_ids.get(ID).map(String::as_str)).collect();
    assert_eq!(named, [Some("book/a/b"), None]);

    let lookup = artwork_lookup("book", &[(ID, "book/a/b")], vec![ArtworkRole::Cover]);
    let covers = artwork(&ArtworkResolveRequest { items: vec![lookup] });
    let reference = palantarr_sdk::parse_image_ref(&covers[0].roles[&ArtworkRole::Cover]).unwrap().to_owned();
    let image = github.image_with(&cfg, &reference).await.unwrap().unwrap();
    assert_eq!((image.content_type.as_str(), image.body.as_slice()), ("image/png", b"png".as_slice()));
    for not in ["cover/book/a/plain", "cover/movie/a/b", "cover/book/x/y", "a/b"] {
        assert!(github.image_with(&cfg, not).await.unwrap().is_none(), "{not}");
    }
}

#[tokio::test]
async fn trying_a_project_says_what_it_would_offer() {
    let up = Upstream::start(|_| Answer::json(json!([release("v1", "one.epub")]))).await;
    let cfg = config(up.url(), vec![]);
    let of = |include: &str| project(&json!({ "repository": "a/b", "media_type": "book", "include": include }));
    assert_eq!(GitHub::default().try_project(&cfg, &of("*.epub")).await, CheckOutcome::ok("a/b: 1 file(s)"));
    assert!(!GitHub::default().try_project(&cfg, &of("*.pdf")).await.ok);
}

#[tokio::test]
async fn only_a_search_it_can_read_is_answered_through_the_broker() {
    let github = GitHub::default();
    let ids_alone = json!({ "query": "", "external_ids": { "any": "1" } });
    assert_eq!(github.handle_capability(service::INDEXER_SEARCH, ids_alone).await.unwrap()["results"], json!([]));
    let unread = github.handle_capability(service::INDEXER_SEARCH, json!({ "query": 1 })).await;
    assert!(matches!(unread, Err(PluginError::BadRequest(_))), "{unread:?}");
    let other = github.handle_capability("other.thing", json!({})).await;
    assert!(matches!(other, Err(PluginError::Unsupported)), "{other:?}");
}
