//! What becomes of a title only scanned that has no cover, for each manager
//! whose files a source may take one from to be held to.

use std::path::Path;
use std::sync::{Arc, Mutex};

use palantarr_sdk::testing::FakeServer;
use palantarr_sdk::{ArtworkLookup, BrokerAnswer, BrokerResponse, LibraryQuery, service};
use serde_json::json;

use crate::{Config, Requestable as _, Scans};

/// The source that takes covers from files, and the plugin id's image of one.
pub const FROM_FILES: &str = "from-files";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 a frame";
/// What [`made_for_it`] has.
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n made for it";

/// The titles artwork was asked for, in order.
pub type Lookups = Arc<Mutex<Vec<ArtworkLookup>>>;

/// A server with one artwork source, taking covers from titles' files: has
/// one for each asked about once `has` says so.
pub async fn from_files(has: Arc<Mutex<bool>>) -> (FakeServer, Lookups) {
    let server = FakeServer::start().await;
    let lookups = Lookups::default();
    let seen = lookups.clone();
    server.answer_providers(|capability, _| match capability {
        service::ARTWORK => vec![FROM_FILES.into()],
        _ => vec![],
    });
    server.answer_broker(move |asked| {
        if asked.capability != service::ARTWORK {
            return Ok(super::quality(asked).unwrap_or_default());
        }
        let items: Vec<ArtworkLookup> = serde_json::from_value(asked.payload["items"].clone()).expect("lookups");
        seen.lock().expect("the lookups").extend(items);
        let payload = match *has.lock().expect("whether it has one") {
            true => json!([{ "roles": { "cover": "plugin-image:still" }, "from_file": true }]),
            false => json!([{}]),
        };
        Ok(BrokerResponse { answers: vec![BrokerAnswer { plugin: FROM_FILES.into(), payload }], failures: vec![] })
    });
    server.image(FROM_FILES, "still", "image/jpeg", JPEG);
    (server, lookups)
}

/// Has `server`'s sources answer art made for a title, a PNG, beside what's
/// taken from its file.
pub fn made_for_it(server: &FakeServer) {
    server.answer_broker(|asked| {
        let of = |plugin: &str, image: &str, from_file: bool| BrokerAnswer {
            plugin: plugin.into(),
            payload: json!([{ "roles": { "cover": format!("plugin-image:{image}") }, "from_file": from_file }]),
        };
        let answers = vec![of(FROM_FILES, "still", true), of("a-catalogue", "made", false)];
        Ok(match asked.capability.as_str() {
            service::ARTWORK => BrokerResponse { answers, failures: vec![] },
            _ => super::quality(asked).unwrap_or_default(),
        })
    });
    server.image("a-catalogue", "made", "image/png", PNG);
}

/// `file` (relative to `cfg`'s library, one title's), only ever scanned: its
/// title's cover is asked for once, naming the title, and again when the
/// file changes; the one found is kept at `cover`, a JPEG, and is the
/// title's until there's one made for it.
pub async fn a_scanned_title_with_no_cover_is_asked_for_once<M: Scans>(
    manager: &M,
    cfg: &Config<M>,
    [file, cover]: [&str; 2],
) {
    let has = Arc::new(Mutex::new(false));
    let (server, lookups) = from_files(has.clone()).await;
    let at = |file: &str| Path::new(&cfg.library_root).join(file);
    let asked = || lookups.lock().expect("the lookups").len();
    server
        .within(async {
            std::fs::create_dir_all(at(file).parent().expect("a folder")).expect("a folder");
            std::fs::write(at(file), "a made up video").expect("a file");
            let scan = async || {
                let done = manager.scan_library_with(cfg).await.expect("scanned");
                assert!(done.failures.is_empty(), "{done:?}");
                done
            };
            let item = async || {
                let kept = manager.library_with(cfg, LibraryQuery::default()).await.expect("a library");
                kept.into_iter().find(|i| i.files.iter().any(|f| f.name == file)).expect("a title with it")
            };
            for _ in 0..3 {
                assert_eq!(scan().await.covers, Default::default());
                assert_eq!(asked(), 1, "it's remembered that there was none");
            }
            let title = item().await;
            assert_eq!(title.image, None);
            let lookup = lookups.lock().expect("the lookups")[0].clone();
            let named = lookup.item.expect("the title is named");
            assert_eq!((named.plugin.as_str(), named.item.item_id.as_str()), (M::ID, title.id.as_str()));
            assert_eq!(named.item.media_type, title.media_type);
            assert!(lookup.asset_types.iter().any(|t| t.starts_with("video/")), "{:?}", lookup.asset_types);

            *has.lock().expect("whether it has one") = true;
            std::fs::write(at(file), "another made up video").expect("changed");
            let done = scan().await;
            assert_eq!((done.covers.found, asked()), (1, 2), "{done:?}");
            assert!(done.outcome(&M::SCANNING).message.contains("1 cover(s) found."));
            assert_eq!(std::fs::read(at(cover)).expect("beside it"), JPEG);
            assert_eq!(item().await.image, Some(crate::art::reference(cover)));
            scan().await;
            assert_eq!(asked(), 2, "it has one");
            assert_eq!(item().await.image, Some(crate::art::reference(cover)));

            // Its match corrected: art made for it takes the place of that.
            made_for_it(&server);
            let mut title = manager.titles().get(&item().await.id).await.expect("kept").expect("a title");
            title.about_mut().external_ids.insert("ref".into(), "corrected".into());
            manager.titles().put(&title).await.expect("kept");
            assert_eq!(scan().await.covers.found, 1);
            let made = cover.replace(".jpg", ".png");
            assert_eq!(std::fs::read(at(&made)).expect("beside it"), PNG);
            assert!(!at(cover).exists(), "and the one taken from its file is gone");
            assert_eq!(item().await.image, Some(crate::art::reference(&made)));
        })
        .await;
}

/// A cover the source of `file`'s title couldn't make is said in its
/// history, once however many scans ask.
pub async fn what_stops_a_cover_is_in_its_titles_history<M: Scans>(manager: &M, cfg: &Config<M>, file: &str) {
    let (server, _) = from_files(Arc::new(Mutex::new(true))).await;
    server.answer_broker(|asked| {
        let payload = json!([{ "roles": { "cover": "plugin-image:none-made" }, "from_file": true }]);
        let answers = vec![BrokerAnswer { plugin: FROM_FILES.into(), payload }];
        Ok(match asked.capability.as_str() {
            service::ARTWORK => BrokerResponse { answers, failures: vec![] },
            _ => super::quality(asked).unwrap_or_default(),
        })
    });
    let at = Path::new(&cfg.library_root).join(file);
    std::fs::create_dir_all(at.parent().expect("a folder")).expect("a folder");
    std::fs::write(at, "a made up video").expect("a file");
    server
        .within(async {
            for _ in 0..2 {
                let done = manager.scan_library_with(cfg).await.expect("scanned");
                assert!(done.outcome(&M::SCANNING).ok, "it fails no scan: {done:?}");
            }
            let history = manager.list_history().await.expect("a history");
            let said = |h: &&palantarr_sdk::HistoryEntry| {
                h.details.as_deref().is_some_and(|d| d.starts_with("No cover found for it: from-files's"))
            };
            assert_eq!(history.iter().filter(said).count(), 1, "{history:?}");
        })
        .await;
}
