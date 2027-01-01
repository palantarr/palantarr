// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::{
    AssetRole, FromPlugin, ItemRef, MediaAsset, content_types,
    runtime::{SessionOut, SessionStream},
    testing::FakeServer,
};
use palantarr_session_program::testing::{self, Program, next};

use super::*;

/// What of the disc can't be played.
const PART: &str = "Part of it can't";

/// A session whose player program is the test.
fn playing() -> (Playing, Program) {
    playing_disc(None)
}

/// [`playing`], its disc `served` through the server.
fn playing_disc(served: Option<FileReader>) -> (Playing, Program) {
    let session = Playing::default();
    let (commands, over) = session.waiting.locked().take().unwrap();
    let (program, from, to) = Program::new();
    let stage = session.stage.clone();
    tokio::spawn(async move {
        tokio::select! {
            end = follow(&stage, to, from, commands, served.as_ref(), Some(PART)) => stage.end(end).await,
            _ = over => {}
        }
    });
    (session, program)
}

async fn opened(session: &Playing, pictures: &[&str], sounds: &[&str]) -> SessionStream {
    testing::opened(|player| session.show(player), pictures, sounds).await
}

#[tokio::test]
async fn it_says_each_step_and_a_key_is_its_command() {
    let (session, mut program) = playing();
    let mut stream = opened(&session, &["h264"], &["opus"]).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("h264", "opus"));
    program.words("reading").await;
    let SessionOut::Say(ToPlayer::Progress { step, .. }) = next(&mut stream).await else { panic!("no step") };
    assert_eq!(step, "Reading the disc. Part of it can't", "said until there's a picture");
    let key = FromPlayer::Key { code: "Enter".into(), key: "Enter".into(), down: true };
    stream.from_player.send(key).await.unwrap();
    assert_eq!(program.heard().await, "ok");
}

#[tokio::test]
async fn a_player_that_stops_is_said_and_one_whose_session_ends_is_let_go() {
    let (session, program) = playing();
    let mut stream = opened(&session, &["h264"], &["opus"]).await;
    drop(program);
    let SessionOut::Say(ToPlayer::Ended { message, failed: true, .. }) = next(&mut stream).await else {
        panic!("not said")
    };
    let message = message.unwrap();
    assert!(message.contains("stopped") && message.ends_with(". Part of it can't"), "{message}");

    let (session, mut program) = playing();
    drop(session);
    assert!(program.heard.next_line().await.unwrap().is_none(), "its commands end");
}

#[tokio::test]
async fn its_place_and_choices_are_said_and_the_choices_again_on_each_stream() {
    let (session, mut program) = playing();
    let mut stream = opened(&session, &["h264"], &["opus"]).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("h264", "opus"));
    program.words("choices\nsubtitle -1 1 Disable\nsubtitle 9 0 French\n").await;
    program.words("at 0 30000 1000").await;
    program.words("at 1 600000 60000").await;
    program.words("at 1 600000 60500").await;
    program.words("at 1 600000 63000").await;
    let groups = |out| {
        let SessionOut::Say(ToPlayer::Choices { groups }) = out else { panic!("{out:?}") };
        groups
    };
    let offered = groups(next(&mut stream).await);
    assert_eq!(offered[1].current.as_deref(), Some("subtitle:-1"));
    for position in [0.1, 0.105] {
        let out = next(&mut stream).await;
        assert!(
            matches!(&out, SessionOut::Say(ToPlayer::Place { place }) if place.position == Some(position)),
            "{out:?}"
        );
    }
    for id in ["subtitle:7", "subtitle:9", "menu"] {
        stream.from_player.send(FromPlayer::Choose { id: id.into() }).await.unwrap();
    }
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("subtitle 9", "menu"));

    let mut second = opened(&session, &["h264"], &["opus"]).await;
    assert_eq!(groups(next(&mut second).await), offered);
}

#[tokio::test]
async fn a_disc_on_no_volume_is_read_through_the_server_as_the_player_asks() {
    let server = FakeServer::start().await;
    let item = FromPlugin { plugin: "shelf".into(), item: ItemRef::new("film", "a") };
    let asset = MediaAsset::new("0", AssetRole::Primary, "Alpha.iso", content_types::VIDEO_DISC);
    server.hold_files(item.clone(), vec![asset.clone()], &[b"a disc's bytes\n"]);
    let read = FileReader::open(server.host(), server.acting_for("ada"), item, asset).await.unwrap();
    let (session, mut program) = playing_disc(Some(read));
    program.words("read 2 4").await;
    assert_eq!(program.heard().await, "data 4");
    program.words("read 9 6").await;
    assert_eq!(program.heard().await, "discdata 6");
    assert_eq!(program.heard().await, "bytes");
    program.words("read 15 4").await;
    let mut late = opened(&session, &["h264"], &["opus"]).await;
    let SessionOut::Say(ToPlayer::Ended { failed: true, .. }) = next(&mut late).await else { panic!("not refused") };
}
