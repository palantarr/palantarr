//! What Wanted grabbed, once downloaded, through a real server: handed to
//! the manager importing its media type, and imported once; with nothing
//! importing a media type, its item and the Doctor say so. (A test file of
//! its own: the plugins' settings come from the environment.)

use std::time::Duration;

use palantarr_file_ops::fs::files_under;
use palantarr_managers_tests::handled;
use palantarr_plugin_palantarr_movies::Movies;
use palantarr_plugin_palantarr_quality::Quality;
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_plugin_palantarr_wanted::Wanted;
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{Manifest, env_name, events::DOWNLOAD_COMPLETED, testing::TempDir};
use palantarr_server::{api, registry::Registry};
use palantarr_stack_tests::{
    Server,
    managers::{Feeds, release},
    requests::Ui,
};
use palantarr_store::Store;
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";

/// The merged library's items called `title`.
async fn shown(ui: &Ui, title: &str) -> Vec<Value> {
    let (_, library) = ui.get("library/page?limit=500", ADA).await;
    let items = library["rows"].as_array().cloned().unwrap_or_default();
    items.into_iter().filter(|i| i["title"] == title).collect()
}

/// The wish called `title`'s subtitle, once its download has been seen to.
async fn settled(ui: &Ui, title: &str) -> String {
    let subtitle =
        || async { shown(ui, title).await.first().and_then(|w| w["subtitle"].as_str()).unwrap_or_default().to_owned() };
    eventually(subtitle, |said| said.starts_with("done")).await
}

#[tokio::test]
async fn what_wanted_grabbed_is_imported_once_by_the_manager_of_its_type_or_said_to_stay_put() {
    let (library, downloads) = (TempDir::new("wanted-import-lib"), TempDir::new("wanted-import-dl"));
    // SAFETY: set before any plugin (their only readers) starts.
    unsafe {
        std::env::set_var(env_name("palantarr-movies", "libraryRoot"), library.path());
        std::env::set_var(env_name("palantarr-movies", "downloadsRoot"), downloads.path());
        let kept = json!([{ "id": "movie", "label": "Films" }, { "id": "file", "label": "Files" }]);
        std::env::set_var(env_name("palantarr-wanted", "mediaTypes"), kept.to_string());
    }
    let (film, iso) = ("The.Matrix.1999.1080p.BluRay.x265-GRP", "debian-13-netinst.iso");
    let feeds = Feeds { releases: vec![release(film), release(iso)], ..Default::default() };
    // Nothing cached: each read sees what the plugins hold now.
    let state = api::AppState::new(Registry::new(), Store::in_memory().await.unwrap(), None, true)
        .with_login_secret(palantarr_server::testing::LOGIN_SECRET)
        .with_cache_ttl(Duration::ZERO);
    handled::hear();
    let s = Server::with_state(state).await;
    s.run(Requests).await;
    s.run(Quality).await;
    s.run(Movies::default()).await;
    s.run(Wanted::default()).await;
    let client = s.serve(feeds.clone()).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);
    for (media_type, title) in [("movie", "The Matrix 1999"), ("file", "Debian 13 netinst")] {
        let asked = json!({"plugin": "palantarr-wanted", "media_type": media_type, "item_id": title, "title": title});
        let (status, made) = ui.post("plugins/palantarr-requests/app/requests", ADA, asked).await;
        assert_eq!(status, 200, "{made}");
    }
    assert_eq!(ui.post("jobs/palantarr-wanted/rss-sync/run", ADA, json!({})).await.0, 200);
    assert_eq!(feeds.handed_at_least(2).await.len(), 2);
    let item_of = |name: &str| {
        let submitted = feeds.submitted.lock().unwrap();
        submitted.iter().find(|s| s.name.as_deref() == Some(name)).and_then(|s| s.item_id.clone()).unwrap()
    };

    // The film finishes as a folder, named for Wanted's wish.
    let folder = downloads.path().join(film);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{film}.mkv")), vec![0u8; 2000]).unwrap();
    let finished = Feeds::finish_for(&client, "movie", Some(&item_of(film)), &folder).await;
    let said = settled(&ui, "The Matrix 1999").await;
    assert_eq!(said, "done · imported by palantarr-movies as The Matrix");
    // Movies, hearing the same event, left it to Wanted: one film, one file.
    let hears = |p: &Manifest| p.subscriptions.iter().any(|s| s == DOWNLOAD_COMPLETED);
    let hearing = s.state.registry.live().iter().filter(|p| hears(&p.manifest)).count();
    assert_eq!(hearing, 2, "Movies and Wanted");
    let handled = eventually(|| async { handled::times(&finished) }, |times| *times == hearing).await;
    assert_eq!(handled, hearing, "handled by each that hears it");
    let films: Vec<Value> =
        shown(&ui, "The Matrix").await.into_iter().filter(|i| i["plugin"] == "palantarr-movies").collect();
    assert_eq!(films.len(), 1, "{films:?}");
    let held = files_under(library.path(), usize::MAX);
    assert_eq!(held.len(), 1, "{held:?}");

    // Nothing imports files: it stays where it landed, and says so.
    let file = downloads.path().join(iso);
    std::fs::write(&file, b"iso").unwrap();
    Feeds::finish_for(&client, "file", Some(&item_of(iso)), &file).await;
    let said = settled(&ui, "Debian 13 netinst").await;
    assert_eq!(said, "done · nothing imports file: the file stays in the download folder");
    assert!(file.is_file());

    // The Doctor: Wanted grabs files that nothing imports, films it does.
    let checks = ui.doctor_checks(ADA).await;
    let imports = checks.iter().find(|c| c["id"] == "plugin-check:palantarr-wanted:imports").cloned();
    let imports = imports.unwrap_or_else(|| panic!("{checks:?}"));
    assert_eq!(imports["ok"], false, "{imports}");
    let message = imports["message"].as_str().unwrap_or_default();
    assert_eq!(message, "Wanted grabs file but nothing imports it: the files stay in the download folder");
}
