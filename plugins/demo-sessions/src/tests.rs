// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_sdk::{FrameKind, FromPlayer, SessionPlace, SessionSize, ToPlayer, choice_problems, runtime::SessionOut};

use super::*;

fn asked(id: &str) -> SessionRequest {
    SessionRequest {
        viewer: "screen".into(),
        item: FromPlugin { plugin: "demo-sessions".into(), item: ItemRef::new(SCREEN, id) },
        size: Some(SessionSize { width: 800, height: 600 }),
        ends_after_secs: 90,
        place: None,
    }
}

async fn started(p: &DemoSessions, id: &str) -> (String, SessionInputs) {
    match p.start_session(asked(id)).await.unwrap() {
        SessionStart::Started { id, inputs } => (id, inputs),
        other => panic!("{other:?}"),
    }
}

fn hello(pictures: &[&str]) -> FromPlayer {
    FromPlayer::Hello {
        pictures: pictures.iter().map(|&p| p.to_owned()).collect(),
        sounds: vec!["pcm".into()],
        size: SessionSize { width: 640, height: 480 },
    }
}

/// The codec said, and the first picture after it.
async fn first(stream: &mut SessionStream) -> (String, Vec<u8>) {
    let mut codec = String::new();
    loop {
        match stream.to_player.recv().await.expect("still open") {
            SessionOut::Say(ToPlayer::Picture { codec: said, .. }) => codec = said,
            SessionOut::Frame(f) if f.kind == FrameKind::Picture => {
                assert!(f.alone);
                return (codec, f.data);
            }
            _ => {}
        }
    }
}

#[tokio::test]
async fn it_lists_its_screens_and_its_viewer_opens_them() {
    let p = DemoSessions::default();
    let m = p.manifest();
    assert_eq!(m.problems(), Vec::<String>::new());
    assert!(m.name.contains("Demo") && m.media_types.iter().all(|t| t.name.contains("demo")));
    let items = p.library(LibraryQuery::default()).await.unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.title.ends_with("(demo)") && m.viewers[0].accepts == i.asset_types));
    assert!(p.doc_file("README.md").is_some() && p.doc_file("operating.md").is_some());
    for i in items {
        assert!(Shows::of(&i.id).is_some(), "{} opens", i.id);
    }
}

#[tokio::test]
async fn the_test_picture_is_video_where_it_plays_and_stills_elsewhere() {
    let p = DemoSessions::default();
    let (id, inputs) = started(&p, "test-picture").await;
    assert_eq!(inputs, SessionInputs::default());
    for (plays, codec) in [(vec!["h264", "vp9", "png"], "vp09.00.21.08"), (vec!["png"], "png")] {
        let mut stream = p.session_stream(&id).await.unwrap();
        stream.from_player.send(hello(&plays)).await.unwrap();
        assert_eq!(first(&mut stream).await.0, codec);
    }
}

#[tokio::test]
async fn the_page_is_the_screens_size_and_a_key_ends_it() {
    let p = DemoSessions::default();
    let (id, inputs) = started(&p, "small-text").await;
    assert!(inputs.keys && inputs.pointer && inputs.pads > 0);
    let mut stream = p.session_stream(&id).await.unwrap();
    stream.from_player.send(hello(&["png"])).await.unwrap();
    let (codec, page) = first(&mut stream).await;
    let page = image::load_from_memory(&page).unwrap();
    assert_eq!((codec.as_str(), page.width(), page.height()), ("png", 640, 480));
    let e = FromPlayer::Key { code: "KeyE".into(), key: "e".into(), down: true };
    stream.from_player.send(e).await.unwrap();
    let Some(SessionOut::Say(ToPlayer::Ended { failed: false, .. })) = stream.to_player.recv().await else {
        panic!("not ended")
    };
    assert!(stream.to_player.recv().await.is_none(), "and the stream closes");
}

#[tokio::test]
async fn it_runs_so_many_at_once_and_only_what_it_lists() {
    let p = DemoSessions::default();
    assert!(p.start_session(asked("nothing")).await.is_err());
    let (id, _) = started(&p, "small-text").await;
    for _ in 1..MOST {
        started(&p, "small-text").await;
    }
    assert!(matches!(p.start_session(asked("small-text")).await.unwrap(), SessionStart::Full { .. }));
    p.end_session(&id).await.unwrap();
    assert_eq!(p.session_alive(&id).await.unwrap(), SessionState::Ended { message: None });
    assert!(p.session_stream(&id).await.is_err());
    started(&p, "small-text").await;
}

/// The next thing said that `pick` answers, whatever else comes before it.
async fn next<T>(stream: &mut SessionStream, pick: impl Fn(ToPlayer) -> Option<T>) -> T {
    loop {
        if let SessionOut::Say(said) = stream.to_player.recv().await.expect("still open")
            && let Some(found) = pick(said)
        {
            return found;
        }
    }
}

#[tokio::test]
async fn the_page_keeps_its_place_offers_choices_and_takes_text() {
    let p = DemoSessions::default();
    let place = SessionPlace { position: Some(0.2), cursor: Some("line:1".into()), finished: false };
    let asked = SessionRequest { place: Some(place), ..asked("small-text") };
    let SessionStart::Started { id, .. } = p.start_session(asked).await.unwrap() else { panic!("not started") };
    let mut stream = p.session_stream(&id).await.unwrap();
    stream.from_player.send(hello(&["png"])).await.unwrap();
    let takes = |m| matches!(m, ToPlayer::Takes { text: true, paste: true, copy: true }).then_some(());
    next(&mut stream, takes).await;
    let current = |m| match m {
        ToPlayer::Choices { groups } => {
            assert_eq!(choice_problems(&groups), None);
            groups[0].current.clone()
        }
        _ => None,
    };
    assert_eq!(next(&mut stream, current).await, "light");
    first(&mut stream).await;
    let copied = |m| if let ToPlayer::Copied { text } = m { Some(text) } else { None };
    stream.from_player.send(FromPlayer::Copy).await.unwrap();
    assert!(next(&mut stream, copied).await.starts_with("Sphinx"), "the line it was left at");
    stream.from_player.send(FromPlayer::Choose { id: "dark".into() }).await.unwrap();
    assert_eq!(next(&mut stream, current).await, "dark");
    stream.from_player.send(FromPlayer::Choose { id: "last".into() }).await.unwrap();
    let got_to = |m| if let ToPlayer::Place { place } = m { Some(place) } else { None };
    assert!(next(&mut stream, got_to).await.finished);

    // Another stream shows the page as this one left it.
    let mut again = p.session_stream(&id).await.unwrap();
    again.from_player.send(hello(&["png"])).await.unwrap();
    assert_eq!(next(&mut again, current).await, "dark");
}

#[tokio::test]
async fn the_page_reads_its_file_through_the_server_as_its_user_may() {
    let server = palantarr_sdk::testing::FakeServer::start().await;
    let item = asked("small-text").item;
    let p = DemoSessions::default();
    let files = p.assets(SCREEN, "small-text").await.unwrap().assets;
    assert_eq!(p.assets(SCREEN, "test-picture").await.unwrap().assets, []);
    let text = b"One line\nAnd another";
    server.hold_files(item.clone(), files, &[text]);
    let session = Session {
        shows: Shows::Page,
        began: Instant::now(),
        item,
        acting: server.acting_for("ada"),
        page: Mutex::default(),
    };
    let read = runtime::within(server.host(), file::read(&session)).await;
    assert_eq!(read.lines, ["One line", "And another"]);
    assert_eq!(read.how, "20 bytes through the server, the same at an address here");
    server.refuse_kept(Some("assets"));
    let refused = runtime::within(server.host(), file::read(&session)).await;
    assert!(refused.how.contains("own copy") && refused.lines.len() > 2, "{refused:?}");
}
