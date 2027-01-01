#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A film's extras: its own, and no films.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use palantarr_manager::{ScanSummary, Scans as _};
use palantarr_plugin_palantarr_movies::{MovieRecord, Movies, MoviesConfig};
use palantarr_sdk::runtime::Plugin;
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{BrokerResponse, LibraryQuery};

const FILM: &str = "A Film (1999)/A Film (1999).mkv";
const MAKING_OF: &str = "A Film (1999)/Extras/Making Of.mkv";
const TRAILER: &str = "A Film (1999)/A Film (1999)-trailer.mp4";
const SAMPLE: &str = "A Film (1999)/Sample/sample.mkv";

fn write(lib: &Path, files: &[&str]) {
    for file in files {
        let at = lib.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, file.as_bytes()).unwrap();
    }
}

fn config(tmp: &TempDir) -> (PathBuf, MoviesConfig) {
    let lib = tmp.path().join("library");
    let cfg = MoviesConfig {
        library_root: lib.to_string_lossy().into_owned(),
        downloads_root: tmp.path().join("downloads").to_string_lossy().into_owned(),
        ..MoviesConfig::default()
    };
    (lib, cfg)
}

/// A server that answers for quality alone, and keeps what else it's asked
/// of what the files are.
async fn server() -> (FakeServer, Arc<Mutex<Vec<String>>>) {
    let server = FakeServer::start().await;
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    server.answer_broker(move |req| {
        if let Some(q) = palantarr_manager::testing::quality(req) {
            return Ok(q);
        }
        if req.capability != "file.tags" {
            kept.lock().unwrap().push(format!("{} {}", req.capability, req.payload));
        }
        Ok(BrokerResponse::default())
    });
    (server, asked)
}

async fn scan(cfg: &MoviesConfig) -> ScanSummary {
    Movies::default().scan_library_with(cfg).await.unwrap()
}

/// Each film kept, by its file, and its extras.
async fn kept() -> Vec<(Option<String>, Vec<String>)> {
    let films = Movies::default().movies.list().await.unwrap();
    let mut kept: Vec<_> =
        films.into_iter().map(|m| (m.file_path, m.extras.into_iter().map(|e| e.path).collect())).collect();
    kept.sort();
    kept
}

#[tokio::test]
async fn a_films_extras_are_its_own_and_no_films() {
    let (server, asked) = server().await;
    server
        .within(async {
            let tmp = TempDir::new("film-extras");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[FILM, MAKING_OF, TRAILER, SAMPLE]);
            let done = scan(&cfg).await;

            assert_eq!(kept().await, [(Some(FILM.into()), vec![TRAILER.into(), MAKING_OF.into(), SAMPLE.into()])]);
            assert_eq!((done.scanned_files, done.extras, done.held, done.skipped), (1, 3, 0, vec![]));
            let asked = asked.lock().unwrap().join("\n");
            for name in ["Making Of", "trailer", "sample"] {
                assert!(!asked.contains(name), "{name} was asked about: {asked}");
            }

            // Its panel shows them after the film, by kind.
            let films = Movies::default().library(LibraryQuery::default()).await.unwrap();
            let files: Vec<_> = films[0].files.iter().map(|f| (f.name.as_str(), f.kind.as_deref())).collect();
            let theirs = [(TRAILER, Some("trailer")), (MAKING_OF, Some("extra")), (SAMPLE, Some("sample"))];
            assert_eq!(files, [vec![(FILM, None)], theirs.to_vec()].concat());
            assert_eq!(films[0].asset_types, ["video/x-matroska"], "what opens the film, not its trailer");

            // One deleted is no longer its.
            std::fs::remove_file(lib.join(TRAILER)).unwrap();
            scan(&cfg).await;
            assert_eq!(kept().await, [(Some(FILM.into()), vec![MAKING_OF.into(), SAMPLE.into()])]);
        })
        .await;
}

#[tokio::test]
async fn a_film_named_as_an_extra_is_a_film() {
    let (server, _) = server().await;
    server
        .within(async {
            let tmp = TempDir::new("named-extras");
            let (lib, cfg) = config(&tmp);
            let films = [
                "Extras (2005)/Extras.mkv",
                "Sample/Sample.mkv",
                "Shorts/A Short Film (1910).mkv",
                "The Interview (2014)/The Interview (2014).mkv",
                "Trailer Park (2007).mkv",
            ];
            write(&lib, &films);
            let done = scan(&cfg).await;
            assert_eq!(kept().await, films.map(|f| (Some(f.to_owned()), vec![])));
            assert_eq!((done.scanned_files, done.extras), (5, 0));
        })
        .await;
}

/// What a scan made of an extra before it knew one.
fn as_film(id: &str, file: &str) -> MovieRecord {
    let mut film = MovieRecord { id: id.into(), status: "owned".into(), ..Default::default() };
    film.about.title = id.into();
    film.file_path = Some(file.into());
    film
}

#[tokio::test]
async fn a_film_an_earlier_scan_made_of_an_extra_goes_unless_a_person_had_a_hand_in_it() {
    let (server, _) = server().await;
    server
        .within(async {
            let tmp = TempDir::new("former-extras");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[FILM, MAKING_OF, TRAILER, SAMPLE]);
            let plugin = Movies::default();
            plugin.movies.put(&as_film("untouched", MAKING_OF)).await.unwrap();
            plugin.movies.put(&MovieRecord { monitored: true, ..as_film("monitored", TRAILER) }).await.unwrap();
            let asked = MovieRecord { asked_as: vec!["77".into()], ..as_film("asked for", SAMPLE) };
            plugin.movies.put(&asked).await.unwrap();

            let done = scan(&cfg).await;
            let films = plugin.movies.list().await.unwrap();
            let mut ids: Vec<_> =
                films.iter().filter(|m| m.file_path.as_deref() != Some(FILM)).map(|m| &m.id).collect();
            ids.sort();
            assert_eq!(ids, ["asked for", "monitored"]);
            assert_eq!(done.extras, 1, "the others stay the films a person keeps them as");
            for file in [MAKING_OF, TRAILER, SAMPLE] {
                assert!(lib.join(file).is_file(), "{file} is left where it is");
            }
        })
        .await;
}

#[tokio::test]
async fn a_film_kept_as_its_trailer_is_given_its_own_file() {
    let (server, _) = server().await;
    server
        .within(async {
            let tmp = TempDir::new("trailer-as-film");
            let (lib, cfg) = config(&tmp);
            write(&lib, &[FILM, TRAILER]);
            let mut film = MovieRecord { monitored: true, ..as_film("the-film", TRAILER) };
            (film.about.title, film.about.year) = ("A Film".into(), Some(1999));
            Movies::default().movies.put(&film).await.unwrap();
            let done = scan(&cfg).await;
            assert_eq!(kept().await, [(Some(FILM.into()), vec![TRAILER.into()])]);
            let films = Movies::default().movies.list().await.unwrap();
            assert_eq!((films[0].id.as_str(), films[0].monitored, done.skipped), ("the-film", true, vec![]));
        })
        .await;
}

#[tokio::test]
async fn a_film_removed_with_its_files_takes_its_extras_with_it() {
    let (server, _) = server().await;
    server
        .within(async {
            let tmp = TempDir::new("extras-removed");
            let (lib, cfg) = config(&tmp);
            let cfg = MoviesConfig { recycle_dir: tmp.path().join("bin").to_string_lossy().into_owned(), ..cfg };
            write(&lib, &[FILM, MAKING_OF]);
            scan(&cfg).await;
            let plugin = Movies::default();
            let film = plugin.movies.list().await.unwrap().remove(0);
            let gone = plugin.movies.remove(&Default::default(), cfg.shelves(), &film.id, true).await.unwrap();
            assert_eq!(gone.recycled.len(), 2, "{gone:?}");
            // Left there, it would be the only video in its folder: a film.
            scan(&cfg).await;
            assert_eq!(kept().await, []);
        })
        .await;
}

#[tokio::test]
async fn an_extra_a_scan_had_a_person_asked_about_is_taken_back() {
    let (server, reviewed) = palantarr_manager::testing::reviewing().await;
    server
        .within(async {
            let tmp = TempDir::new("extra-asked-about");
            let (lib, cfg) = config(&tmp);
            // Alone there, its film not come yet.
            write(&lib, &[MAKING_OF, "Alpha.mkv"]);
            assert_eq!(scan(&cfg).await.held, 2);
            reviewed.lock().unwrap().clear();

            write(&lib, &[FILM]);
            let done = scan(&cfg).await;
            assert_eq!((done.extras, done.held, done.failures), (1, 1, vec![]));
            let said = std::mem::take(&mut *reviewed.lock().unwrap());
            let said: Vec<_> = said.iter().map(|r| (r.importer.as_str(), Path::new(&r.path), r.withdrawn)).collect();
            assert_eq!(said, [("palantarr-movies", lib.join(MAKING_OF).as_path(), true)]);
            assert!(lib.join(MAKING_OF).is_file(), "the file is left where it is");

            scan(&cfg).await;
            assert!(reviewed.lock().unwrap().is_empty(), "taken back once");
        })
        .await;
}
