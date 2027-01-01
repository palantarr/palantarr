use axum::{Router, http::StatusCode, routing::get};
use palantarr_plugin_homepage_integration::{Homepage, HomepageConfig, parse_services_yaml};
use tokio::net::TcpListener;

#[tokio::test]
async fn fetches_services_yaml_over_http_and_validates_doctor_check() {
    let yaml_body = r#"
- Apps:
    - Radarr:
        href: https://radarr.example
        description: Movie automation
        icon: radarr.svg
    - Bazarr:
        href: https://bazarr.example
        description: Subtitles
"#;

    let app = Router::new()
        .route("/services.yaml", get(move || async move { yaml_body }))
        .route("/broken.yaml", get(|| async { "not: valid: [yaml" }))
        .route("/error.yaml", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let plugin = Homepage::default();
    let ok_cfg = HomepageConfig {
        services_yaml: None,
        services_url: Some(format!("http://{addr}/services.yaml")),
        default_groups: vec!["admins".into()],
    };

    let tiles = plugin.tiles_with(&ok_cfg).await.unwrap();
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].name, "Radarr");
    assert_eq!(tiles[0].allowed_groups, vec!["admins"]);
    assert_eq!(tiles[1].name, "Bazarr");

    let check_ok = plugin.check_services_with(&ok_cfg).await;
    assert!(check_ok.ok, "expected ok check, got: {}", check_ok.message);
    assert!(check_ok.message.contains("2 service tile(s)"));

    // Invalid YAML fails Doctor check
    let bad_cfg = HomepageConfig {
        services_yaml: None,
        services_url: Some(format!("http://{addr}/broken.yaml")),
        default_groups: vec![],
    };
    assert!(!plugin.check_services_with(&bad_cfg).await.ok);

    // HTTP 500 surfaces Upstream error and fails Doctor check
    let err_cfg = HomepageConfig {
        services_yaml: None,
        services_url: Some(format!("http://{addr}/error.yaml")),
        default_groups: vec![],
    };
    assert!(plugin.tiles_with(&err_cfg).await.is_err());
    assert!(!plugin.check_services_with(&err_cfg).await.ok);

    // Non-HTTP URL scheme rejected
    let file_cfg =
        HomepageConfig { services_yaml: None, services_url: Some("file:///etc/passwd".into()), default_groups: vec![] };
    assert!(plugin.tiles_with(&file_cfg).await.is_err());

    // Unconfigured returns empty tiles cleanly, Doctor check fails with guidance
    let empty_cfg = HomepageConfig::default();
    assert!(plugin.tiles_with(&empty_cfg).await.unwrap().is_empty());
    assert!(!plugin.check_services_with(&empty_cfg).await.ok);
}

#[test]
fn deduplicates_colliding_service_slugs() {
    let yaml = r#"
- Tools:
    - Foo Bar:
        href: https://a.example
    - Foo-Bar:
        href: https://b.example
"#;
    let tiles = parse_services_yaml(yaml, &[]).unwrap();
    assert_eq!(tiles.len(), 2);
    assert_ne!(tiles[0].id, tiles[1].id);
    assert_eq!(tiles[0].id, "homepage-tools-foo-bar");
    assert_eq!(tiles[1].id, "homepage-tools-foo-bar-2");
}
