//! The plugin as a server calls it.
#![allow(clippy::unwrap_used)]

use palantarr_plugin_device_sync::{
    DeviceSync, by_itself,
    config::{LAYOUT, Target},
    pass::take_for,
    shared::entry::FILES,
    status::{FileStatus, FolderStatus, Status},
};
use palantarr_sdk::{
    AppRequest, Kept,
    http::Method,
    one_user::For,
    runtime::{Expect, Plugin, PluginError},
    service,
    testing::{FakeServer, TempDir, sound_manifest},
};

/// Never put on a device by the server followed, nor its next version, which
/// would hold the user's folders: offered there, for the user to install; and what says whom it's for stays on the device.
#[test]
fn it_is_installed_by_the_devices_user_and_keeps_to_the_device() {
    let m = sound_manifest(&DeviceSync, "device-sync");
    let no_use_where_files_are_hidden = palantarr_sdk::OnDevices::OnRequestForSharedFolders;
    assert_eq!(m.on_devices, no_use_where_files_are_hidden);
    assert_eq!(m.needs.iter().map(|n| n.capability.as_str()).collect::<Vec<_>>(), [service::KEPT_FILES]);
    let follows: Vec<_> = m.user_collections.iter().filter(|c| c.kept != Kept::DeviceOnly).collect();
    assert_eq!(follows.len(), 1, "the user's own files alone");
    assert!(follows[0].collection == FILES && follows[0].files);
    assert!(DeviceSync.ui_file(&m.views[0].ui.module).is_some());
}

#[tokio::test]
async fn only_one_who_may_manage_plugins_uses_its_page() {
    let ask = |method: &str, path: &str| AppRequest {
        method: method.into(),
        path: path.into(),
        query: Default::default(),
        body: None,
    };
    let said = FakeServer::serving(DeviceSync.app(ask("POST", "sync"))).await;
    assert!(matches!(said, Err(PluginError::Forbidden(_) | PluginError::PermissionDenied { .. })), "{said:?}");
}

#[tokio::test]
async fn the_job_does_nothing_with_no_folder_set() {
    let done = FakeServer::serving(DeviceSync.run_job("sync")).await.unwrap();
    assert!(done.ok && done.message.contains("no folders"), "{done:?}");
    assert!(DeviceSync.run_job("other").await.is_err());
}

#[test]
fn the_job_says_what_waits_and_fails_for_a_folder_refused() {
    let waiting = FileStatus { why: Some("it waits".into()), ..Default::default() };
    let folder = FolderStatus { folder: "/films".into(), placed: 3, files: vec![waiting], ..Default::default() };
    let status = Status { folders: vec![folder.clone()], ..Default::default() };
    let done = status.outcome();
    assert_eq!((done.ok, done.message.as_str()), (true, "3 files placed, 1 waiting"));
    let refused = FolderStatus { error: Some("there is no such folder".into()), ..folder };
    let done = Status { folders: vec![refused], ..Default::default() }.outcome();
    assert!(!done.ok && done.message.contains("/films: there is no such folder"), "{done:?}");
}

#[tokio::test]
async fn the_page_reads_syncs_and_retries() {
    let server = FakeServer::start().await;
    let plugin = server.serve(DeviceSync).await;
    let call = async |method: Method, path: &str| {
        plugin.call(method, &format!("/v1/app/{path}"), Some("manage_plugins"), None).await
    };
    assert_eq!(call(Method::Get, "status").await.status(), 200);
    assert_eq!(server.host().store_users("user").await.unwrap(), [""; 0], "looking asks for nothing");
    // A server that keeps nothing: the status says so.
    server.keeps_nothing(true);
    for path in ["sync", "retry"] {
        let said: Status = call(Method::Post, path).await.json().unwrap();
        assert!(said.error.unwrap().contains("keeps nothing offline"), "{path}");
    }
    assert_eq!(server.host().store_users("user").await.unwrap(), ["ada@example.com"]);
    // Of a folder not set here: refused by its name.
    for path in ["choose", "restart"] {
        let body = serde_json::json!({ "name": "Saves", "path": "slot", "keep": "this" });
        let path = format!("/v1/app/{path}");
        let refused = plugin.call(Method::Post, &path, Some("manage_plugins"), Some(&body)).await;
        assert_eq!(refused.status(), 422, "{path}");
        assert!(refused.text().contains("no shared folder is called Saves"), "{path}");
    }
    assert_eq!(call(Method::Post, "status").await.status(), 501);
}

/// Another's kept titles would take the first's away.
#[tokio::test]
async fn the_folders_are_one_users() {
    let server = FakeServer::start().await;
    let host = server.host();
    let user = |id: &str| For { id: id.into(), name: id.to_uppercase() };
    assert_eq!(host.whom_for().await.unwrap(), None);
    take_for(&host, &user("bo")).await.unwrap();
    take_for(&host, &user("bo")).await.unwrap();
    let said = take_for(&host, &user("cy")).await.unwrap_err();
    assert!(matches!(&said, PluginError::Forbidden(why) if why.contains("for BO")), "{said:?}");

    let plugin = server.serve(DeviceSync).await;
    let asked = plugin.call(Method::Post, "/v1/app/sync", Some("manage_plugins"), None).await;
    assert_eq!(asked.status(), 403);
    assert_eq!(host.whom_for().await.unwrap(), Some(user("bo")));
    assert_eq!(host.store_users("user").await.unwrap(), [""; 0], "nor does the plugin act for the one refused");
}

#[tokio::test]
async fn the_job_acts_only_for_one_who_asked() {
    let server = FakeServer::start().await;
    let (host, dir) = (server.host(), TempDir::new("device-sync-job"));
    let folder = dir.path().to_string_lossy().into_owned();
    let targets = [Target { media_type: "film".into(), folder, layout: LAYOUT.into(), only: None }];
    let done = by_itself(&host, &targets, &[]).await.unwrap();
    assert!(done.ok && done.message.contains("waiting for Sync now"), "{done:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    let _ = host.store_of("ada").put("user", "me", &serde_json::json!({}), Expect::Any).await.unwrap();
    take_for(&host, &For { id: "ada".into(), name: "Ada".into() }).await.unwrap();
    let done = by_itself(&host, &targets, &[]).await.unwrap();
    assert_eq!((done.ok, done.message.as_str()), (true, "0 files placed, 0 waiting"));
    server.refuse_kept(Some("download_media"));
    assert!(!by_itself(&host, &targets, &[]).await.unwrap().ok);
}
