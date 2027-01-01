//! Plugin-declared sidebar groups:
//! - Namespacing (`<plugin>:<group_id>`).
//! - Shareable vs private cross-plugin attachment.
//! - Permission-based empty-group hiding.
//! - Deterministic section + order + label sorting.

mod common;

use std::collections::BTreeMap;

use async_trait::async_trait;
use palantarr_sdk::{Manifest, Section, SidebarGroup, Ui, View, runtime::Plugin};
use serde_json::{Value, json};

fn view(id: &str, label: &str, section: Section, order: i32, needs: Option<&str>) -> View {
    View {
        id: id.into(),
        label: label.into(),
        icon: None,
        section,
        order,
        ui: Ui { module: "ui.js".into(), element: "palantarr-test".into() },
        needs: needs.map(str::to_owned),
        by_media_type: false,
        unlisted: false,
        search_results: false,
        plugins_page: false,
        reads: vec![],
    }
}

/// Declares a shareable main group (`shared`), a private main group (`private`),
/// and an admin-only group (`ops`) whose only view requires `manage_plugins`.
struct HostPlugin;

#[async_trait]
impl Plugin for HostPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "host".into(),
            name: "Host".into(),
            version: "1.0.0".into(),
            views: vec![
                view("shared-a", "Shared A", Section::Main, 10, None),
                view("priv-a", "Private A", Section::Main, 20, None),
                view("admin-a", "Admin A", Section::Admin, 10, Some("manage_plugins")),
            ],
            sidebar_groups: vec![
                SidebarGroup {
                    id: "shared".into(),
                    label: "Shared Hub".into(),
                    section: Section::Main,
                    order: 20,
                    collapsible: true,
                    shareable: true,
                    views: vec!["shared-a".into()],
                    ..Default::default()
                },
                SidebarGroup {
                    id: "private".into(),
                    label: "Private Hub".into(),
                    section: Section::Main,
                    order: 10,
                    collapsible: true,
                    shareable: false,
                    views: vec!["priv-a".into()],
                    ..Default::default()
                },
                SidebarGroup {
                    id: "ops".into(),
                    label: "Ops".into(),
                    section: Section::Admin,
                    order: 5,
                    collapsible: false,
                    shareable: false,
                    views: vec!["admin-a".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }
}

/// Attempts to attach one view to `host:shared` (allowed: shareable=true) and
/// one view to `host:private` (ignored: shareable=false).
struct GuestPlugin;

#[async_trait]
impl Plugin for GuestPlugin {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "guest-p".into(),
            name: "Guest Plugin".into(),
            version: "1.0.0".into(),
            views: vec![
                view("join-shared", "Join Shared", Section::Main, 15, None),
                view("try-private", "Try Private", Section::Main, 25, None),
            ],
            view_groups: BTreeMap::from([
                ("join-shared".into(), "host:shared".into()),
                ("try-private".into(), "host:private".into()),
            ]),
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn sidebar_groups_namespacing_sharing_permissions_and_ordering() {
    let server = common::Server::start(None, true).await;
    assert!(server.register(HostPlugin, None).await.status().is_success());
    assert!(server.register(GuestPlugin, None).await.status().is_success());

    let http = reqwest::Client::new();
    // ada = admin (first user), bo = regular user (no manage_plugins).
    for who in ["ada@example.com", "bo@example.com"] {
        let r = http.get(format!("{}/api/v1/me", server.ui)).header("X-Auth-Request-Email", who).send().await.unwrap();
        assert_eq!(r.status(), 200);
    }

    // 1. Admin sees all 3 groups, ordered by (section, order):
    //    Main: host:private (10), host:shared (20); Admin: host:ops (5).
    let admin_c: Value = http
        .get(format!("{}/api/v1/contributions", server.ui))
        .header("X-Auth-Request-Email", "ada@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let admin_groups: Vec<&str> =
        admin_c["sidebar_groups"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(admin_groups, vec!["host:private", "host:shared", "host:ops"]);

    // Cross-plugin attachment works for `host:shared` (shareable=true) and is ignored for `host:private`.
    let vg = admin_c["view_groups"].as_object().unwrap();
    assert_eq!(vg.get("host:shared-a"), Some(&json!("host:shared")));
    assert_eq!(vg.get("host:priv-a"), Some(&json!("host:private")));
    assert_eq!(vg.get("host:admin-a"), Some(&json!("host:ops")));
    assert_eq!(vg.get("guest-p:join-shared"), Some(&json!("host:shared")));
    assert!(!vg.contains_key("guest-p:try-private"), "private group must reject cross-plugin attachment: {vg:?}");

    // 2. Non-admin (`bo`) has no visible views in `host:ops`, so the empty group is omitted!
    let user_c: Value = http
        .get(format!("{}/api/v1/contributions", server.ui))
        .header("X-Auth-Request-Email", "bo@example.com")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let user_groups: Vec<&str> =
        user_c["sidebar_groups"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(user_groups, vec!["host:private", "host:shared"]);
    assert!(!user_c["view_groups"].as_object().unwrap().contains_key("host:admin-a"));
}
