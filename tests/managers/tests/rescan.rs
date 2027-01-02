//! A library scanned again with nothing in it changed, through a real
//! server: whatever keeps one finds what it has and what's downloaded of it
//! already, and says nothing failed, whether or not a quality plugin is there
//! to compare its files. (A test file of its own: the plugins'
//! folders come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use async_trait::async_trait;
use palantarr_plugin_palantarr_comics::Comics;
use palantarr_plugin_palantarr_games::Games;
use palantarr_plugin_palantarr_movies::Movies;
use palantarr_plugin_palantarr_quality::Quality;
use palantarr_plugin_palantarr_requests::Requests;
use palantarr_plugin_palantarr_tv::Tv;
use palantarr_plugin_palantarr_videos::Videos;
use palantarr_sdk::{
    Download, Manifest, OfferedCapability, env_name, protocol,
    runtime::{Plugin, PluginError},
    service,
    testing::TempDir,
};
use palantarr_stack_tests::{Server, components::repo, requests::Ui};
use serde_json::{Value, json};

const ADA: &str = "ada@example.com";

/// A client still listing what it finished: the file at `path`, its
/// download called `ID` as it was submitted.
struct Client {
    media_type: String,
    path: String,
}

impl Client {
    const ID: &str = "dl-1";
}

#[async_trait]
impl Plugin for Client {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "client".into(),
            name: "Client".into(),
            version: "0".into(),
            offers: vec![
                OfferedCapability::new(service::DOWNLOAD_SUBMIT).tag(protocol::HTTPS),
                OfferedCapability::new(service::QUEUE),
            ],
            ..Default::default()
        }
    }

    async fn handle_capability(&self, capability: &str, _: Value) -> Result<Value, PluginError> {
        let finished = Download {
            id: Self::ID.into(),
            title: Self::ID.into(),
            status: "completed".into(),
            media_type: Some(self.media_type.clone()),
            path: Some(self.path.clone()),
            ..Default::default()
        };
        match capability {
            service::DOWNLOAD_SUBMIT => Ok(json!({ "id": Self::ID })),
            service::QUEUE => Ok(json!({ "items": [finished] })),
            _ => Err(PluginError::Unsupported),
        }
    }
}

fn write(at: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
}

/// What three scans say, one after another, of a library holding `held`,
/// `downloaded` finished of the same title, `asked` for if it's named: each
/// that said something failed, or, where a quality plugin has `judged` them,
/// didn't say the download is here already.
async fn failed_scans<P: Plugin>(
    plugin: P,
    held: &[&str],
    downloaded: &str,
    asked: Option<&str>,
    judged: bool,
) -> Vec<String> {
    let m = plugin.manifest();
    let (id, media_type) = (m.id.clone(), m.media_types[0].id.clone());
    let media = TempDir::new(&format!("rescan-{id}"));
    let (library, finished) = (media.path().join("library"), media.path().join("downloads").join(downloaded));
    for file in held {
        write(&library.join(file), b"a file");
    }
    write(&finished, b"a file");
    // SAFETY: set before this plugin (their only reader) starts; each reads
    // its own.
    unsafe {
        std::env::set_var(env_name(&id, "libraryRoot"), &library);
        std::env::set_var(env_name(&id, "downloadsRoot"), media.path().join("downloads"));
        std::env::set_var(env_name(&id, "recycleDir"), media.path().join("recycle"));
    }
    let s = Server::start(None, true).await;
    if judged {
        s.run(Quality).await;
    }
    s.run(Requests).await;
    s.run(Client { media_type: media_type.clone(), path: finished.to_string_lossy().into_owned() }).await;
    s.run(plugin).await;
    let ui = Ui(s.ui.clone());
    assert_eq!(ui.get("me", ADA).await.0, 200);
    if let Some(item) = asked {
        let asked = json!({ "plugin": id, "media_type": media_type, "item_id": item, "title": item });
        let (status, said) = ui.post("plugins/palantarr-requests/app/requests", ADA, asked).await;
        assert_eq!(status, 200, "{said}");
    }
    let mut failed = vec![];
    for scan in 1..=3 {
        let (status, ran) = ui.post(&format!("jobs/{id}/scan/run"), ADA, json!({})).await;
        assert_eq!(status, 200, "{id}: {ran}");
        let said = ran["message"].as_str().unwrap_or_default();
        if ran["ok"] != true || said.contains("failed") || (judged && !said.contains("is here already")) {
            failed.push(format!("{id}, scan {scan}: {said}"));
        }
    }
    failed
}

#[tokio::test]
async fn a_library_scanned_again_unchanged_says_nothing_failed() {
    // Asked for, and in the library under each name it could have.
    let video = "https://example.com/w/moon-digging.mp4";
    let named = format!("Moon digging [{}].mp4", palantarr_plugin_palantarr_videos::video_id(video));
    let both = [every_library(&named, video, true).await, every_library(&named, video, false).await];
    let failed: Vec<&String> = both.iter().flatten().flat_map(|(_, failed)| failed).collect();
    assert!(failed.is_empty(), "{failed:#?}");

    // Every plugin that keeps a library is among them.
    let keeps_one = |folder: &std::path::PathBuf| {
        std::fs::read_to_string(folder.join("docs/README.md")).is_ok_and(|docs| docs.contains("`libraryRoot`"))
    };
    let plugins = std::fs::read_dir(repo().join("plugins")).unwrap().map(|e| e.unwrap().path());
    let mut keeping: Vec<String> =
        plugins.filter(keeps_one).map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    keeping.sort();
    assert_eq!(keeping, both[0].iter().map(|(id, _)| *id).collect::<Vec<_>>());
}

/// [`failed_scans`] of each library there is, by its plugin; the video at
/// `video` is in its own under the name `named` too.
async fn every_library(named: &str, video: &str, judged: bool) -> [(&'static str, Vec<String>); 5] {
    [
        ("palantarr-comics", {
            let name = "Moon Digger 001 (2020).cbz";
            failed_scans(Comics::default(), &[&format!("Moon Digger/{name}")], name, None, judged).await
        }),
        (
            "palantarr-games",
            failed_scans(Games::default(), &["nes/Moon Digger.nes"], "Moon Digger.nes", None, judged).await,
        ),
        ("palantarr-movies", {
            let name = "Nosferatu (1922) 1080p Bluray.mkv";
            failed_scans(Movies::default(), &[&format!("Nosferatu (1922)/{name}")], name, None, judged).await
        }),
        ("palantarr-tv", {
            let name = "Moon Diggers - S01E01 - 1080p WEB-DL.mkv";
            failed_scans(Tv::default(), &[&format!("Moon Diggers/Season 01/{name}")], name, None, judged).await
        }),
        (
            "palantarr-videos",
            failed_scans(Videos, &["Moon digging.mp4", named], "Moon digging.mp4", Some(video), judged).await,
        ),
    ]
}
