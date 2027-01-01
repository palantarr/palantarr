// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::runtime::SessionStream;

use super::*;
use crate::testing::{self, Program, next};

/// A stage whose program is the test: its own words are steps.
fn staged() -> (Arc<Stage>, Program) {
    let (stage, commands) = Stage::new();
    let (program, from, to) = Program::new();
    let playing = stage.clone();
    tokio::spawn(async move {
        let own = |line: &str| line.strip_prefix("step ").map(str::to_owned);
        let end = converse(&playing, to, from, commands, own, |step: String| {
            let playing = playing.clone();
            async move { playing.step(&step, None).await }
        });
        let end = end.await.unwrap_or_else(|| End::failed("it stopped"));
        playing.end(end).await;
    });
    (stage, program)
}

/// A stream of a player that takes these, what's done on it told as commands.
async fn opened(stage: &Arc<Stage>, pictures: &[&str], sounds: &[&str]) -> SessionStream {
    let shown = stage.clone();
    let show = |player| {
        tokio::spawn(async move { shown.show(player, |m| shown.ask(format!("{m:?}"))).await });
    };
    testing::opened(show, pictures, sounds).await
}

#[tokio::test]
async fn it_says_each_step_then_shows_the_program_in_what_the_player_takes() {
    let (stage, mut program) = staged();
    let mut stream = opened(&stage, &["vp9", "h264", "jpeg"], &["opus", "pcm"]).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("h264", "opus"));
    program.words("no words known here").await;
    program.words("step Reading").await;
    let SessionOut::Say(ToPlayer::Progress { step, .. }) = next(&mut stream).await else { panic!("no step") };
    assert_eq!(step, "Reading");

    program.say(1, 5, b"for the stream before").await;
    program.words("picture avc1.4D402A 1920 1080").await;
    program.say(1, 9, b"one").await;
    program.words("sound opus 48000 2").await;
    program.say(2, 10, b"two").await;
    let SessionOut::Say(ToPlayer::Picture { codec, size }) = next(&mut stream).await else { panic!("no picture") };
    assert_eq!((codec.as_str(), size.width, size.height), ("avc1.4D402A", 1920, 1080));
    let SessionOut::Frame(frame) = next(&mut stream).await else { panic!("no frame") };
    assert_eq!((frame.kind, frame.time, frame.alone, &frame.data[..]), (FrameKind::Picture, 9, true, &b"one"[..]));
    let said = next(&mut stream).await;
    assert!(
        matches!(said, SessionOut::Say(ToPlayer::Sound { ref codec, rate: 48000, channels: 2 }) if codec == "opus")
    );
    assert!(matches!(next(&mut stream).await, SessionOut::Frame(f) if f.kind == FrameKind::Sound));

    for (does, told) in [(FromPlayer::Refresh, "fresh"), (FromPlayer::Shown { time: 9 }, "shown 9")] {
        stream.from_player.send(does).await.unwrap();
        assert_eq!(program.heard().await, told);
    }
    stream.from_player.send(FromPlayer::Copy).await.unwrap();
    assert_eq!(program.heard().await, "Copy", "the rest is the plugin's");
    drop(stream);
    assert_eq!(program.heard().await, "Release", "what's held is let go");
}

#[tokio::test]
async fn a_new_stream_takes_the_place_of_the_one_before() {
    let (stage, mut program) = staged();
    let mut first = opened(&stage, &["h264"], &[]).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("h264", "silent"));
    stage.choices(vec![ChoiceGroup { label: "One".into(), ..Default::default() }]).await;
    assert!(matches!(next(&mut first).await, SessionOut::Say(ToPlayer::Choices { .. })));
    let mut second = opened(&stage, &["jpeg", "png"], &["pcm"]).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("jpeg", "pcm"));
    assert!(first.to_player.recv().await.is_none(), "closed");
    assert!(matches!(next(&mut second).await, SessionOut::Say(ToPlayer::Choices { .. })), "said to each");
    program.words("picture jpeg 720 576").await;
    assert!(matches!(next(&mut second).await, SessionOut::Say(ToPlayer::Picture { .. })));
}

#[tokio::test]
async fn why_it_ended_is_said_to_the_stream_and_to_one_opened_later() {
    let (stage, mut program) = staged();
    let mut stream = opened(&stage, &["h264"], &["opus"]).await;
    program.heard().await;
    program.words("failed It can't be read").await;
    let refused = |out| {
        let SessionOut::Say(ToPlayer::Ended { message, failed: true, .. }) = out else { panic!("{out:?}") };
        message.unwrap()
    };
    assert_eq!(refused(next(&mut stream).await), "It can't be read");
    assert!(stream.to_player.recv().await.is_none());
    assert_eq!(stage.ended(), Some(End::failed("It can't be read")));
    let mut late = opened(&stage, &["h264"], &["opus"]).await;
    assert_eq!(refused(next(&mut late).await), "It can't be read");
}

#[tokio::test]
async fn a_program_that_stops_is_said() {
    let (stage, program) = staged();
    let mut stream = opened(&stage, &["h264"], &["opus"]).await;
    drop(program);
    let SessionOut::Say(ToPlayer::Ended { failed: true, .. }) = next(&mut stream).await else { panic!("not said") };
}

#[tokio::test]
async fn what_a_program_asks_for_is_given_after_its_size() {
    let (stage, mut program) = staged();
    stage.give(b"bytes\n".to_vec()).await;
    assert_eq!((program.heard().await.as_str(), program.heard().await.as_str()), ("data 6", "bytes"));
}
