//! A video's subtitles: the tracks its headers list, and the sidecars
//! named after it (`subtitles_corpus.json`), found beside it, brought with
//! it on import and recycled with the file they were for.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_file_ops::ImportMethod;
use palantarr_manager::{History, Placed, Shelves, subtitles};
use palantarr_probe::testing::{mkv, mkv_track};
use palantarr_sdk::testing::{FakeServer, TempDir};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    case: String,
    video: String,
    sidecar: String,
    ours: bool,
    language: Option<String>,
}

#[test]
fn a_sidecar_is_a_videos_by_its_name_and_says_its_language() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("subtitles_corpus.json")).unwrap();
    for c in cases {
        assert_eq!(subtitles::is_sidecar(&c.video, &c.sidecar), c.ours, "{}", c.case);
        assert_eq!(subtitles::language(&c.video, &c.sidecar), c.language, "{}", c.case);
    }
}

/// A file's subtitle tracks, by language, each once: one Matroska names
/// none of is English (its default), one undetermined (`und`) none.
#[tokio::test]
async fn a_files_headers_say_its_subtitle_tracks_languages() {
    use palantarr_titles::quality::parse_quality;
    let tmp = TempDir::new("manager-subtitle-tracks");
    let file = tmp.path().join("Sintel.2010.720p.mkv");
    let tracks = [
        mkv_track(1, "V_MPEG4/ISO/AVC", None, Some((1920, 818))),
        mkv_track(2, "A_AAC", Some("eng"), None),
        mkv_track(17, "S_TEXT/UTF8", Some("ger"), None),
        mkv_track(17, "S_TEXT/UTF8", None, None),
        mkv_track(17, "S_TEXT/UTF8", Some("und"), None),
        mkv_track(17, "S_TEXT/UTF8", Some("ger"), None),
    ];
    std::fs::write(&file, mkv(1000.0, &tracks, false)).unwrap();
    let seen = palantarr_manager::file_seen(&file, parse_quality("Sintel.2010.720p.mkv")).await;
    assert_eq!(seen.subtitles, ["ger", "eng"]);
    assert_eq!(seen.quality.resolution_label().as_deref(), Some("1080p"), "and its quality, read once");

    let unread = tmp.path().join("Sintel.2010.wmv");
    std::fs::write(&unread, b"not a container this reads").unwrap();
    assert!(palantarr_manager::file_seen(&unread, parse_quality("Sintel.2010.wmv")).await.subtitles.is_empty());
}

#[test]
fn the_sidecars_beside_a_library_file_are_its_own_only() {
    let tmp = TempDir::new("subtitles-beside");
    let root = tmp.path().to_string_lossy().into_owned();
    let dir = tmp.path().join("Sintel (2010)");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["Sintel (2010).mkv", "Sintel (2010).en.srt", "Sintel (2010).de.forced.srt", "poster.jpg"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    std::fs::write(tmp.path().join("Sintel (2010).fr.srt"), b"another folder's").unwrap();
    assert_eq!(
        subtitles::beside(&root, "Sintel (2010)/Sintel (2010).mkv"),
        ["Sintel (2010)/Sintel (2010).de.forced.srt", "Sintel (2010)/Sintel (2010).en.srt"]
    );
    assert_eq!(subtitles::beside(&root, "Sintel (2010).mkv"), ["Sintel (2010).fr.srt"], "loose in the library");
    assert!(subtitles::beside(&root, "Gone (2001)/Gone (2001).mkv").is_empty(), "no folder, none");
}

/// A film linked into the library at `path`.
fn placed(path: &str) -> Placed {
    Placed {
        came_as: String::new(),
        path: path.into(),
        method: ImportMethod::Hardlink,
        size_bytes: None,
        recycled: None,
    }
}

/// What an import does with a download's sidecars: each brought beside
/// the film as it's named now; the file it replaced's own, that none took
/// the place of, recycled; what couldn't be brought said in history.
#[tokio::test]
async fn a_downloads_sidecars_come_with_its_file_and_the_replaced_ones_go() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("subtitles-placed");
            let (dl, lib, bin) = (tmp.path().join("downloads"), tmp.path().join("library"), tmp.path().join("recycle"));
            let release = dl.join("Sintel.2010.1080p.BluRay.x264-GRP");
            let film = lib.join("Sintel (2010)");
            for d in [&release, &film, &bin] {
                std::fs::create_dir_all(d).unwrap();
            }
            let src = release.join("Sintel.2010.1080p.BluRay.x264-GRP.mkv");
            std::fs::write(&src, b"video").unwrap();
            std::fs::write(release.join("Sintel.2010.1080p.BluRay.x264-GRP.en.srt"), b"new en").unwrap();
            std::fs::write(release.join("Sintel.2010.1080p.BluRay.x264-GRP.de.forced.srt"), b"new de").unwrap();
            std::fs::write(release.join("Another.en.srt"), b"not its").unwrap();
            // What the 720p it replaces had.
            std::fs::write(film.join("Sintel (2010) 720p.mkv"), b"old video").unwrap();
            std::fs::write(film.join("Sintel (2010) 720p.en.srt"), b"old en").unwrap();
            std::fs::write(film.join("Sintel (2010) 720p.nl.srt"), b"old nl").unwrap();
            // Kept with the film already, by the name the new one's would take.
            std::fs::write(film.join("Sintel (2010) 1080p.en.srt"), b"theirs").unwrap();

            let (root, recycle) = (lib.to_string_lossy().into_owned(), bin.to_string_lossy().into_owned());
            let shelves = Shelves { library_root: &root, recycle_dir: &recycle };
            let history = History::default();
            let now = subtitles::placed(
                &history,
                "Sintel",
                shelves,
                &src,
                &placed("Sintel (2010)/Sintel (2010) 1080p.mkv"),
                Some("Sintel (2010)/Sintel (2010) 720p.mkv"),
            )
            .await;
            assert_eq!(
                now,
                ["Sintel (2010)/Sintel (2010) 1080p.de.forced.srt", "Sintel (2010)/Sintel (2010) 1080p.en.srt"]
            );
            assert_eq!(std::fs::read(film.join("Sintel (2010) 1080p.en.srt")).unwrap(), b"new en", "the release's");
            assert!(release.join("Sintel.2010.1080p.BluRay.x264-GRP.en.srt").is_file(), "a download's is left to seed");
            for gone in ["Sintel (2010) 720p.en.srt", "Sintel (2010) 720p.nl.srt"] {
                assert!(!film.join(gone).exists(), "{gone} is left");
                assert!(bin.join("Sintel (2010)").join(gone).is_file(), "{gone} isn't recycled");
            }
            let theirs = bin.join("Sintel (2010)/Sintel (2010) 1080p.en.srt");
            assert_eq!(std::fs::read(theirs).unwrap(), b"theirs", "what it took the place of isn't recycled");
            assert!(film.join("Sintel (2010) 720p.mkv").is_file(), "the file itself is its manager's to recycle");
            assert!(history.list().await.unwrap().is_empty());

            // One that can't be brought is said.
            std::fs::create_dir_all(film.join("Sintel (2010) 2160p.en.srt")).unwrap();
            subtitles::placed(
                &history,
                "Sintel",
                shelves,
                &src,
                &placed("Sintel (2010)/Sintel (2010) 2160p.mkv"),
                None,
            )
            .await;
            let said = history.list().await.unwrap();
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].details.as_deref().unwrap().contains("Sintel (2010) 2160p.en.srt"), "{said:?}");
        })
        .await;
}

/// A film imported again, in place already: a subtitle it has gained
/// since isn't one of a file it replaced.
#[tokio::test]
async fn a_film_in_place_already_keeps_its_sidecars() {
    FakeServer::serving(async {
        let tmp = TempDir::new("subtitles-again");
        let (lib, bin) = (tmp.path().join("library"), tmp.path().join("recycle"));
        std::fs::create_dir_all(lib.join("Sintel (2010)")).unwrap();
        std::fs::write(lib.join("Sintel (2010)/Sintel (2010).en.srt"), b"en").unwrap();
        let src = tmp.path().join("Sintel.2010.mkv");
        let (root, recycle) = (lib.to_string_lossy().into_owned(), bin.to_string_lossy().into_owned());
        let shelves = Shelves { library_root: &root, recycle_dir: &recycle };
        let path = "Sintel (2010)/Sintel (2010).mkv";
        let again = Placed { method: ImportMethod::InPlace, ..placed(path) };
        let now = subtitles::placed(&History::default(), "Sintel", shelves, &src, &again, Some(path)).await;
        assert_eq!(now, ["Sintel (2010)/Sintel (2010).en.srt"]);
        assert!(!bin.exists(), "recycled, though nothing was replaced");
    })
    .await;
}

/// A library file renamed (a scan's file a person picked) takes its
/// sidecars with it: moved, not copied.
#[tokio::test]
async fn a_library_files_sidecars_move_with_it() {
    let server = FakeServer::start().await;
    server
        .within(async {
            let tmp = TempDir::new("subtitles-moved");
            let lib = tmp.path().join("library");
            std::fs::create_dir_all(lib.join("Sintel (2010)")).unwrap();
            let src = lib.join("sintel.mkv");
            std::fs::write(lib.join("sintel.en.srt"), b"en").unwrap();
            let root = lib.to_string_lossy().into_owned();
            let recycle = tmp.path().join("recycle").to_string_lossy().into_owned();
            let shelves = Shelves { library_root: &root, recycle_dir: &recycle };
            let now = subtitles::placed(
                &History::default(),
                "Sintel",
                shelves,
                &src,
                &placed("Sintel (2010)/Sintel (2010).mkv"),
                None,
            )
            .await;
            assert_eq!(now, ["Sintel (2010)/Sintel (2010).en.srt"]);
            assert!(!lib.join("sintel.en.srt").exists(), "left where it was");
        })
        .await;
}
