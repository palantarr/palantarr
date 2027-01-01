//! A title's art beside its files: found by its names (`art_corpus.json`),
//! written once and never over what's there, and streamed from there.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_manager::Described;
use palantarr_manager::art::{self, Put};
use palantarr_probe::testing::{In, zip};
use palantarr_sdk::testing::TempDir;
use serde::Deserialize;

/// A JPEG's first bytes, and a few more: enough to be one.
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 a tiny jpeg";
/// A PNG's signature, and a few more.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a tiny png";

#[derive(Deserialize)]
struct Case {
    case: String,
    files: Vec<String>,
    #[serde(default)]
    dirs: Vec<String>,
    names: Vec<String>,
    found: Option<String>,
}

#[test]
fn art_is_found_by_its_names_then_its_extensions() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("art_corpus.json")).unwrap();
    for c in cases {
        let tmp = TempDir::new("art-found");
        for f in &c.files {
            std::fs::write(tmp.path().join(f), JPEG).unwrap();
        }
        for d in &c.dirs {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        let names: Vec<&str> = c.names.iter().map(String::as_str).collect();
        let found = art::found(tmp.path(), &names);
        let name = found.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        assert_eq!(name, c.found, "{}", c.case);
    }
}

#[test]
fn an_image_is_told_by_its_first_bytes() {
    assert_eq!(art::image_type(JPEG), Some(("jpg", "image/jpeg")));
    assert_eq!(art::image_type(PNG), Some(("png", "image/png")));
    assert_eq!(art::image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some(("webp", "image/webp")));
    assert_eq!(art::image_type(b"GIF89a.."), Some(("gif", "image/gif")));
    assert_eq!(art::image_type(b"BM\x46\0\0\0\0\0\0\0"), Some(("bmp", "image/bmp")));
    assert_eq!(art::image_type(b"BMX is a sport"), None, "text, with nothing where a bitmap has zeros");
    assert_eq!(art::image_type(b"<html>"), None);
    assert_eq!(art::image_type(b""), None);
}

#[test]
fn put_writes_an_image_by_its_type_whole_and_leaves_nothing_staged() {
    let tmp = TempDir::new("art-put");
    let put = art::put(tmp.path(), "poster", PNG).unwrap();
    assert_eq!(put, Put::Written(tmp.path().join("poster.png")));
    assert_eq!(std::fs::read(put.path()).unwrap(), PNG);
    let left: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["poster.png"], "nothing staged is left");
}

#[test]
fn put_never_writes_over_someones_own() {
    let tmp = TempDir::new("art-kept");
    // Theirs, of another type and case: it's still the poster.
    std::fs::write(tmp.path().join("Poster.JPG"), JPEG).unwrap();
    let put = art::put(tmp.path(), "poster", PNG).unwrap();
    assert_eq!(put, Put::Kept(tmp.path().join("Poster.JPG")));
    assert_eq!(std::fs::read(tmp.path().join("Poster.JPG")).unwrap(), JPEG);
    assert!(!tmp.path().join("poster.png").exists());
}

#[test]
fn put_refuses_what_isnt_an_image() {
    let tmp = TempDir::new("art-refused");
    assert!(art::put(tmp.path(), "poster", b"<html>not found</html>").is_err());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn art_is_a_reference_to_the_managers_own_images() {
    assert_eq!(art::reference("Film (1999)/poster.jpg"), "plugin-image:art/Film (1999)/poster.jpg");
    let about = Described { title: "Film".into(), art: Some("Film (1999)/poster.jpg".into()), ..Default::default() };
    let item = about.item("tmdb-1", "movie");
    assert_eq!(item.image.as_deref(), Some("plugin-image:art/Film (1999)/poster.jpg"));
    assert_eq!(Described { title: "Film".into(), ..Default::default() }.item("x", "movie").image, None);
}

#[test]
fn art_beside_a_file_is_its_own_then_its_folders() {
    let tmp = TempDir::new("art-beside");
    let root = tmp.path().to_string_lossy().into_owned();
    let film = tmp.path().join("Film (1999)");
    std::fs::create_dir_all(&film).unwrap();
    let names = art::Names { own: &["poster"], folder: &["poster", "folder"] };
    assert_eq!(art::beside(&root, "Film (1999)/Film.mkv", &names), None);
    std::fs::write(film.join("folder.jpg"), JPEG).unwrap();
    assert_eq!(art::beside(&root, "Film (1999)/Film.mkv", &names).as_deref(), Some("Film (1999)/folder.jpg"));
    std::fs::write(film.join("Film-poster.png"), PNG).unwrap();
    assert_eq!(
        art::beside(&root, "Film (1999)/Film.mkv", &names).as_deref(),
        Some("Film (1999)/Film-poster.png"),
        "its own first"
    );
    // In the library's own folder, another file's folder art isn't its.
    std::fs::write(tmp.path().join("poster.jpg"), JPEG).unwrap();
    assert_eq!(art::beside(&root, "Loose.mkv", &names), None);
    std::fs::write(tmp.path().join("Loose-poster.jpg"), JPEG).unwrap();
    assert_eq!(art::beside(&root, "Loose.mkv", &names).as_deref(), Some("Loose-poster.jpg"));
}

#[test]
fn a_downloads_art_is_carried_beside_its_file_never_over_whats_there() {
    let tmp = TempDir::new("art-carry");
    let (dl, lib) = (tmp.path().join("downloads"), tmp.path().join("library"));
    let release = dl.join("Film.1999.1080p");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::create_dir_all(lib.join("Film (1999)")).unwrap();
    std::fs::write(release.join("cover.jpg"), JPEG).unwrap();
    let names = art::Names { own: &["poster"], folder: &["poster", "cover"] };
    let (dl_s, lib_s) = (dl.to_string_lossy().into_owned(), lib.to_string_lossy().into_owned());
    let src = release.join("Film.1999.1080p.mkv");

    let put = art::carry(&src, &dl_s, &lib_s, "Film (1999)/Film (1999).mkv", &names, None).unwrap().unwrap();
    assert!(matches!(put, Put::Written(_)));
    assert_eq!(std::fs::read(lib.join("Film (1999)/poster.jpg")).unwrap(), JPEG, "as the folder's first name");
    let again = art::carry(&src, &dl_s, &lib_s, "Film (1999)/Film (1999).mkv", &names, None).unwrap().unwrap();
    assert!(matches!(again, Put::Kept(_)), "never over what's there");

    // Placed loose in the library: as its own.
    art::carry(&src, &dl_s, &lib_s, "Film (1999).mkv", &names, None).unwrap();
    assert!(lib.join("Film (1999)-poster.jpg").is_file());

    // Loose in the downloads: only its own is its; another's folder art isn't.
    std::fs::write(dl.join("cover.jpg"), JPEG).unwrap();
    let loose = dl.join("Other.2001.mkv");
    assert_eq!(art::carry(&loose, &dl_s, &lib_s, "Other (2001)/Other (2001).mkv", &names, None).unwrap(), None);
    std::fs::write(dl.join("Other.2001-poster.png"), PNG).unwrap();
    std::fs::create_dir_all(lib.join("Other (2001)")).unwrap();
    art::carry(&loose, &dl_s, &lib_s, "Other (2001)/Other (2001).mkv", &names, None).unwrap();
    assert!(lib.join("Other (2001)/poster.png").is_file());
}

#[test]
fn art_wanted_for_a_file_is_its_folders_or_its_own_when_loose() {
    use palantarr_sdk::ArtworkRole::Backdrop;
    let names = art::Names { own: &["fanart"], folder: &["fanart", "backdrop"] };
    let (dir, w) = names.wanted(Backdrop, "Film (1999)/Film (1999).mkv").unwrap();
    assert_eq!((dir.as_str(), w.name.as_str()), ("Film (1999)", "fanart"));
    assert_eq!(w.there, ["Film (1999)-fanart", "fanart", "backdrop"]);
    let (dir, w) = names.wanted(Backdrop, "Film (1999).mkv").unwrap();
    assert_eq!((dir.as_str(), w.name.as_str()), ("", "Film (1999)-fanart"));
    assert_eq!(w.there, ["Film (1999)-fanart"], "a loose file's own only");
}

/// Files that share a folder (a channel's videos) name only their own art:
/// written as the file's own there, and the folder's is none of theirs.
#[test]
fn art_of_files_sharing_a_folder_is_only_their_own() {
    use palantarr_sdk::ArtworkRole::Cover;
    let names = art::Names { own: &["poster", ""], folder: &[] };
    let (dir, w) = names.wanted(Cover, "Creator/Clip.mp4").unwrap();
    assert_eq!((dir.as_str(), w.name.as_str()), ("Creator", "Clip-poster"));
    assert_eq!(w.there, ["Clip-poster", "Clip"], "no name after it: named as the file");

    let tmp = TempDir::new("art-shared");
    let root = tmp.path().to_string_lossy().into_owned();
    std::fs::create_dir_all(tmp.path().join("Creator")).unwrap();
    std::fs::write(tmp.path().join("Creator/poster.jpg"), JPEG).unwrap();
    assert_eq!(art::beside(&root, "Creator/Clip.mp4", &names), None);
    std::fs::write(tmp.path().join("Creator/Clip.jpg"), JPEG).unwrap();
    assert_eq!(art::beside(&root, "Creator/Clip.mp4", &names).as_deref(), Some("Creator/Clip.jpg"));
}

#[test]
fn art_is_relative_to_the_library() {
    let tmp = TempDir::new("art-relative");
    let root = tmp.path().to_string_lossy().into_owned();
    let rel = art::relative(&root, &tmp.path().join("Film (1999)").join("poster.jpg"));
    assert_eq!(rel.as_deref(), Some("Film (1999)/poster.jpg"));
    assert_eq!(art::relative(&root, std::path::Path::new("/elsewhere/poster.jpg")), None);
}

#[tokio::test]
async fn an_image_streams_from_where_it_is() {
    let tmp = TempDir::new("art-served");
    std::fs::create_dir_all(tmp.path().join("Film (1999)")).unwrap();
    std::fs::write(tmp.path().join("Film (1999)/poster.jpg"), JPEG).unwrap();
    let root = tmp.path().to_string_lossy().into_owned();
    let img = art::served(&root, "art/Film (1999)/poster.jpg").await.unwrap().expect("the poster");
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", JPEG));
    assert!(img.etag.is_some_and(|e| e.starts_with('"')));
    assert!(img.cache_control.is_some_and(|c| c.starts_with("private")));
}

#[tokio::test]
async fn a_comics_cover_streams_from_its_archive() {
    let tmp = TempDir::new("art-archive");
    let cbz = zip(&[In("002.jpg", PNG, false), In("001.jpg", JPEG, true)]);
    std::fs::write(tmp.path().join("Pioneer Tales 003.cbz"), cbz).unwrap();
    let root = tmp.path().to_string_lossy().into_owned();
    let img = art::served(&root, "art/Pioneer Tales 003.cbz").await.unwrap().expect("its cover");
    assert_eq!((img.content_type.as_str(), img.body.as_slice()), ("image/jpeg", JPEG));
}

#[tokio::test]
async fn nothing_streams_but_art_in_the_library() {
    let tmp = TempDir::new("art-refused-served");
    std::fs::write(tmp.path().join("notes.txt"), "not an image").unwrap();
    let root = tmp.path().join("library");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(tmp.path().join("outside.jpg"), JPEG).unwrap();
    let root_s = root.to_string_lossy().into_owned();
    assert!(art::served(&root_s, "art/../outside.jpg").await.is_err(), "out of the library");
    assert_eq!(art::served(&root_s, "art/missing.jpg").await.unwrap(), None);
    assert_eq!(art::served(&root_s, "other/poster.jpg").await.unwrap(), None, "not a manager's reference");
    let parent = tmp.path().to_string_lossy().into_owned();
    assert_eq!(art::served(&parent, "art/notes.txt").await.unwrap(), None, "neither image nor archive");
}

/// A server whose artwork sources answer: `no-art` with nothing, then
/// `catalogue` with a poster and a backdrop, whose poster it streams.
async fn artwork_server() -> palantarr_sdk::testing::Upstream {
    use palantarr_sdk::testing::{Answer, Upstream};
    Upstream::start(|asked| {
        if asked.is("POST", "/api/v1/plugins") {
            Answer::json(serde_json::json!({ "key": "k", "settings_version": 0 }))
        } else if asked.is("POST", "/api/v1/broker/call") {
            Answer::json(serde_json::json!({ "answers": [
                { "plugin": "no-art", "payload": [{}] },
                { "plugin": "catalogue", "payload": [{ "roles": {
                    "cover": "plugin-image:films/1/poster", "backdrop": "plugin-image:films/1/backdrop"
                } }] },
            ], "failures": [] }))
        } else if asked.is("GET", "/api/v1/plugin-images/catalogue/films/1/poster") {
            Answer::text("image/jpeg", JPEG)
        } else {
            Answer::status(404)
        }
    })
    .await
}

#[tokio::test]
async fn a_titles_art_is_fetched_from_its_artwork_sources_never_over_whats_there() {
    use palantarr_sdk::ArtworkRole;
    let tmp = TempDir::new("art-fetch");
    let lib = tmp.path().to_string_lossy().into_owned();
    let dir = tmp.path().join("Film (1999)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fanart.png"), PNG).unwrap();
    let server = artwork_server().await;
    let host = palantarr_sdk::runtime::Host::new(server.url(), "http://plugin", None);
    let ids = std::collections::BTreeMap::from([("filmref".to_owned(), "1".to_owned())]);
    let wanted = |role, name: &str, there: &[&str]| art::Wanted {
        role,
        name: name.to_owned(),
        there: there.iter().map(|n| (*n).to_owned()).collect(),
    };
    let wanted =
        [wanted(ArtworkRole::Cover, "poster", &["poster"]), wanted(ArtworkRole::Backdrop, "fanart", &["fanart"])];
    let title = art::Titled::by_ids("movie", &ids);
    let fetch = || art::fetch(&title, &lib, "Film (1999)", &wanted);

    let put = palantarr_sdk::runtime::within(host.clone(), fetch()).await;
    let written: Vec<_> = put.iter().map(|p| (matches!(p, Put::Written(_)), p.path().file_name().unwrap())).collect();
    assert_eq!(written, [(true, std::ffi::OsStr::new("poster.jpg"))], "the first source with a role's art");
    assert_eq!(std::fs::read(dir.join("poster.jpg")).unwrap(), JPEG);
    assert_eq!(std::fs::read(dir.join("fanart.png")).unwrap(), PNG, "someone's own, kept");
    let asked = server.asked();
    let call = asked.iter().find(|a| a.is("POST", "/api/v1/broker/call")).unwrap().json();
    assert_eq!((call["capability"].as_str(), call["media_type"].as_str()), (Some("artwork"), Some("movie")));
    assert_eq!(call["payload"]["items"][0]["external_ids"]["filmref"], "1");
    let image = asked.iter().find(|a| a.is("GET", "/api/v1/plugin-images/")).unwrap();
    assert_eq!(image.query_value("media_type").as_deref(), Some("movie"));
    assert!(!asked.iter().any(|a| a.path.ends_with("/backdrop")), "fanart's there: not fetched");

    // All there: no one's asked.
    let asked = || server.asked().iter().filter(|a| a.is("POST", "/api/v1/broker/call")).count();
    let before = asked();
    assert_eq!(palantarr_sdk::runtime::within(host.clone(), fetch()).await, []);
    assert_eq!(asked(), before);
    // Nothing to match it by: no one's asked.
    let none = std::collections::BTreeMap::new();
    let other = [art::Wanted { name: "folder".into(), there: vec!["folder".into()], ..wanted[0].clone() }];
    let nameless = art::Titled::by_ids("movie", &none);
    let fetched = art::fetch(&nameless, &lib, "Film (1999)", &other);
    assert_eq!(palantarr_sdk::runtime::within(host, fetched).await, []);
    assert_eq!(asked(), before);
}

/// What stops art being fetched is said: a folder out of the library, a
/// source's answer that isn't art.
#[tokio::test]
async fn what_stops_art_being_fetched_is_logged() {
    use palantarr_sdk::testing::{Answer, Logs, Upstream};
    let logs = Logs::capture();
    let tmp = TempDir::new("art-said");
    let lib = tmp.path().to_string_lossy().into_owned();
    std::fs::create_dir_all(tmp.path().join("Film")).unwrap();
    let server = Upstream::start(|asked| {
        if asked.is("POST", "/api/v1/broker/call") {
            Answer::json(
                serde_json::json!({ "answers": [{ "plugin": "odd-source", "payload": "not art" }], "failures": [] }),
            )
        } else {
            Answer::status(404)
        }
    })
    .await;
    let host = palantarr_sdk::runtime::Host::new(server.url(), "http://plugin", None);
    let ids = std::collections::BTreeMap::from([("filmref".to_owned(), "1".to_owned())]);
    let wanted =
        [art::Wanted { role: palantarr_sdk::ArtworkRole::Cover, name: "poster".into(), there: vec!["poster".into()] }];

    let title = art::Titled::by_ids("movie", &ids);
    let out = art::fetch(&title, &lib, "../elsewhere", &wanted);
    assert_eq!(palantarr_sdk::runtime::within(host.clone(), out).await, []);
    let said = logs.text();
    assert!(said.contains("art not fetched") && said.contains("../elsewhere"), "{said}");

    assert_eq!(palantarr_sdk::runtime::within(host, art::fetch(&title, &lib, "Film", &wanted)).await, []);
    let said = logs.text();
    assert!(said.contains("odd-source") && said.contains("is not artwork"), "{said}");
}
