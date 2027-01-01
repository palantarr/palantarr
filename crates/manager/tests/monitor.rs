//! A person having a title monitored or not: what the wanted search then
//! looks for.

#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

use palantarr_manager::{Collection, Config, Configured, Described, Grabs, Requestable, needing_search, rejudged};
use palantarr_sdk::{BrokerResponse, ExportedTitle, Item, Release, runtime::PluginError, testing::FakeServer};
use serde_json::{Value, json};

/// A film, kept as every graded manager keeps a title.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Film {
    id: String,
    #[serde(flatten)]
    about: Described,
    #[serde(default)]
    asked_as: Vec<String>,
    status: String,
    #[serde(default)]
    monitored: bool,
    #[serde(default)]
    quality_profile: String,
    quality: Option<String>,
    file_path: Option<String>,
    size_bytes: Option<u64>,
    missing: Option<palantarr_manager::Missing>,
    #[serde(flatten)]
    grabs: Grabs,
    #[serde(default)]
    updated_at: String,
}

struct Films;

impl Configured for Films {
    const FOLDER: &'static str = "films";
    const FILE: &'static str = "film";
    const RENAME_TEMPLATE: &'static str = "{title}";
    const PLACEHOLDERS: &'static [&'static str] = &["title"];
    type Own = ();
}

fn item(f: &Film) -> Item {
    f.about.item(&f.id, "film")
}

fn refuses(_: &Film, _: &Release) -> Option<String> {
    None
}

fn import_id(t: &ExportedTitle, _: &Config<Films>) -> String {
    t.title.clone()
}

fn imported(t: &ExportedTitle, existing: Option<&Film>, id: String, _: &Config<Films>) -> Film {
    Film::exported(t, existing, id, None)
}

palantarr_manager::graded_record!(Film {
    collection: "films",
    media_type: "film",
    words: ["title"],
    item: item,
    refuses: refuses,
    imports: "films" as Films, by import_id, from imported,
});

/// Film `id` on disk at `quality`, as a scan keeps one: owned, unmonitored.
fn scanned(id: &str, quality: &str) -> Film {
    Film {
        id: id.into(),
        about: Described { title: id.into(), ..Default::default() },
        status: "owned".into(),
        quality: Some(quality.into()),
        file_path: Some(format!("{id}.mkv")),
        ..Default::default()
    }
}

/// Has film `id` monitored (`on`) or not, as a person asks.
async fn monitor(films: &Collection<Film>, body: Value) -> Result<Film, PluginError> {
    films.monitor_asked(Some(body), async |f: &mut Film| rejudged(f).await).await
}

/// The films the wanted search looks for, by id.
async fn searched(films: &Collection<Film>) -> Vec<String> {
    let mut ids: Vec<_> = films.query(&needing_search()).await.unwrap().into_iter().map(|f| f.id).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn a_title_monitored_below_its_cutoff_is_searched_for_and_unmonitored_isnt() {
    palantarr_manager::testing::with_quality(async {
        let films = Collection::<Film>::default();
        films.put(&scanned("short", "HDTV 720p")).await.unwrap();
        films.put(&scanned("whole", "Bluray 1080p")).await.unwrap();
        let wanting = Film { status: "wanted".into(), quality: None, file_path: None, ..scanned("wanting", "") };
        films.put(&wanting).await.unwrap();
        assert!(searched(&films).await.is_empty(), "a scanned film is unmonitored");

        // Below its cutoff: wanted for a better release.
        let short = monitor(&films, json!({ "id": "short", "monitored": true })).await.unwrap();
        assert_eq!((short.monitored, short.status.as_str()), (true, "cutoff_unmet"));
        // Its file meets the cutoff: owned, nothing to search for.
        let whole = monitor(&films, json!({ "id": "whole", "monitored": true })).await.unwrap();
        assert_eq!((whole.monitored, whole.status.as_str()), (true, "owned"));
        // Not on disk: still wanted.
        let wanting = monitor(&films, json!({ "id": "wanting", "monitored": true })).await.unwrap();
        assert_eq!((wanting.monitored, wanting.status.as_str()), (true, "wanted"));
        assert_eq!(searched(&films).await, ["short", "wanting"]);

        let short = monitor(&films, json!({ "id": "short", "monitored": false })).await.unwrap();
        assert_eq!((short.monitored, short.status.as_str()), (false, "owned"));
        let kept = films.get("short").await.unwrap().unwrap();
        assert_eq!((kept.monitored, kept.status.as_str()), (false, "owned"), "kept so");
        assert_eq!(searched(&films).await, ["wanting"]);
    })
    .await;
}

#[tokio::test]
async fn a_title_is_monitored_by_any_id_it_answers_to() {
    palantarr_manager::testing::with_quality(async {
        let films = Collection::<Film>::default();
        let mut short = scanned("short", "HDTV 720p");
        short.asked_as_mut().push("tmdb-1".into());
        films.put(&short).await.unwrap();
        let short = monitor(&films, json!({ "id": " tmdb-1 ", "monitored": true })).await.unwrap();
        assert_eq!((short.id.as_str(), short.monitored), ("short", true));
    })
    .await;
}

#[tokio::test]
async fn monitoring_a_title_not_kept_or_without_saying_whether_is_refused() {
    FakeServer::serving(async {
        let films = Collection::<Film>::default();
        films.put(&scanned("short", "HDTV 720p")).await.unwrap();
        for body in [json!({ "id": "gone", "monitored": true }), json!({ "id": "short" }), Value::Null] {
            let r = monitor(&films, body.clone()).await;
            assert!(matches!(r, Err(PluginError::BadRequest(_))), "{body}: {r:?}");
        }
        assert!(!films.get("short").await.unwrap().unwrap().monitored);
    })
    .await;
}

#[tokio::test]
async fn a_title_whose_quality_cant_be_judged_is_left_as_it_was() {
    let server = FakeServer::start().await;
    server.answer_broker(|_| Ok(BrokerResponse::default()));
    server
        .within(async {
            let films = Collection::<Film>::default();
            films.put(&scanned("short", "HDTV 720p")).await.unwrap();
            let r = monitor(&films, json!({ "id": "short", "monitored": true })).await;
            assert!(matches!(&r, Err(e) if e.to_string().contains("release.score")), "{r:?}");
            let kept = films.get("short").await.unwrap().unwrap();
            assert_eq!((kept.monitored, kept.status.as_str()), (false, "owned"));
        })
        .await;
}
