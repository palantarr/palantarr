use palantarr_sdk::testing::{FakeServer, TempDir};

use super::*;

const CARD: &str = "GC/USA/Card A/01-GABC-save.gci";
const WII: &str = "Wii/title/00010000/52414243/data/save.bin";

fn put(root: &Path, file: &str, bytes: &[u8]) {
    let at = root.join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, bytes).unwrap();
}

#[test]
fn what_a_game_saved_goes_and_comes_back_and_dolphins_own_files_dont() {
    let (from, to) = (TempDir::new("dolphin-from"), TempDir::new("dolphin-to"));
    assert_eq!(packed(from.path()).unwrap(), None, "no saves yet");
    let settings = "Wii/title/00000001/00000002/data/setting.txt";
    for own in ["GC/SRAM.raw", "Wii/shared2/sys/SYSCONF", settings, "Config/x.ini"] {
        put(from.path(), own, b"its own");
    }
    assert_eq!(packed(from.path()).unwrap(), None);
    put(from.path(), CARD, b"a card's");
    put(from.path(), WII, b"a Wii game's");
    let zip = packed(from.path()).unwrap().unwrap();
    assert_eq!(packed(from.path()).unwrap().unwrap(), zip, "the same files, the same bytes");
    unpacked(zip.clone(), to.path()).unwrap();
    assert_eq!(std::fs::read(to.path().join(CARD)).unwrap(), b"a card's");
    assert_eq!(std::fs::read(to.path().join(WII)).unwrap(), b"a Wii game's");
    assert_eq!(packed(to.path()).unwrap().unwrap(), zip);
}

#[test]
fn a_zip_brought_writes_nothing_but_saves() {
    let to = TempDir::new("dolphin-brought");
    let root = to.path().join("in");
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    let names = [
        "../out.gci",
        "GC/../Card A/x.gci",
        "GC/USA/Card A/..",
        "/GC/USA/Card A/x.gci",
        "Config/Dolphin.ini",
        "Wii/title/00010000/../data/x",
        "Pipes/pad1",
        CARD,
    ];
    for name in names {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
    }
    unpacked(zip.finish().unwrap().into_inner(), &root).unwrap();
    let (mut all, mut folders) = (vec![], vec![to.path().to_owned()]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() { folders.push(path) } else { all.push(path) }
        }
    }
    assert_eq!(all, [root.join(CARD)]);
    assert!(unpacked(b"no zip".to_vec(), &root).is_err());
}

#[tokio::test]
async fn saves_are_read_back_whole_and_kept_over() {
    let server = FakeServer::start().await;
    let (host, ann) = (server.host(), server.acting_for("ann"));
    let store = host.user_store();
    let large: Vec<u8> = (0..USER_FILE_PART_BYTES + 5).map(|i| (i % 251) as u8).collect();
    ann.run(keep(&store, SAVES, "games:g", (Some("G"), None), &large)).await.unwrap();
    assert!(ann.run(read(&store, SAVES, "games:g")).await.unwrap() == Some(large));
    ann.run(keep(&store, SAVES, "games:g", (Some("G"), None), b"next")).await.unwrap();
    assert_eq!(ann.run(read(&store, SAVES, "games:g")).await.unwrap().as_deref(), Some(&b"next"[..]));

    ann.run(keep(&store, STATES, &slot_key("games:g", 2), (Some("G"), Some("GAME01.s02")), b"state")).await.unwrap();
    let taken = ann.run(take(&store)).await.unwrap();
    let names: Vec<_> = taken.docs.iter().map(|d| d.plain.as_ref().unwrap().name.clone()).collect();
    assert_eq!(names, ["G.zip", "G slot 2.sav"]);
    assert_eq!(taken.docs[1].item.as_ref().unwrap().item_id, "g");
}

#[tokio::test]
async fn one_too_large_is_refused_in_words() {
    let server = FakeServer::start().await;
    let store = server.host().user_store();
    let bytes = vec![0; usize::try_from(USER_FILE_MAX_BYTES).unwrap() + 1];
    let refused = server.acting_for("ann").run(keep(&store, STATES, "g:1:1", (None, None), &bytes)).await;
    assert!(refused.unwrap_err().to_string().contains("larger than"));
}

#[test]
fn what_is_brought_goes_to_the_games_id_here() {
    let item = |plugin: &str, id: &str| {
        Some(UserItem { plugin: plugin.into(), media_type: String::new(), item_id: id.into() })
    };
    let brought = |collection: &str, key: &str| {
        let doc = BringDoc {
            collection: collection.into(),
            key: key.into(),
            value: serde_json::json!({}),
            from: item("a", "1"),
            to: item("b", "7"),
        };
        fit(doc).map(|d| d.key).ok()
    };
    assert_eq!(brought(SAVES, "a:1").as_deref(), Some("b:7"));
    assert_eq!(brought(STATES, "a:1:3").as_deref(), Some("b:7:3"));
    assert_eq!(brought("other", "a:1"), None);
}
