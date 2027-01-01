// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_probe::testing::{clear_units, encrypted_units, udf};
use palantarr_sdk::{
    AssetRole, FromPlayer, FromPlugin, Item, ItemFile, ItemRef, MediaAsset,
    testing::{FakeServer, TempDir},
};
use palantarr_session_program::{
    kept::Session as _,
    testing::{end, put, title_of},
};

use super::*;
use crate::input::Held;

#[test]
fn its_viewer_opens_discs_and_nothing_else() {
    let m = Vlc::default().manifest();
    assert_eq!(m.problems(), Vec::<String>::new());
    assert!(m.media_volume && m.media_types.is_empty() && m.needs[0].required);
    assert_eq!(m.viewers[0].accepts, [content_types::VIDEO_DISC]);
    assert_eq!(m.viewers[0].open, ViewerOpen::Session);
    assert!(m.settings.iter().all(|s| !s.id.to_lowercase().contains("key")), "no way to give it a key");
}

#[test]
fn a_full_plugin_says_so() {
    assert_eq!(full(1), "A disc is playing already: close it first");
    assert_eq!(full(3), "3 discs are playing already: close one first");
}

#[tokio::test]
async fn a_disc_is_found_in_its_library() {
    let tmp = TempDir::new("disc-find");
    let root = tmp.path();
    put(root, "films/Alpha (2026)/Alpha.iso", b"alpha");
    put(root, "other/Alpha (2026)/Alpha.iso", b"another");
    put(root, "films/Beta (2026)/BDMV/index.bdmv", b"i");
    let find = async |name: &str, size| disc::find(root, &ItemFile::new(name, size)).await.map_err(|e| e.to_string());
    let real = |p: &str| root.canonicalize().unwrap().join(p).canonicalize().unwrap();

    assert_eq!(find("Alpha (2026)/Alpha.iso", Some(5)).await, Ok(real("films/Alpha (2026)/Alpha.iso")));
    assert_eq!(find("Alpha (2026)/Alpha.iso", Some(7)).await, Ok(real("other/Alpha (2026)/Alpha.iso")));
    assert_eq!(find("Beta (2026)/BDMV/index.bdmv", Some(900)).await, Ok(real("films/Beta (2026)")));
    assert!(find("Gamma.iso", None).await.unwrap_err().contains("isn't in"));
    for out in ["../films/Alpha (2026)/Alpha.iso", "/etc/passwd", ""] {
        assert!(find(out, None).await.is_err(), "{out}");
    }
}

#[tokio::test]
async fn a_title_plays_from_its_volume_or_else_through_the_server() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("disc-of"));
    put(tmp.path(), "films/Alpha/Alpha.iso", b"alpha");
    let of = async |item: &FromPlugin<ItemRef>| {
        let found = server.within(disc::of(item, tmp.path(), &server.acting_for("ada"))).await;
        found.map_err(|e| e.to_string())
    };

    let here = of(&title_of(&server, &["Alpha/Alpha.iso"])).await.unwrap_or_else(|e| panic!("{e}"));
    assert!(here.served().is_none());
    let path = tmp.path().join("films/Alpha/Alpha.iso").canonicalize().unwrap();
    assert_eq!(here.argument(), path.into_os_string());

    let away = title_of(&server, &["Beta/Beta.iso"]);
    let asset = MediaAsset::new("a1", AssetRole::Primary, "Beta.iso", content_types::VIDEO_DISC);
    server.hold_files(away.clone(), vec![asset], &[b"disc bytes"]);
    let served = of(&away).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(served.argument(), "fed:10");
    assert_eq!(served.served().unwrap().read(5, 5).await.unwrap(), b"bytes");
}

#[tokio::test]
async fn why_a_title_has_no_disc_to_play_is_said() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("disc-of-none"));
    let why = async |files: &[&str]| {
        let item = title_of(&server, files);
        let found = server.within(disc::of(&item, tmp.path(), &server.acting_for("ada"))).await;
        found.err().expect("no disc").to_string()
    };
    assert!(why(&["Alpha.mkv"]).await.contains("Alpha has no disc"));
    let neither = why(&["Alpha.iso"]).await;
    assert!(neither.contains("isn't in") && neither.contains("can't be read through the server"), "{neither}");
    assert!(why(&["Alpha/BDMV/index.bdmv"]).await.contains("a disc's folder is many files"));
    let alone = disc::of(&title_of(&server, &["Alpha.iso"]), tmp.path(), &server.acting_for("ada")).await;
    assert!(alone.err().expect("no disc").to_string().contains("no server to ask"));
}

/// Told by its video: on a volume, a folder or an image, and through the server.
#[tokio::test]
async fn a_disc_that_cant_be_read_is_refused_saying_why_and_one_that_can_isnt() {
    let (server, tmp) = (FakeServer::start().await, TempDir::new("disc-look"));
    let nothing_here = TempDir::new("disc-look-away");
    let (clear, encrypted) = (clear_units(9), encrypted_units(9));
    let part = Ok(Some("Part of this disc can't be played: 1.m2ts is encrypted".to_owned()));
    let none = Err("This disc can't be played: its video is encrypted".to_owned());
    for (name, video, told) in
        [("Alpha", [&clear, &clear], Ok(None)), ("Beta", [&clear, &encrypted], part), ("Gamma", [&encrypted; 2], none)]
    {
        let files: [(&str, &[u8]); 4] = [
            ("BDMV/index.bdmv", b"i"),
            ("BDMV/STREAM/0.m2ts", video[0]),
            ("BDMV/STREAM/1.m2ts", video[1]),
            ("AACS/Unit_Key_RO.inf", b"whatever is here"),
        ];
        files.iter().for_each(|(file, bytes)| put(tmp.path(), &format!("films/{name}/{file}"), bytes));
        let image = udf(&files, true);
        put(tmp.path(), &format!("films/{name}.iso"), &image);
        let away = title_of(&server, &[&format!("{name}.iso")]);
        let asset = MediaAsset::new(name, AssetRole::Primary, format!("{name}.iso"), content_types::VIDEO_DISC);
        server.hold_files(away.clone(), vec![asset], &[&image]);
        let here = [format!("{name}/BDMV/index.bdmv"), format!("{name}.iso")].map(|f| title_of(&server, &[&f]));
        let here = here.into_iter().map(|item| (item, tmp.path(), false));
        for (item, root, served) in here.chain([(away, nothing_here.path(), true)]) {
            let found = server.within(disc::of(&item, root, &server.acting_for("ada"))).await;
            let disc = found.unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(disc.served().is_some(), served, "{name}: {}", disc.argument().display());
            assert_eq!(disc.unplayable().await, told, "{name}: {}", disc.argument().display());
        }
    }
    // What's no disc is the player's to say.
    assert_eq!(disc::Disc::Here(tmp.path().join("none.iso")).unplayable().await, Ok(None));

    let session = Playing::default();
    session.play(disc::Disc::Here(tmp.path().join("films/Gamma.iso")), None);
    let ended = end(|| session.ended()).await;
    assert!(ended.failed && !ended.retry && ended.message.contains("encrypted"), "{ended:?}");
}

/// Its player is in its image only: anywhere else says so, and plays nothing.
#[tokio::test]
async fn without_its_player_the_check_fails_and_a_session_ends_saying_why() {
    let vlc = Vlc::default();
    let player = vlc.check("player").await.unwrap();
    assert!(!player.ok && player.message.contains("container image only"), "{}", player.message);
    assert!(matches!(vlc.check("other").await, Err(PluginError::Unsupported)));

    let session = Playing::default();
    session.play(disc::Disc::Here("Alpha.iso".into()), None);
    let end = end(|| session.ended()).await;
    assert!(end.failed && end.retry && end.message.starts_with("The player didn't start: "), "{}", end.message);
}

#[test]
fn a_titles_disc_is_the_one_of_the_part_asked_for() {
    let disc = |name: &str, part: &str| ItemFile { parts: vec![part.into()], ..ItemFile::new(name, None) };
    let files = vec![disc("a.mkv", "1"), disc("b.iso", "2"), disc("c.iso", "3")];
    let item = Item { files, ..Default::default() };
    let of = |parts: &[&str]| {
        let parts: Vec<String> = parts.iter().map(|p| (*p).to_owned()).collect();
        disc::file_of(&item, &parts).map(|f| f.name.clone())
    };
    assert_eq!(of(&[]).as_deref(), Some("b.iso"));
    assert_eq!(of(&["3"]).as_deref(), Some("c.iso"));
    assert_eq!(of(&["1"]), None);
}

#[test]
fn a_press_is_one_command() {
    let mut held = Held::default();
    let key = |code: &str, down| FromPlayer::Key { code: code.into(), key: String::new(), down };
    assert_eq!(held.commands(&key("ArrowUp", true)), ["up"]);
    assert!(held.commands(&key("ArrowUp", false)).is_empty());
    assert!(held.commands(&key("KeyQ", true)).is_empty());

    let point = |x, buttons| FromPlayer::Pointer { x, y: 0.5, buttons };
    assert_eq!(held.commands(&point(0.25, 0)), ["pointer 0.25000 0.50000 0"]);
    assert_eq!(held.commands(&point(1.5, 1)), ["pointer 1.00000 0.50000 1"]);
    assert_eq!(held.commands(&point(0.5, 2)), ["popup"]);
    assert_eq!(held.commands(&point(0.5, 2)), ["pointer 0.50000 0.50000 0"], "held, not pressed again");

    let pad = |index, down: &[usize], axes: &[f64]| FromPlayer::Pad {
        index,
        buttons: (0..17).map(|b| f64::from(u8::from(down.contains(&b)))).collect(),
        axes: axes.to_vec(),
    };
    assert_eq!(held.commands(&pad(0, &[0], &[0.0, 0.0])), ["ok"]);
    assert!(held.commands(&pad(0, &[0], &[0.1, 0.0])).is_empty());
    assert_eq!(held.commands(&pad(0, &[], &[0.0, 0.9])), ["down"]);
    assert!(held.commands(&pad(0, &[], &[0.0, 0.5])).is_empty(), "not let go yet");
    assert!(held.commands(&pad(0, &[], &[0.0, 0.0])).is_empty());
    assert_eq!(held.commands(&pad(0, &[], &[0.0, -0.9])), ["up"]);
    assert_eq!(held.commands(&pad(1, &[15], &[])), ["right"], "each pad's own");
    assert!(held.commands(&pad(PADS_PAST, &[0], &[])).is_empty());
    held.commands(&FromPlayer::Release);
    assert_eq!(held.commands(&pad(1, &[15], &[])), ["right"], "pressed anew");
}

const PADS_PAST: u8 = input::PADS;
