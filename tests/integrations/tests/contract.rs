//! Every integration plugin held to the contract, registered and keyed,
//! against its recorded upstream answers where it has them
//! (`tests/upstream/answers`), and an upstream that answers nothing where it
//! hasn't: its URL settings point there, its secrets are the recording's.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, path::Path};

use palantarr_conformance::{StandIn, Writes};
use palantarr_sdk::{
    Manifest, MediaType, SettingKind,
    runtime::{self, Bound, Plugin, Served},
    testing::{self, Answer, COMES_IN},
};
use palantarr_stack_tests::contract::{READERS, keeps_within_bounds, passes_files_on, settings_unsaid};
use serde_json::Value;

struct Integration {
    folder: &'static str,
    manifest: fn() -> Manifest,
    serve: fn(Bound, &str) -> Served,
}

macro_rules! integrations {
    ($($folder:literal => $plugin:expr,)*) => {
        vec![$(Integration {
            folder: $folder,
            manifest: || $plugin.manifest(),
            serve: |bound, server| bound.serve($plugin, server, None),
        }),*]
    };
}

fn all() -> Vec<Integration> {
    integrations! {
        "archive-org-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_archive_org_integration::ArchiveOrg::default()),
        "audiobookshelf-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_audiobookshelf_integration::Audiobookshelf::default()),
        "bazarr-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_bazarr_integration::Bazarr::default()),
        "comicarr-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_comicarr_integration::Comicarr::default()),
        "coverartarchive-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_coverartarchive_integration::CoverArtArchive::default()),
        "docker-integration" => palantarr_plugin_docker_integration::Docker::default(),
        "emby-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_emby_integration::Emby::default()),
        "github-integration" => palantarr_plugin_github_integration::GitHub::default(),
        "grimmory-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_grimmory_integration::Grimmory::default()),
        "gutenberg-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_gutenberg_integration::Gutenberg::default()),
        "homepage-integration" => palantarr_plugin_homepage_integration::Homepage::default(),
        "igdb-integration" => palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(palantarr_plugin_igdb_integration::Igdb::default())),
        "jellyfin-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_jellyfin_integration::Jellyfin::default()),
        "kapowarr-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_kapowarr_integration::Kapowarr::default()),
        "kavita-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_kavita_integration::Kavita::default()),
        "komga-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_komga_integration::Komga::default()),
        "kubernetes-integration" => palantarr_plugin_kubernetes_integration::Kubernetes::default(),
        "librivox-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_librivox_integration::LibriVox::default()),
        "lidarr-integration" => palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(palantarr_plugin_lidarr_integration::Lidarr::default())),
        "mangadex-integration" => palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(palantarr_plugin_mangadex_integration::MangaDex::default())),
        "metube-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_metube_integration::MeTube::default()),
        "mylar3-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_mylar3_integration::Mylar3::default()),
        "navidrome-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_navidrome_integration::Navidrome::default()),
        "newznab-integration" => palantarr_plugin_newznab_integration::Newznab::default(),
        "openlibrary-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_openlibrary_integration::OpenLibrary::default()),
        "opensubtitles-integration" => palantarr_sdk::integration::Integrated(palantarr_identify_hints::Hints(palantarr_plugin_opensubtitles_integration::OpenSubtitles::default())),
        "paperless-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_paperless_integration::Paperless::default()),
        "plex-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_plex_integration::Plex::default()),
        "prowlarr-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_prowlarr_integration::Prowlarr::default()),
        "qbittorrent-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_qbittorrent_integration::QBittorrent::default()),
        "radarr-integration" => palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(palantarr_plugin_radarr_integration::Radarr::default())),
        "rclone-integration" => palantarr_plugin_rclone_integration::Rclone::default(),
        "readarr-integration" => palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(palantarr_plugin_readarr_integration::Readarr::default())),
        "romm-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_romm_integration::RomM::default()),
        "sabnzbd-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_sabnzbd_integration::Sabnzbd::default()),
        "seerr-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_seerr_integration::Seerr::default()),
        "sonarr-integration" => palantarr_sdk::integration::Integrated(palantarr_arr_client::integration::Managed(palantarr_plugin_sonarr_integration::Sonarr::default())),
        "srrdb-integration" => palantarr_sdk::integration::Integrated(palantarr_identify_hints::Hints(palantarr_plugin_srrdb_integration::Srrdb::default())),
        "suwayomi-integration" => palantarr_sdk::integration::Integrated(palantarr_plugin_suwayomi_integration::Suwayomi::default()),
        "tmdb-integration" => palantarr_sdk::integration::Integrated(palantarr_catalogue::Provider(palantarr_plugin_tmdb_integration::Tmdb::default())),
        "youtube-integration" => palantarr_plugin_youtube_integration::YouTube::default(),
    }
}

/// Where its upstream is, and what it signs in with; kept alive while held.
async fn upstream(dir: &Path) -> (String, String, Box<dyn std::any::Any>) {
    if dir.join("answers").is_dir() {
        let up = palantarr_corpus::Upstream::start(dir).await;
        (up.url().to_owned(), up.secret().to_owned(), Box::new(up))
    } else {
        let up = testing::Upstream::start(|_| Answer::status(404)).await;
        (up.url().to_owned(), "none".to_owned(), Box::new(up))
    }
}

/// The integrations whose library is the same whoever asks: read with their
/// settings, or kept for the server. One whose upstream account is
/// somebody's (its progress, what it suggests, its read counts) doesn't say
/// so. That each answers two users alike is conformance's check.
/// What someone watched or read goes to another program whichever plugin
/// they have: a film's or a book's plugin that declares no log is named.
#[test]
fn a_kind_of_title_with_a_log_has_it_from_every_integration() {
    let lacks = |i: &Integration| {
        let types = (i.manifest)().media_types.into_iter();
        let mut without =
            types.filter(|t| t.tables != palantarr_titles::table::logged(MediaType::new(&t.id, "")).tables);
        without.next().map(|t| format!("{}: {}", i.folder, t.id))
    };
    assert_eq!(all().iter().filter_map(lacks).collect::<Vec<_>>(), Vec::<String>::new());
}

#[test]
fn an_integrations_library_is_everyones_unless_its_account_is_somebodys() {
    use palantarr_sdk::service::{LIBRARY, PROGRESS};
    let (mut everyones, mut each) = (vec![], vec![]);
    for i in all() {
        let m = (i.manifest)();
        let Some(library) = m.offers.iter().find(|o| o.capability == LIBRARY) else { continue };
        let somebodys = m.offers(PROGRESS)
            || m.offers.iter().any(|o| o.personal)
            || m.media_types.iter().any(|t| t.fields.iter().any(|f| f.personal));
        assert!(!(library.everyones && somebodys), "{}: its account is somebody's", i.folder);
        if library.everyones { everyones.push(i.folder) } else { each.push(i.folder) }
    }
    let named = |names: &[&str]| names.iter().map(|n| format!("{n}-integration")).collect::<Vec<_>>();
    assert_eq!(
        everyones,
        named(&[
            "archive-org",
            "comicarr",
            "gutenberg",
            "kapowarr",
            "librivox",
            "lidarr",
            "mylar3",
            "paperless",
            "radarr",
            "readarr",
            "romm",
            "sonarr",
            "youtube",
        ])
    );
    assert_eq!(
        each,
        named(&["audiobookshelf", "emby", "grimmory", "jellyfin", "kavita", "komga", "navidrome", "plex", "suwayomi"])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_integrations_keep_the_contract() {
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let mut wrong = vec![];
    for i in all() {
        let recorded = plugins.join(i.folder).join("tests/upstream");
        let (url, secret, _held) = upstream(&recorded).await;
        let (server, at, served) = run(&i, &url, &secret).await;
        let findings = server.check(&at, COMES_IN, Writes::Send).await;
        served.stop();
        wrong.extend(findings.into_iter().filter_map(|f| f.problem.map(|p| format!("{} {}: {p}", i.folder, f.check))));
        if let Err(e) = many(&i, &recorded).await {
            wrong.push(format!("{} many: {e}", i.folder));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_setting_names_that_its_integration_doesnt_know_is_said() {
    let open = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/open-settings.txt")).unwrap();
    let mut wrong = vec![];
    for i in all() {
        wrong.extend(settings_unsaid(&(i.manifest)(), &open, i.serve).await);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `i` run for a stand-in for its server, its upstream at `url`: the
/// stand-in, where `i` is, and `i`.
async fn run(i: &Integration, url: &str, secret: &str) -> (StandIn, String, Served) {
    let settings: BTreeMap<String, Value> = (i.manifest)()
        .settings
        .into_iter()
        .filter_map(|s| match s.kind {
            SettingKind::Url => Some((s.id, Value::from(url))),
            SettingKind::Secret => Some((s.id, Value::from(secret))),
            // What else its upstream signs it in by (a client's id, a login).
            SettingKind::Text if s.required || s.id == "username" => Some((s.id, Value::from(secret))),
            _ => None,
        })
        .collect();
    let server = StandIn::start("127.0.0.1:0", settings).await.unwrap();
    let bound = runtime::bind().await.unwrap();
    let at = bound.url.clone();
    let served = (i.serve)(bound, server.url());
    (server, at, served)
}

/// Whether `i` keeps within a bound, asked for many titles of an upstream
/// that has each, and passes a big file of one on: a catalogue with what
/// its upstream answers recorded must find them, and one that serves files
/// must serve one, or nothing was held to it.
async fn many(i: &Integration, recorded: &Path) -> Result<(), String> {
    let known = recorded.join("answers").is_dir();
    let up = if known {
        palantarr_corpus::many(recorded).await
    } else {
        testing::Upstream::start(|_| Answer::status(404)).await
    };
    let (server, at, served) = run(i, up.url(), "recorded").await;
    let registered = server.check(&at, COMES_IN, Writes::Skip).await;
    let ask = async |titles| {
        let many = server.many(&at, titles).await;
        up.forget_asked();
        many
    };
    let many = keeps_within_bounds(ask).await;
    let files = passes_files_on(async || server.read_slowly(&at, READERS).await, || up.sending()).await;
    served.stop();
    let many = many?;
    if !files? && (i.manifest)().offers(palantarr_sdk::service::ASSETS) {
        return Err("serves files, and no title found has one: record what its upstream answers for one".into());
    }
    let catalogue = known && (i.manifest)().offers(palantarr_sdk::service::CATALOGUE_SEARCH);
    if catalogue && many.answered * 2 < many.asked {
        return Err(format!("only {} of {} answered: {:?}, {registered:?}", many.answered, many.asked, many.refused));
    }
    Ok(())
}
