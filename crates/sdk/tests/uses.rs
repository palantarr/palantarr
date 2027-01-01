//! What a plugin is for: declared, or implied by what it offers.

use palantarr_sdk::uses::{self, Use};
use palantarr_sdk::{Manifest, OfferedCapability, service};

fn offering(names: &[&str]) -> Manifest {
    Manifest {
        id: "p".into(),
        name: "P".into(),
        offers: names.iter().map(|n| OfferedCapability::new(*n)).collect(),
        ..Default::default()
    }
}

#[test]
fn what_it_offers_says_what_it_is_for() {
    assert_eq!(offering(&["download.submit", "queue"]).uses(), vec![Use::Downloader]);
    assert_eq!(offering(&["indexer.search"]).uses(), vec![Use::Indexer]);
    assert_eq!(offering(&["discover"]).uses(), vec![]);
    let policy = Manifest { offers: vec![OfferedCapability::new(service::POLICY)], ..offering(&[]) };
    assert_eq!(policy.uses(), vec![Use::Access]);
}

#[test]
fn declared_uses_come_first_and_once() {
    let m =
        Manifest { uses: vec![Use::Requests, Use::Downloader], ..offering(&["download.submit", "catalogue.search"]) };
    assert_eq!(m.uses(), vec![Use::Requests, Use::Downloader, Use::Metadata]);
}

#[test]
fn a_use_its_offers_contradict_is_a_problem() {
    let m = Manifest { uses: vec![Use::Indexer], ..offering(&["discover"]) };
    assert!(m.problems().iter().any(|p| p.contains("indexer.search")), "{:?}", m.problems());
    let ok = Manifest { uses: vec![Use::Indexer], ..offering(&["indexer.search"]) };
    assert!(!ok.problems().iter().any(|p| p.contains("indexer.search")), "{:?}", ok.problems());
}

#[test]
fn each_use_and_service_reads_in_words() {
    assert_eq!(Use::MediaServer.label(), "Media server");
    assert!(Use::ALL.iter().all(|u| !u.label().is_empty() && !u.describe().is_empty()));
    assert_eq!(uses::service_label("download.submit"), "takes downloads");
    assert_eq!(uses::service_label("library.import"), "imports a library");
    assert_eq!(uses::service_label("download.import"), "imports downloads");
    assert_eq!(uses::service_label("own.thing"), "own.thing");
}

#[test]
fn a_use_is_named_in_snake_case_and_an_unknown_one_is_kept_apart() {
    assert_eq!(serde_json::to_value(Use::MediaServer).unwrap(), "media_server");
    assert_eq!(serde_json::from_value::<Use>("teleporter".into()).unwrap(), Use::Unknown);
}
