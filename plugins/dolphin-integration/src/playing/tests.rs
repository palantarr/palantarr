// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::{
    AssetRole, MediaAsset,
    testing::{FakeServer, TempDir},
};
use palantarr_session_program::testing::{end, put, saying, silent, title_of, words};

use super::*;

/// Title "Alpha", its one file with `bytes`, on no volume here.
fn served(server: &FakeServer, name: &str, bytes: &[u8]) -> FromPlugin<ItemRef> {
    let item = title_of(server, &[name]);
    let asset = MediaAsset::new("a1", AssetRole::Primary, name, "application/octet-stream");
    server.hold_files(item.clone(), vec![asset], &[bytes]);
    item
}

async fn found(server: &FakeServer, item: &FromPlugin<ItemRef>, root: &Path) -> Result<Game, String> {
    let acting = server.acting_for("ada");
    server.within(game(item, Console::Wii, root, &acting)).await.map_err(|e| e.to_string())
}

/// A session of `game`, and what's to run it.
async fn session(server: &FakeServer, game: Game, tmp: &TempDir) -> (Playing, Start, Arc<Open>) {
    let open = Arc::<Open>::default();
    let claim = open.claim(&game.key).await.unwrap();
    let package = Arc::new(Package::new(tmp.path().join("dolphin")));
    let (playing, start) = Playing::new(game, claim, package, server.acting_for("ada"));
    (playing, start, open)
}

#[tokio::test]
async fn a_game_is_opened_on_its_volume_or_else_read_into_the_sessions_folder() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-game"));
    put(tmp.path(), "wii/Alpha.rvz", b"alpha");
    let here = found(&server, &title_of(&server, &["Alpha.rvz"]), tmp.path()).await.unwrap_or_else(|e| panic!("{e}"));
    let (_playing, start, _) = session(&server, here, &tmp).await;
    let opened = start.run.file(tmp.path()).await.unwrap();
    assert_eq!(opened, tmp.path().join("wii/Alpha.rvz").canonicalize().unwrap());

    let away = served(&server, "Beta.DOL", b"a program");
    let away = found(&server, &away, tmp.path()).await.unwrap_or_else(|e| panic!("{e}"));
    let (_playing, start, _) = session(&server, away, &tmp).await;
    let read = start.run.file(tmp.path()).await.unwrap();
    assert_eq!(read, tmp.path().join("game.dol"));
    assert_eq!(std::fs::read(read).unwrap(), b"a program");
    server.refuse_kept(Some("assets"));
    assert!(start.run.file(tmp.path()).await.is_err(), "nor a part of it");
}

#[tokio::test]
async fn why_a_title_has_no_game_to_play_is_said() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-none"));
    let why = async |file: &str| found(&server, &title_of(&server, &[file]), tmp.path()).await.err().unwrap();
    assert!(why("Alpha.zip").await.contains("Alpha has no file Dolphin plays"));
    let neither = why("Alpha.iso").await;
    assert!(neither.contains("isn't in") && neither.contains("can't be read through the server"), "{neither}");
}

#[tokio::test]
async fn a_session_that_cant_start_says_why_and_lets_its_game_go() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-start"));
    server.refuse_file_sets(true);
    let game = found(&server, &served(&server, "Beta.dol", b"x"), tmp.path()).await.unwrap_or_else(|e| panic!("{e}"));
    let key = game.key.clone();
    let (playing, start, open) = session(&server, game, &tmp).await;
    server.within(async { start.run() }).await;
    let end = end(|| playing.ended()).await;
    assert!(end.failed && end.message.contains("approve"), "{}", end.message);
    assert!(open.claim(&key).await.is_ok());
}

#[tokio::test]
async fn it_gets_dolphin_and_the_game_ready_and_says_the_player_isnt_here() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-play"));
    for file in package::set().files {
        server.set_file(package::SET, &file.path, b"bytes");
        server.set_file_arrives(package::SET, &file.path, None);
    }
    put(tmp.path(), &format!("dolphin/{}/{}", package::VERSION, package::RUNS), b"");
    let game = found(&server, &served(&server, "Beta.dol", b"x"), tmp.path()).await.unwrap_or_else(|e| panic!("{e}"));
    let (playing, start, _) = session(&server, game, &tmp).await;
    server.within(async { start.run() }).await;
    let end = end(|| playing.ended()).await;
    assert!(end.failed && end.message.contains("Dolphin didn't start"), "{}", end.message);
}

#[tokio::test]
async fn what_dolphin_says_ends_the_session_or_its_closing_does() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-follow"));
    let game =
        async || found(&server, &served(&server, "Beta.dol", b"x"), tmp.path()).await.unwrap_or_else(|e| panic!("{e}"));
    let follow = async |line: Option<&str>, close: bool| {
        let (playing, start, _) = session(&server, game().await, &tmp).await;
        let folder = Folder::new("dolphin-follow").unwrap();
        let Start { run, commands, over, chosen, _claim } = start;
        let of = (run.game.key.as_str(), run.game.title.as_str());
        let host = server.host();
        let keeping = Keeping::new(&host, of, folder.path().join("user"), run.stage.clone(), run.acting.clone());
        let said = |line: &str| if line.is_empty() { Vec::new() } else { words(line) };
        let child = line.map_or_else(|| silent(&folder), |line| saying(&said(line), &folder));
        let mut child = child.unwrap();
        let playing = (!close).then_some(playing);
        let end = run.follow(&mut child, commands, over, &keeping, chosen).await;
        drop(playing);
        end
    };
    assert_eq!(follow(Some("failed No disc"), false).await, End::failed("No disc"));
    assert_eq!(follow(Some("ended Done"), false).await, End::over("Done"));
    assert!(follow(Some("loading"), false).await.message.contains("start the game again"));
    assert_eq!(follow(None, true).await, End::over("Closed"), "killed when it doesn't stop");
    assert_eq!(follow(Some(""), true).await, End::over("Closed"), "it stopped as asked");
}

#[tokio::test]
async fn without_the_player_the_check_fails() {
    let said = check().await;
    assert!(!said.ok && said.message.contains("container image only"), "{}", said.message);
}

#[tokio::test(start_paused = true)]
async fn a_game_is_one_session_of_a_users_at_once_and_is_waited_for_as_it_closes() {
    let open = Arc::<Open>::default();
    let claim = open.claim("one").await.unwrap();
    let other = open.claim("other").await;
    assert!(other.is_ok(), "another game may be open");
    let refused = open.claim("one").await.err().unwrap();
    assert!(refused.to_string().contains("already"));
    let (again, ()) = tokio::join!(open.claim("one"), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        drop(claim);
    });
    assert!(again.is_ok());
}

#[test]
fn the_steps_the_program_says_have_words() {
    let player = include_str!("../../player/player.c");
    let says = player.split("say(\"").skip(1).filter_map(|s| s.split('"').next());
    let says: Vec<&str> = says.collect();
    assert!(!says.is_empty() && says.iter().all(|s| step_of(s).is_some()), "{says:?}");
}
