//! A cover taken from a title's file gives way to art made for the title,
//! whenever that's had, and a person's own picture to nothing.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use palantarr_manager::art::{Arrival, Names, Wanted};
use palantarr_manager::coverless::{self, Answer, Coverless, TRIES};
use palantarr_manager::file_tags::keep_library;
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{ArtworkRole, service};
use serde_json::{Value, json};

const FRAME: &[u8] = b"\xFF\xD8\xFF\xE0 a frame";
const MADE_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 made for it";
const MADE_PNG: &[u8] = b"\x89PNG\r\n\x1a\n made for it";
const OWN: &[u8] = b"\xFF\xD8\xFF\xE0 someone's own";
const COVER: Names = Names { own: &["poster"], folder: &["poster"] };
const BACKDROP: Names = Names { own: &["fanart"], folder: &["fanart"] };
const FILE: &str = "Kestrel/Kestrel.mkv";

/// What a source says when asked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    Has,
    None,
    Fails,
    /// For this title alone.
    ItemFails,
}

/// A title in a library, and the sources it's asked of: one with art made
/// for titles, one taking it from their files.
struct Shelf {
    tmp: TempDir,
    server: FakeServer,
    /// What each says, the made-for-it one first.
    says: Arc<Mutex<[Says; 2]>>,
    title: Coverless,
}

impl Shelf {
    async fn new(made: &'static [u8]) -> Self {
        let (tmp, server) = (TempDir::new("frames"), FakeServer::start().await);
        std::fs::create_dir_all(tmp.path().join("Kestrel")).unwrap();
        std::fs::write(tmp.path().join(FILE), "a video").unwrap();
        let says = Arc::new(Mutex::new([Says::None, Says::Has]));
        let now = says.clone();
        server.answer_providers(|capability, _| match capability {
            service::ARTWORK => vec!["frames".into(), "catalogue".into()],
            _ => vec![],
        });
        // The one taking frames is before it, in the admin's order.
        server.answer_broker(move |_| {
            let [made, frame] = *now.lock().unwrap();
            let (mut answers, mut failures) = (vec![], vec![]);
            for (plugin, says, from_file) in [("frames", frame, true), ("catalogue", made, false)] {
                let payload = match says {
                    Says::Has => {
                        json!([{ "roles": { "cover": format!("plugin-image:{plugin}") }, "from_file": from_file }])
                    }
                    Says::None => json!([{}]),
                    Says::ItemFails => json!([{ "error": "busy", "from_file": from_file }]),
                    Says::Fails => {
                        failures.push(json!({ "plugin": plugin, "error": "down" }));
                        continue;
                    }
                };
                answers.push(json!({ "plugin": plugin, "payload": payload }));
            }
            Ok(serde_json::from_value::<palantarr_sdk::BrokerResponse>(
                json!({ "answers": answers, "failures": failures }),
            )
            .unwrap())
        });
        server.image("frames", "frames", "image/jpeg", FRAME);
        server.image("catalogue", "catalogue", "image/jpeg", made);
        let title = Coverless {
            id: "1".into(),
            title: "Kestrel".into(),
            external_ids: [("ref".to_owned(), "1".to_owned())].into(),
            file: FILE.into(),
            dir: "Kestrel".into(),
            wanted: Wanted { role: ArtworkRole::Cover, name: "poster".into(), there: vec!["poster".into()] },
            art: None,
        };
        Shelf { tmp, server, says, title }
    }

    fn lib(&self) -> &Path {
        self.tmp.path()
    }

    fn at(&self, name: &str) -> PathBuf {
        self.lib().join("Kestrel").join(name)
    }

    fn say(&self, made: Says, frame: Says) {
        *self.says.lock().unwrap() = [made, frame];
    }

    /// The title found to go by `id`, as when its match was corrected.
    fn identified(&mut self, id: &str) {
        self.title.external_ids = [("ref".to_owned(), id.to_owned())].into();
    }

    /// Its pictures now, by name.
    fn pictures(&self) -> BTreeMap<String, Vec<u8>> {
        let all = std::fs::read_dir(self.lib().join("Kestrel")).unwrap().flatten();
        let named = all.map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()));
        named.filter(|(name, _)| name.starts_with("poster")).collect()
    }

    fn holds(&self, name: &str, bytes: &[u8]) -> bool {
        self.pictures() == BTreeMap::from([(name.to_owned(), bytes.to_vec())])
    }

    /// Scans once: its files kept, and it asked about if it's to be.
    async fn scan(&mut self) -> Option<Answer> {
        let files = ["Kestrel.mkv", "Kestrel 2.mkv"].map(|f| self.at(f)).into_iter().filter(|f| f.is_file());
        let files = files.map(|f| format!("Kestrel/{}", f.file_name().unwrap().to_string_lossy())).collect();
        self.title.art = self.pictures().keys().next().map(|name| format!("Kestrel/{name}"));
        let (server, lib, title) = (&self.server, self.tmp.path(), self.title.clone());
        server
            .within(async {
                keep_library(lib, files).await.unwrap();
                let mut asking =
                    coverless::ask("a-manager", "a-type", &lib.to_string_lossy(), vec![title]).await.unwrap();
                let answer = asking.next().await.map(Result::unwrap);
                assert!(asking.next().await.is_none());
                answer
            })
            .await
    }

    /// Its file, imported from `downloads`.
    async fn import(&self, downloads: &Path) -> Option<String> {
        let (downloads, lib) = (downloads.to_string_lossy().into_owned(), self.lib().to_string_lossy().into_owned());
        let src = Path::new(&downloads).join("Kestrel.1998/Kestrel.1998.mkv");
        let arrival = Arrival {
            media_type: "a-type",
            external_ids: &self.title.external_ids,
            src: &src,
            downloads_root: &downloads,
            library_root: &lib,
            placed: FILE,
        };
        let settled = self.server.within(arrival.settled(&COVER, &BACKDROP)).await;
        assert_eq!(settled.problem, None);
        settled.art
    }
}

const SAYS: [Says; 4] = [Says::Has, Says::None, Says::Fails, Says::ItemFails];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Beside {
    Nothing,
    Ours,
    Someones,
}

/// Whatever each source says and whatever's there, scanned or imported: art
/// made for the title wins once it's had, and someone's own never changes.
#[tokio::test]
async fn made_for_it_art_always_wins_and_someones_own_never_changes() {
    let whats_there = [Beside::Nothing, Beside::Ours, Beside::Someones];
    let all = SAYS.iter().flat_map(|m| SAYS.iter().map(move |f| (*m, *f)));
    for ((made, frame), beside) in all.flat_map(|s| whats_there.map(|b| (s, b))) {
        for (bytes, name) in [(MADE_JPEG, "poster.jpg"), (MADE_PNG, "poster.png")] {
            for import in [false, true] {
                let case = format!("{made:?}, {frame:?}, {beside:?}, {name}, {import}");
                let mut shelf = Shelf::new(bytes).await;
                match beside {
                    Beside::Nothing => {}
                    Beside::Ours => {
                        shelf.scan().await.unwrap();
                        assert!(shelf.holds("poster.jpg", FRAME), "{case}");
                        shelf.identified("2");
                    }
                    Beside::Someones => std::fs::write(shelf.at("poster.jpg"), OWN).unwrap(),
                }
                shelf.say(made, frame);
                for scan in 1..=TRIES {
                    match import {
                        true => drop(shelf.import(Path::new("downloads")).await),
                        false => drop(shelf.scan().await),
                    }
                    let failed = matches!(made, Says::Fails | Says::ItemFails)
                        // Whose failure it is, frames or not, isn't known.
                        || (made != Says::Has && frame == Says::Fails);
                    let framed = frame == Says::Has && !import && (!failed || scan == TRIES);
                    let there = shelf.pictures();
                    match (beside, made) {
                        (Beside::Someones, _) => assert!(shelf.holds("poster.jpg", OWN), "{case}"),
                        (_, Says::Has) => assert!(shelf.holds(name, bytes), "{case}: {there:?}"),
                        (Beside::Ours, _) => assert!(shelf.holds("poster.jpg", FRAME), "{case}: {there:?}"),
                        _ if framed => assert!(shelf.holds("poster.jpg", FRAME), "{case}, scan {scan}: {there:?}"),
                        _ => assert!(there.is_empty(), "{case}, scan {scan}: {there:?}"),
                    }
                }
                // It's had at last, and the title's match corrected.
                shelf.say(Says::Has, frame);
                shelf.identified("3");
                shelf.scan().await;
                match beside {
                    Beside::Someones => assert!(shelf.holds("poster.jpg", OWN), "{case}"),
                    _ => assert!(shelf.holds(name, bytes), "{case}: {:?}", shelf.pictures()),
                }
                assert_eq!(shelf.scan().await, None, "{case}: it's settled");
            }
        }
    }
}

#[tokio::test]
async fn a_frame_is_asked_about_once_and_again_on_the_same_terms() {
    let mut shelf = Shelf::new(MADE_PNG).await;
    let first = shelf.scan().await.unwrap();
    assert_eq!(first.art.as_deref(), Some("Kestrel/poster.jpg"));
    assert_eq!(shelf.scan().await, None, "nothing's new");
    // A catalogue that didn't have it: asked again once there's another.
    shelf.say(Says::Has, Says::Has);
    assert_eq!(shelf.scan().await, None);
    shelf.server.answer_providers(|_, _| ["frames", "catalogue", "another"].map(str::to_owned).to_vec());
    assert_eq!(shelf.scan().await.unwrap().art.as_deref(), Some("Kestrel/poster.png"));
    assert!(shelf.holds("poster.png", MADE_PNG), "the frame's gone");
}

/// Changed by a byte, or another picture altogether, it's someone's.
#[tokio::test]
async fn a_frame_someone_edited_or_replaced_is_theirs() {
    for theirs in [&[FRAME, b"!"].concat()[..], OWN] {
        let mut shelf = Shelf::new(MADE_PNG).await;
        shelf.scan().await.unwrap();
        std::fs::write(shelf.at("poster.jpg"), theirs).unwrap();
        shelf.say(Says::Has, Says::Has);
        shelf.identified("2");
        shelf.scan().await;
        assert!(shelf.holds("poster.jpg", theirs), "{:?}", shelf.pictures());
        shelf.import(Path::new("downloads")).await;
        assert!(shelf.holds("poster.jpg", theirs), "{:?}", shelf.pictures());
    }
}

#[tokio::test]
async fn a_frame_gives_way_to_a_picture_someone_puts_beside_it() {
    let mut shelf = Shelf::new(MADE_JPEG).await;
    shelf.scan().await.unwrap();
    std::fs::write(shelf.at("poster.png"), MADE_PNG).unwrap();
    assert_eq!(shelf.scan().await.unwrap().art.as_deref(), Some("Kestrel/poster.png"));
    assert!(shelf.holds("poster.png", MADE_PNG));
}

/// Its file replaced, by another of its name or not, a frame is ours still.
#[tokio::test]
async fn a_frame_is_still_known_once_its_file_is_another() {
    for renamed in [false, true] {
        let mut shelf = Shelf::new(MADE_PNG).await;
        shelf.scan().await.unwrap();
        match renamed {
            false => std::fs::write(shelf.at("Kestrel.mkv"), "a better video").unwrap(),
            true => {
                std::fs::rename(shelf.at("Kestrel.mkv"), shelf.at("Kestrel 2.mkv")).unwrap();
                shelf.title.file = "Kestrel/Kestrel 2.mkv".into();
            }
        }
        shelf.scan().await;
        assert!(shelf.holds("poster.jpg", FRAME), "kept, with none made for it");
        shelf.say(Says::Has, Says::Has);
        shelf.identified("2");
        shelf.scan().await.unwrap();
        assert!(shelf.holds("poster.png", MADE_PNG), "{renamed}: {:?}", shelf.pictures());
    }
}

#[tokio::test]
async fn a_frame_gives_way_to_the_cover_its_next_download_came_with() {
    let mut shelf = Shelf::new(MADE_JPEG).await;
    shelf.scan().await.unwrap();
    let downloads = TempDir::new("frames-downloads");
    let came = downloads.path().join("Kestrel.1998");
    std::fs::create_dir_all(&came).unwrap();
    std::fs::write(came.join("Kestrel.1998.mkv"), "a video").unwrap();
    std::fs::write(came.join("poster.png"), MADE_PNG).unwrap();
    assert_eq!(shelf.import(downloads.path()).await.as_deref(), Some("Kestrel/poster.png"));
    assert!(shelf.holds("poster.png", MADE_PNG), "{:?}", shelf.pictures());
}

/// A source whose image can't be read, or is no image, is one that failed.
#[tokio::test]
async fn an_image_that_cant_be_read_is_a_failure() {
    for bytes in [None, Some(&b"<html>busy</html>"[..])] {
        let mut shelf = Shelf::new(bytes.unwrap_or(MADE_PNG)).await;
        shelf.say(Says::Has, Says::Has);
        if bytes.is_none() {
            shelf.server.answer_broker(|_| {
                let answers: Vec<Value> = [("frames", "frames", true), ("catalogue", "gone", false)]
                    .map(|(plugin, image, from_file)| {
                        let cover = json!({ "cover": format!("plugin-image:{image}") });
                        json!({ "plugin": plugin, "payload": [{ "roles": cover, "from_file": from_file }] })
                    })
                    .into();
                Ok(serde_json::from_value(json!({ "answers": answers, "failures": [] })).unwrap())
            });
        }
        for scan in 1..=TRIES {
            let answer = shelf.scan().await.unwrap();
            assert!(answer.problems[0].contains("catalogue's Cover couldn't be read"), "{answer:?}");
            assert_eq!(answer.art.is_some(), scan == TRIES);
        }
        assert!(shelf.holds("poster.jpg", FRAME), "better than nothing");
    }
}
