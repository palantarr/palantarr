//! The protocol tags a release is handed to a download client by.

use palantarr_sdk::{Release, protocol};

fn release(protocol: &str, download: Option<&str>, magnet: Option<&str>) -> Release {
    Release {
        protocol: protocol.into(),
        download_url: download.map(Into::into),
        magnet_url: magnet.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn a_releases_tag_is_how_its_source_is_fetched() {
    assert_eq!(protocol::ALL, ["http", "https", "magnet", "torrent", "nzb", "media-page"]);
    let tag = |r: Release| r.protocol_tag().map(str::to_owned);
    // A magnet link is fetched as one, whatever the indexer calls it.
    assert_eq!(tag(release("torrent", None, Some("magnet:?xt=urn:btih:abc"))).as_deref(), Some(protocol::MAGNET));
    assert_eq!(tag(release("torrent", Some("https://i.example/a.torrent"), None)).as_deref(), Some(protocol::TORRENT));
    assert_eq!(tag(release(" NZB ", Some("https://i.example/a.nzb"), None)).as_deref(), Some(protocol::NZB));
    assert_eq!(
        tag(release("Media-Page", Some("https://video.example/watch/1"), None)).as_deref(),
        Some(protocol::MEDIA_PAGE)
    );
    // A protocol of a client's own: the client offering that tag fetches it.
    assert_eq!(tag(release(" clipper ", Some("https://video.example/watch/1"), None)).as_deref(), Some("clipper"));
    // A plain file, by its scheme.
    assert_eq!(tag(release("", Some("https://files.example/a.mkv"), None)).as_deref(), Some(protocol::HTTPS));
    assert_eq!(tag(release("", Some("http://files.example/a.mkv"), None)).as_deref(), Some(protocol::HTTP));
    assert_eq!(tag(release("", None, None)), None);
}

#[test]
fn a_plugin_working_on_the_shared_media_volume_says_so() {
    let m = palantarr_sdk::Manifest { id: "p".into(), media_volume: true, ..Default::default() };
    let json = serde_json::to_value(&m).unwrap();
    assert_eq!(json["media_volume"], true);
    let plain = serde_json::to_value(palantarr_sdk::Manifest::default()).unwrap();
    assert!(plain.get("media_volume").is_none(), "left out when it doesn't");
    let back: palantarr_sdk::Manifest = serde_json::from_value(plain).unwrap();
    assert!(!back.media_volume);
}

#[test]
fn a_plugin_for_devices_says_so() {
    use palantarr_sdk::{Manifest, OnDevices};
    let read = |m| serde_json::from_value::<Manifest>(m).unwrap().on_devices;
    let mut m = serde_json::to_value(Manifest::default()).unwrap();
    assert!(m.get("on_devices").is_none(), "left out when it isn't");
    assert!(!read(m.clone()).takes_it());
    for (said, on_devices) in [
        ("always", OnDevices::Always),
        ("on_request", OnDevices::OnRequest),
        ("on_request_for_shared_folders", OnDevices::OnRequestForSharedFolders),
    ] {
        m["on_devices"] = said.into();
        assert_eq!((read(m.clone()), on_devices.takes_it()), (on_devices, true));
        assert_eq!(serde_json::to_value(on_devices).unwrap(), said);
    }
    m["on_devices"] = "a-newer-one".into();
    assert!(!read(m).takes_it(), "one this build doesn't know goes to no device");
}

#[test]
fn a_plugin_whose_upstream_usually_runs_locally_says_so() {
    let m = palantarr_sdk::Manifest {
        id: "p".into(),
        upstream: Some(palantarr_sdk::Upstream::Local),
        ..Default::default()
    };
    let json = serde_json::to_value(&m).unwrap();
    assert_eq!(json["upstream"], "local");
    let back: palantarr_sdk::Manifest = serde_json::from_value(json).unwrap();
    assert_eq!(back.upstream, Some(palantarr_sdk::Upstream::Local));
    let mut plain = serde_json::to_value(palantarr_sdk::Manifest::default()).unwrap();
    assert!(plain.get("upstream").is_none(), "left out when it doesn't say");
    let back: palantarr_sdk::Manifest = serde_json::from_value(plain.clone()).unwrap();
    assert_eq!(back.upstream, None);
    // A place a newer SDK names still reads.
    plain["upstream"] = "elsewhere".into();
    let back: palantarr_sdk::Manifest = serde_json::from_value(plain).unwrap();
    assert_eq!(back.upstream, Some(palantarr_sdk::Upstream::Unknown));
}

#[test]
fn a_library_or_search_query_wants_the_media_type_it_names_and_a_blank_one_all() {
    let lib = |mt: Option<&str>| palantarr_sdk::LibraryQuery { media_type: mt.map(str::to_owned) };
    assert!(lib(None).wants_media("film") && lib(Some(" ")).wants_media("film"));
    assert!(lib(Some("film")).wants_media("film") && !lib(Some("film")).wants_media("book"));
    let search = |mt: Option<&str>| palantarr_sdk::SearchQuery { q: "x".into(), media_type: mt.map(str::to_owned) };
    assert!(search(None).wants_media("book") && !search(Some("film")).wants_media("book"));
}

#[test]
fn a_field_is_offered_every_way_unless_it_says_otherwise() {
    use palantarr_sdk::{Field, FieldKind};
    let f = Field::new("sha1", "SHA-1", FieldKind::Text).unfiltered().unsorted().ungrouped();
    assert_eq!((f.filter, f.sort, f.group), (false, false, false));
    let f = Field::year().ungrouped();
    assert_eq!((f.filter, f.sort, f.group), (true, true, false));
}
