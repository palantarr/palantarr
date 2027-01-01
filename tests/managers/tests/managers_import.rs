//! A manager's download that finishes as a folder, through a real server:
//! the client's event reaches it by its subscriptions, and what the folder
//! holds is imported, its sample left behind. (A test file of its own: the
//! managers' folders come from the environment.)
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use palantarr_file_ops::fs::files_under;
use palantarr_sdk::testing::eventually;
use palantarr_sdk::{env_name, runtime::Plugin, testing::TempDir};
use palantarr_stack_tests::{Server, managers::Feeds};

/// A folder `name` in a new downloads folder, holding `files`; `manager`
/// (run with that folder and a new library) told it finished. The files
/// its library then holds.
async fn finish_folder<P: Plugin>(manager: P, media_type: &str, name: &str, files: &[(&str, usize)]) -> Vec<PathBuf> {
    let id = manager.manifest().id;
    let (library, downloads) = (TempDir::new(&format!("{id}-lib")), TempDir::new(&format!("{id}-dl")));
    // SAFETY: set before this manager (their only reader) starts; each
    // test's manager reads its own.
    unsafe {
        std::env::set_var(env_name(&id, "libraryRoot"), library.path());
        std::env::set_var(env_name(&id, "downloadsRoot"), downloads.path());
    }
    let folder = downloads.path().join(name);
    std::fs::create_dir_all(&folder).unwrap();
    for (file, size) in files {
        std::fs::write(folder.join(file), vec![0u8; *size]).unwrap();
    }
    let s = Server::start(None, false).await;
    s.run(palantarr_plugin_palantarr_quality::Quality).await;
    s.run(manager).await;
    let client = s.serve(Feeds::default()).await;
    Feeds::finish(&client, media_type, &folder).await;
    // Imported: something held, and nothing still being written (a copy
    // lands under a temporary name, then is renamed).
    eventually(
        || async { files_under(library.path(), usize::MAX) },
        |held| !held.is_empty() && !names(held).iter().any(|n| n.contains(".palantarr-tmp-")),
    )
    .await
}

fn names(files: &[PathBuf]) -> Vec<String> {
    files.iter().map(|f| Path::new(f).file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[tokio::test]
async fn a_film_downloaded_as_a_folder_is_imported() {
    let release = "The.Matrix.1999.1080p.BluRay.x265-GRP";
    let held = finish_folder(
        palantarr_plugin_palantarr_movies::Movies::default(),
        "movie",
        release,
        &[(&format!("{release}.mkv"), 2000), ("sample.mkv", 10), ("info.nfo", 5)],
    )
    .await;
    assert_eq!(held.len(), 1, "{held:?}");
    assert!(names(&held)[0].ends_with(".mkv") && !names(&held)[0].contains("sample"), "{held:?}");
    // Filed by the film's title, though the client calls it by its release name.
    assert!(names(&held)[0].starts_with("The Matrix (1999) "), "{held:?}");
}

#[tokio::test]
async fn a_game_downloaded_as_a_folder_is_imported() {
    let held = finish_folder(
        palantarr_plugin_palantarr_games::Games::default(),
        "game",
        "Hades.II-GOG",
        &[("Hades II.zip", 2000), ("readme.txt", 5)],
    )
    .await;
    // The game, and nothing else of the download; the system's gamelist.xml
    // (its art and details) may be written beside it.
    let games: Vec<String> = names(&held).into_iter().filter(|n| n != "gamelist.xml").collect();
    assert_eq!(games, ["Hades II.zip"], "{held:?}");
}
