//! Remote path mappings: a download client's paths as a manager sees them.

use palantarr_manager::remote::{Mapping, RemotePaths};
use palantarr_manager::{History, arrived_here};
use palantarr_sdk::testing::{FakeServer, TempDir};
use palantarr_sdk::{Download, Resolved};
use serde_json::json;

fn mapping(client: &str, remote: &str, local: &str) -> Mapping {
    Mapping { client: client.into(), remote: remote.into(), local: local.into() }
}

fn mapped(m: &RemotePaths, clients: &[&str], path: &str) -> Option<String> {
    m.mapped(clients, path).map(|(local, _)| local)
}

#[test]
fn a_clients_prefix_is_rewritten_to_the_local_one_the_longest_first() {
    let m = RemotePaths::new(vec![
        mapping("a-client", "/downloads", "/media/downloads"),
        mapping("a-client", "/downloads/complete/", "/media/done"),
    ]);
    assert_eq!(mapped(&m, &["a-client"], "/downloads/complete/x").as_deref(), Some("/media/done/x"));
    assert_eq!(mapped(&m, &["a-client"], "/downloads/other/x.mkv").as_deref(), Some("/media/downloads/other/x.mkv"));
    assert_eq!(mapped(&m, &["a-client"], "/downloads").as_deref(), Some("/media/downloads"));
    // Whole names only.
    assert_eq!(mapped(&m, &["a-client"], "/downloadsx/y"), None);
}

#[test]
fn a_mapping_is_its_clients_alone_by_any_name_it_goes_by() {
    let m = RemotePaths::new(vec![
        mapping("a-client", "/downloads", "/media/a"),
        mapping("b-client", "/downloads", "/media/b"),
    ]);
    assert_eq!(mapped(&m, &["b-client"], "/downloads/x").as_deref(), Some("/media/b/x"));
    assert_eq!(mapped(&m, &["its-name", "A-Client"], "/downloads/x").as_deref(), Some("/media/a/x"));
    assert_eq!(mapped(&m, &["c-client"], "/downloads/x"), None);
    assert_eq!(mapped(&m, &[], "/downloads/x"), None);
}

#[test]
fn separators_are_either_and_the_local_ones_are_used() {
    let m = RemotePaths::new(vec![
        mapping("win", r"D:\Downloads\", "/media/downloads"),
        mapping("nix", "/data/dl", r"E:\Media\Downloads"),
    ]);
    // A Windows client's path, its names whatever their case.
    assert_eq!(
        mapped(&m, &["win"], r"D:\Downloads\Film (2001)\a.mkv").as_deref(),
        Some("/media/downloads/Film (2001)/a.mkv")
    );
    assert_eq!(mapped(&m, &["win"], r"d:/downloads/x").as_deref(), Some("/media/downloads/x"));
    assert_eq!(mapped(&m, &["nix"], "/data/dl/x/y.mkv").as_deref(), Some(r"E:\Media\Downloads\x\y.mkv"));
    // A Unix client's names are its case.
    assert_eq!(mapped(&m, &["nix"], "/DATA/dl/x"), None);
}

#[test]
fn mappings_are_read_from_the_setting_every_part_needed() {
    let declared = [RemotePaths::setting()];
    let read = |entries: serde_json::Value| {
        let stored = [("remotePathMappings".to_owned(), entries)].into();
        RemotePaths::read(&Resolved::from_env("manager-remote-test", &declared, &stored))
    };
    let whole = json!({ "client": "a-client", "remote": "/downloads", "local": "/media/downloads" });
    assert_eq!(read(json!([whole])), RemotePaths::new(vec![mapping("a-client", "/downloads", "/media/downloads")]));
    assert_eq!(read(json!([whole, { "client": "a-client", "remote": "/x" }])), RemotePaths::default());
    assert_eq!(RemotePaths::read(&Resolved::default()), RemotePaths::default());
}

#[test]
fn a_mapped_path_never_leaves_its_mapping() {
    let m = RemotePaths::new(vec![
        mapping("a-client", "/downloads", "/media/downloads"),
        mapping("win", r"D:\Downloads", "/media/downloads"),
    ]);
    assert_eq!(mapped(&m, &["a-client"], "/downloads/../library/x"), None);
    assert_eq!(mapped(&m, &["a-client"], "/downloads/x/../../etc"), None);
    assert_eq!(mapped(&m, &["a-client"], "/downloads/.."), None);
    assert_eq!(mapped(&m, &["win"], r"D:\Downloads\x\..\..\Windows"), None);
    // A name with dots in it is a name.
    assert_eq!(mapped(&m, &["a-client"], "/downloads/x..y/a.mkv").as_deref(), Some("/media/downloads/x..y/a.mkv"));
}

#[tokio::test]
async fn a_download_arrives_mapped_or_in_the_downloads_folder_and_elsewhere_is_refused() {
    let tmp = TempDir::new("remote-arrived");
    let (local, root, library) = (tmp.path().join("mapped"), tmp.path().join("downloads"), tmp.path().join("library"));
    for dir in [local.join("x"), root.join("y"), library.join("z")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let root_s = root.to_string_lossy().into_owned();
    let m = RemotePaths::new(vec![mapping("a-client", "/downloads", &local.to_string_lossy())]);
    let d = |path: &str| Download { title: "X.2001".into(), path: Some(path.into()), ..Default::default() };
    let at = |p: &std::path::Path| p.to_string_lossy().into_owned();

    // Mapped, into its local folder.
    let got = m.arrived(d("/downloads/x"), &["a-client"], Some(&root_s)).await.unwrap();
    assert_eq!(std::path::PathBuf::from(got.path.unwrap()), local.join("x"));
    // Unmapped, in the downloads folder (or a mapping's), as it is.
    assert_eq!(
        m.arrived(d(&at(&root.join("y"))), &["b-client"], Some(&root_s)).await.unwrap().path,
        Some(at(&root.join("y")))
    );
    assert_eq!(m.arrived(d(&at(&local.join("x"))), &[], Some(&root_s)).await.unwrap().path, Some(at(&local.join("x"))));

    // Anywhere else is refused: another client's mapping, the library, a
    // way out through `..`.
    let outside = |path: &str| format!("{path} is outside downloadsRoot and every remote path mapping");
    assert_eq!(m.arrived(d("/downloads/x"), &["b-client"], Some(&root_s)).await.unwrap_err(), outside("/downloads/x"));
    let lib = at(&library.join("z"));
    assert_eq!(m.arrived(d(&lib), &["a-client"], Some(&root_s)).await.unwrap_err(), outside(&lib));
    let up = at(&root.join("..").join("library").join("z"));
    assert_eq!(m.arrived(d(&up), &["a-client"], Some(&root_s)).await.unwrap_err(), outside(&up));
    // An approved caller's import (the Inbox's) isn't confined.
    assert_eq!(m.arrived(d(&lib), &["a-client"], None).await.unwrap().path, Some(lib.clone()));
    // With no path, there's nothing to refuse.
    assert!(m.arrived(Download::default(), &[], Some(&root_s)).await.unwrap().path.is_none());

    let why = m.arrived(d("/downloads/gone"), &["a-client"], Some(&root_s)).await.unwrap_err();
    let gone = local.join("gone");
    assert_eq!(why, format!("a-client's /downloads/gone is {} here, which doesn't exist", gone.display()));

    // As a manager has it: in its history too.
    FakeServer::serving(async {
        let history = History::default();
        assert!(arrived_here(&history, &m, Some(&root_s), d(&lib), &["a-client"]).await.is_err());
        let all = history.list().await.unwrap();
        assert_eq!((all[0].event_type.as_str(), all[0].title.as_str()), ("failed", "X.2001"));
        assert_eq!(all[0].details.as_deref(), Some(format!("not imported: {}", outside(&lib)).as_str()));
    })
    .await;
}

/// A downloader reports where its file is by the canonical name of its
/// folder (a Windows `\\?\` one, or with a link resolved): still inside.
#[test]
fn a_download_reported_by_its_folders_canonical_name_is_inside_it() {
    let tmp = TempDir::new("remote-canonical");
    let real = tmp.path().join("real");
    std::fs::create_dir_all(real.join("film")).unwrap();
    #[cfg(unix)]
    let root = {
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        link
    };
    #[cfg(not(unix))]
    let root = real.clone();
    let reported = std::fs::canonicalize(&real).unwrap().join("film");
    let m = RemotePaths::new(vec![]);
    assert!(m.takes(&root.to_string_lossy(), &reported.to_string_lossy()), "{}", reported.display());
    // Its canonical name doesn't take it out of the folder.
    let beside = std::fs::canonicalize(tmp.path()).unwrap().join("real-not");
    std::fs::create_dir_all(&beside).unwrap();
    assert!(!m.takes(&root.to_string_lossy(), &beside.to_string_lossy()), "{}", beside.display());
}
