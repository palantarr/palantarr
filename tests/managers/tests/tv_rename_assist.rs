//! The TV manager's renaming fallback through a real server (a test file of
//! its own: settings come from the environment). A file the parser can't
//! place is asked of the assistant; only a confident placement of a file it
//! was asked about waits in the Inbox, nothing moves until a person picks
//! it, one ignored stays where it was, and no file is asked about twice.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Json, Router, extract::State, routing::post};
use palantarr_sdk::testing::eventually;
use serde_json::{Value, json};

#[tokio::test]
async fn an_unparsed_file_waits_in_the_inbox_and_moves_only_when_picked() {
    let (lib_dir, dl_dir, inbox_dir) = (
        palantarr_sdk::testing::TempDir::new("tv-assist-lib"),
        palantarr_sdk::testing::TempDir::new("tv-assist-dl"),
        palantarr_sdk::testing::TempDir::new("tv-assist-inbox"),
    );
    let (lib, dl) = (lib_dir.path().to_owned(), dl_dir.path().to_owned());
    std::fs::create_dir_all(lib.join("Severance (2022)")).unwrap();
    std::fs::write(lib.join("Severance (2022)").join("Severance.S01E01.1080p.mkv"), b"ep1").unwrap();
    let pack = dl.join("Severance");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("Severance.S01E02.1080p.mkv"), b"ep2").unwrap();
    std::fs::write(pack.join("Severance - Half Loop.mkv"), b"ep3").unwrap();
    std::fs::write(pack.join("Severance - Woe's Hollow.mkv"), b"ep7").unwrap();
    std::fs::write(pack.join("Severance - Behind the Scenes.mkv"), b"extra").unwrap();

    // The model places the unparsed files, two confidently, one not, and
    // invents one it wasn't asked about.
    let asked = Arc::new(AtomicUsize::new(0));
    let model = palantarr_stack_tests::spawn(
        Router::new()
            .route(
                "/v1/chat/completions",
                post(|State(asked): State<Arc<AtomicUsize>>, Json(body): Json<Value>| async move {
                    // Counting placing questions: identifying files asks too.
                    if body.to_string().contains("You place TV episode files") {
                        asked.fetch_add(1, Ordering::SeqCst);
                    }
                    let answer = json!({ "files": [
                        { "file": "Severance - Half Loop.mkv", "season": 1, "episodes": [3], "confidence": 0.93, "reason": "Half Loop is S01E03" },
                        { "file": "Severance - Woe's Hollow.mkv", "season": 1, "episodes": [7], "confidence": 0.85 },
                        { "file": "Severance - Behind the Scenes.mkv", "season": 1, "episodes": [9], "confidence": 0.3 },
                        { "file": "elsewhere.mkv", "season": 1, "episodes": [4], "confidence": 0.99 },
                    ]});
                    Json(json!({ "choices": [{ "message": { "role": "assistant", "content": answer.to_string() } }] }))
                }),
            )
            .with_state(asked.clone()),
    )
    .await;
    // SAFETY: set before the server (the only reader) starts; this test file
    // is its own process.
    unsafe {
        std::env::set_var(
            "PALANTARR_LLM_CONNECTIONS",
            json!([{ "name": "m", "kind": "openai", "baseUrl": format!("{model}/v1"), "model": "m" }]).to_string(),
        );
        std::env::set_var("PALANTARR_TV_LIBRARY_ROOT", lib.to_str().unwrap());
        std::env::set_var("PALANTARR_TV_DOWNLOADS_ROOT", dl.to_str().unwrap());
        std::env::set_var("PALANTARR_TV_RENAME_ASSIST", "true");
        std::env::set_var("PALANTARR_INBOX_FOLDER", inbox_dir.path().to_str().unwrap());
    }
    let server = {
        let s = palantarr_stack_tests::Server::start(None, false).await;
        s.run(palantarr_plugin_llm::Llm::default()).await;
        s.run(palantarr_plugin_palantarr_quality::Quality).await;
        s.run(palantarr_plugin_inbox::Inbox::default()).await;
        s.run(palantarr_plugin_palantarr_tv::Tv::default()).await;
        s
    };
    let http = reqwest::Client::new();
    let app = |plugin: &str, path: &str| format!("{}/api/v1/plugins/{plugin}/app/{path}", server.ui);
    let waiting = || async {
        let v: Value = http.get(app("inbox", "files")).send().await.unwrap().json().await.unwrap();
        v["files"].as_array().cloned().unwrap_or_default()
    };

    // The scan finds the series, imports what the parser placed, and asks
    // about the rest.
    let scan = || async {
        let r = http.post(app("palantarr-tv", "scan")).send().await.unwrap();
        if r.status().is_success() { r.json().await.unwrap() } else { Value::Null }
    };
    let scanned: Value = eventually(scan, |s| !s.is_null()).await;
    assert_eq!(scanned["imported_downloads"], 1, "{scanned}");
    assert_eq!(scanned["held"], 2, "{scanned}");

    let list = waiting().await;
    assert_eq!(list.len(), 2, "only the confident, asked-about placements: {list:?}");
    let half = list.iter().find(|f| f["name"] == "Severance - Half Loop.mkv").expect("half loop waiting");
    let woe = list.iter().find(|f| f["name"] == "Severance - Woe's Hollow.mkv").expect("woe's hollow waiting");
    let picked = &half["candidates"][0];
    assert_eq!(
        (&picked["plugin"], &picked["title"], &picked["parts"]),
        (&json!("palantarr-tv"), &json!("Severance"), &json!(["s1e3"]))
    );
    assert!(picked["evidence"].to_string().contains("Half Loop is S01E03"), "{picked}");
    // Nothing moved yet.
    let ep3 = lib.join("Severance (2022)/Season 01/Severance - S01E03 - Episode 03.mkv");
    let ep7 = lib.join("Severance (2022)/Season 01/Severance - S01E07 - Episode 07.mkv");
    assert!(!ep3.exists() && !ep7.exists());

    // Picked, it's imported where the assistant placed it.
    let id = half["id"].as_str().unwrap();
    let r = http.post(app("inbox", &format!("files/{id}/import"))).json(&json!({})).send().await.unwrap();
    let imported: Value = r.json().await.unwrap();
    assert_eq!(imported["state"], "imported", "{imported}");
    assert!(ep3.is_file(), "{imported}");

    // Ignored, the file stays put.
    let id = woe["id"].as_str().unwrap();
    let r = http.post(app("inbox", &format!("files/{id}/ignore"))).json(&json!({})).send().await.unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    assert!(waiting().await.is_empty());
    assert!(!ep7.exists());
    assert!(pack.join("Severance - Woe's Hollow.mkv").is_file());

    // The next scan asks nothing, every file having been asked about once,
    // and changes nothing: the picked one is here as picked. That's no
    // failure, though the pack has files nobody placed.
    let again: Value = http.post(app("palantarr-tv", "scan")).send().await.unwrap().json().await.unwrap();
    assert_eq!(again["held"], 0, "{again}");
    assert_eq!((&again["imported_downloads"], &again["failures"]), (&json!(0), &Value::Null), "{again}");
    assert!(ep3.is_file());
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert!(waiting().await.is_empty());
    assert!(!ep7.exists());

    let _ = std::fs::remove_dir_all(&lib);
    let _ = std::fs::remove_dir_all(&dl);
}
