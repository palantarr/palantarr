#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A video's cover: the image beside its file, brought with its download or
//! fetched from the artwork sources, and streamed by the manager itself.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use palantarr_manager::testing::covers;
use palantarr_plugin_palantarr_videos::{VideoRecord, Videos, VideosConfig};
use palantarr_sdk::runtime::Plugin;
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerAnswer, BrokerResponse, ItemRef, service};
use serde_json::json;

const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 a tiny cover";

fn config(lib: &Path) -> VideosConfig {
    VideosConfig { library_root: lib.to_string_lossy().into_owned(), ..Default::default() }
}

fn write(at: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
}

fn image(rec: &VideoRecord) -> Option<String> {
    rec.to_item("video").image
}

/// A server whose one catalogue knows video `v1`, and whose downloader has
/// it finished at `file`; the catalogue has art of it when `art`.
async fn stack(file: &Path, art: bool) -> FakeServer {
    let server = FakeServer::start().await;
    let path = file.to_string_lossy().into_owned();
    server.answer_broker(move |asked| {
        let (plugin, payload) = match asked.capability.as_str() {
            service::LOOKUP => (
                "catalogue",
                json!({ "id": "v1", "media_type": "video", "title": "Clip", "link": "https://example.com/v1.mp4",
                        "fields": { "channel": "Creator" }, "external_ids": { "catref": "1" } }),
            ),
            service::DOWNLOAD_SUBMIT => ("a-downloader", json!({ "id": "dl-1" })),
            service::QUEUE => (
                "a-downloader",
                json!({ "items": [{ "id": "dl-1", "title": "clip", "status": "completed", "path": path }] }),
            ),
            service::ARTWORK if art => {
                assert_eq!(asked.payload["items"][0]["external_ids"], json!({ "catref": "1" }));
                ("catalogue", json!([{ "roles": { "cover": "plugin-image:v1/cover" } }]))
            }
            _ => return Ok(BrokerResponse::default()),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: plugin.into(), payload }], failures: vec![] })
    });
    server.image("catalogue", "v1/cover", "image/jpeg", JPEG);
    server
}

/// `v1` requested and imported into `library`, as kept.
async fn imported(server: &FakeServer, library: &Path) -> VideoRecord {
    imported_as(server, library, "v1").await
}

/// As [`imported`], asked for as `item`.
async fn imported_as(server: &FakeServer, library: &Path, item: &str) -> VideoRecord {
    let cfg = config(library);
    server
        .within(async {
            Videos.request_with(&cfg, &ItemRef::new("video", item)).await.unwrap();
            let scanned = Videos.scan_with(&cfg).await.unwrap();
            assert!(scanned.ok, "{}", scanned.message);
            let mut kept = Videos.all().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:?}");
            kept.remove(0)
        })
        .await
}

#[tokio::test]
async fn a_scanned_videos_image_is_the_one_beside_it_never_its_neighbours() {
    let tmp = TempDir::new("videos-art-scan");
    let cfg = config(tmp.path());
    let channel = tmp.path().join("Creator");
    for file in ["One.mp4", "Two.mp4", "Three.mp4"] {
        write(&channel.join(file), b"not really a video");
    }
    // One's named for its role, Two's as its file is,
    // and the folder's, which is the channel's and none of theirs.
    write(&channel.join("One-poster.jpg"), JPEG);
    write(&channel.join("Two.jpg"), JPEG);
    write(&channel.join("poster.jpg"), JPEG);
    let server = FakeServer::start().await;
    server
        .within(async {
            let of = |kept: &[VideoRecord], title: &str| image(kept.iter().find(|v| v.title == title).unwrap());
            Videos.scan_with(&cfg).await.unwrap();
            let kept = Videos.all().await.unwrap();
            assert_eq!(of(&kept, "One").as_deref(), Some("plugin-image:art/Creator/One-poster.jpg"));
            assert_eq!(of(&kept, "Two").as_deref(), Some("plugin-image:art/Creator/Two.jpg"));
            assert_eq!(of(&kept, "Three"), None);

            // Put beside one already held, and taken from another: the next scan sees both.
            write(&channel.join("Three-thumb.jpg"), JPEG);
            std::fs::remove_file(channel.join("Two.jpg")).unwrap();
            Videos.scan_with(&cfg).await.unwrap();
            let kept = Videos.all().await.unwrap();
            assert_eq!(kept.len(), 3);
            assert_eq!(of(&kept, "Three").as_deref(), Some("plugin-image:art/Creator/Three-thumb.jpg"));
            assert_eq!(of(&kept, "Two"), None);
        })
        .await;
}

#[tokio::test]
async fn a_videos_image_is_streamed_from_beside_it_and_nothing_out_of_the_library() {
    let tmp = TempDir::new("videos-art-served");
    let library = tmp.path().join("library");
    write(&library.join("Creator/One.jpg"), JPEG);
    write(&tmp.path().join("secret.jpg"), JPEG);
    let cfg = config(&library);
    let served = Videos.image_with(&cfg, "art/Creator/One.jpg").await.unwrap().unwrap();
    assert_eq!((served.content_type.as_str(), served.body.as_slice()), ("image/jpeg", JPEG));
    assert!(Videos.image_with(&cfg, "art/../secret.jpg").await.is_err());
    assert_eq!(Videos.image_with(&cfg, "other/One.jpg").await.unwrap(), None);
}

#[tokio::test]
async fn an_imported_video_brings_the_picture_its_download_came_with() {
    let tmp = TempDir::new("videos-art-carried");
    let (downloads, library) = (tmp.path().join("downloads"), tmp.path().join("library"));
    write(&downloads.join("clip.mp4"), b"not really a video");
    write(&downloads.join("clip.jpg"), JPEG);
    // Another download's, in the folder they share.
    write(&downloads.join("poster.jpg"), b"\xFF\xD8\xFF another's");
    let rec = imported(&stack(&downloads.join("clip.mp4"), false).await, &library).await;
    assert_eq!(rec.file_path.as_deref(), Some("Creator/Clip.mp4"));
    assert_eq!(image(&rec).as_deref(), Some("plugin-image:art/Creator/Clip-poster.jpg"));
    assert_eq!(std::fs::read(library.join("Creator/Clip-poster.jpg")).unwrap(), JPEG);
}

#[tokio::test]
async fn an_imported_video_whose_cover_cant_be_written_is_still_imported_and_says_so() {
    let tmp = TempDir::new("videos-art-blocked");
    let (downloads, library) = (tmp.path().join("downloads"), tmp.path().join("library"));
    write(&downloads.join("clip.mp4"), b"not really a video");
    write(&downloads.join("clip.jpg"), b"not an image");
    let server = stack(&downloads.join("clip.mp4"), false).await;
    let cfg = config(&library);
    server
        .within(async {
            Videos.request_with(&cfg, &ItemRef::new("video", "v1")).await.unwrap();
            let scanned = Videos.scan_with(&cfg).await.unwrap();
            assert!(!scanned.ok, "{}", scanned.message);
            assert!(scanned.message.contains("Clip"), "{}", scanned.message);
            assert!(scanned.message.contains("Couldn't bring the cover it came with"), "{}", scanned.message);
            let kept = Videos.all().await.unwrap();
            assert_eq!(kept.len(), 1, "{kept:?}");
            assert!(kept[0].is_owned(), "{:?}", kept[0]);
            assert_eq!(kept[0].file_path.as_deref(), Some("Creator/Clip.mp4"));
        })
        .await;
}

#[tokio::test]
async fn an_imported_videos_cover_is_fetched_by_the_ids_its_lookup_gave() {
    let tmp = TempDir::new("videos-art-fetched");
    let (downloads, library) = (tmp.path().join("downloads"), tmp.path().join("library"));
    write(&downloads.join("clip.mp4"), b"not really a video");
    let rec = imported(&stack(&downloads.join("clip.mp4"), true).await, &library).await;
    assert_eq!(rec.external_ids.get("catref").map(String::as_str), Some("1"));
    assert_eq!(image(&rec).as_deref(), Some("plugin-image:art/Creator/Clip-poster.jpg"));
    assert_eq!(std::fs::read(library.join("Creator/Clip-poster.jpg")).unwrap(), JPEG);
}

#[tokio::test]
async fn a_video_asked_for_by_its_url_has_the_ids_of_the_plugin_listing_it() {
    let tmp = TempDir::new("videos-art-url");
    let (downloads, library) = (tmp.path().join("downloads"), tmp.path().join("library"));
    write(&downloads.join("clip.mp4"), b"not really a video");
    let server = stack(&downloads.join("clip.mp4"), true).await;
    let url = "https://files.example/clip.mp4";
    let rec = imported_as(&server, &library, url).await;
    assert_eq!(image(&rec).as_deref(), Some("plugin-image:art/clip-poster.jpg"));
    assert_eq!(rec.source_url.as_deref(), Some(url), "what was asked for, not what the lookup links");
}

#[tokio::test]
async fn a_picture_already_beside_a_video_is_kept_over_a_fetched_one() {
    let tmp = TempDir::new("videos-art-kept");
    let (downloads, library) = (tmp.path().join("downloads"), tmp.path().join("library"));
    write(&downloads.join("clip.mp4"), b"not really a video");
    let own = b"\xFF\xD8\xFF someone's own";
    write(&library.join("Creator/Clip.jpg"), own);
    let rec = imported(&stack(&downloads.join("clip.mp4"), true).await, &library).await;
    assert_eq!(image(&rec).as_deref(), Some("plugin-image:art/Creator/Clip.jpg"));
    assert_eq!(std::fs::read(library.join("Creator/Clip.jpg")).unwrap(), own);
    assert!(!library.join("Creator/Clip-poster.jpg").exists(), "none written beside it");
}

#[test]
fn artwork_is_asked_for_its_media_type_and_never_required() {
    let manifest = Videos.manifest();
    let need = manifest.needs.iter().find(|n| n.capability == service::ARTWORK).expect("needs artwork");
    assert!(!need.required);
}

/// A video with no ids at all never drops out of the artwork's way: it's
/// asked for by itself, once, and what stops it is said.
#[tokio::test]
async fn a_scanned_video_with_no_cover_is_asked_for_once_naming_it() {
    let has = Arc::new(Mutex::new(false));
    let (server, lookups) = covers::from_files(has.clone()).await;
    let tmp = TempDir::new("video-covers");
    let lib = tmp.path();
    write(&lib.join("Creator/Clip.mp4"), b"a clip");
    let asked = || lookups.lock().unwrap().len();
    server
        .within(async {
            let videos = Videos;
            for _ in 0..2 {
                assert!(videos.scan_with(&config(lib)).await.unwrap().ok);
                assert_eq!(asked(), 1);
            }
            let named = lookups.lock().unwrap()[0].clone();
            assert_eq!(named.external_ids, BTreeMap::new());
            assert_eq!(named.item.unwrap().item.item_id, videos.all().await.unwrap()[0].id);
            assert_eq!(named.asset_types, ["video/mp4"]);

            *has.lock().unwrap() = true;
            write(&lib.join("Creator/Clip.mp4"), b"another clip");
            let said = videos.scan_with(&config(lib)).await.unwrap();
            assert!(said.ok && said.message.contains("1 cover(s) found."), "{said:?}");
            assert_eq!(asked(), 2);
            let kept = videos.all().await.unwrap();
            assert_eq!(image(&kept[0]).as_deref(), Some("plugin-image:art/Creator/Clip-poster.jpg"));

            // Another source, with art made for it, takes the place of that.
            covers::made_for_it(&server);
            server.answer_providers(|_, _| vec![covers::FROM_FILES.into(), "a-catalogue".into()]);
            assert!(videos.scan_with(&config(lib)).await.unwrap().message.contains("1 cover(s) found."));
            let kept = videos.all().await.unwrap();
            assert_eq!(image(&kept[0]).as_deref(), Some("plugin-image:art/Creator/Clip-poster.png"));
            assert_eq!(std::fs::read(lib.join("Creator/Clip-poster.png")).unwrap(), covers::PNG);
            assert!(!lib.join("Creator/Clip-poster.jpg").exists());
        })
        .await;
}
