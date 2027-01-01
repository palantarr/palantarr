use std::time::Duration;

use palantarr_e2e_integration::{ContainerSpec, DockerContainer, TestStack, says};
use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

#[tokio::test]
async fn paperless_live_container() {
    let redis = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::REDIS,
        container_port: 6379,
        env: vec![],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    let redis_url = format!("redis://{}:6379", redis.bridge_ip());

    let app = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::PAPERLESS,
        container_port: 8000,
        env: vec![
            ("PAPERLESS_REDIS", redis_url.as_str()),
            ("PAPERLESS_ADMIN_USER", "admin"),
            ("PAPERLESS_ADMIN_PASSWORD", "TestPassword123!"),
            ("PAPERLESS_ADMIN_MAIL", "admin@example.com"),
            ("PAPERLESS_ALLOWED_HOSTS", "*"),
            ("PAPERLESS_SECRET_KEY", "palantarr-paperless-e2e-secret-key-0123456789"),
            ("PAPERLESS_TIME_ZONE", "UTC"),
        ],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    app.wait_http("/api/", Duration::from_secs(180), |s| s == 200 || s == 401 || s == 403).await;

    let http = reqwest::Client::new();
    let tok_resp = http
        .post(format!("{}/api/token/", app.base_url))
        .json(&json!({ "username": "admin", "password": "TestPassword123!" }))
        .send()
        .await
        .unwrap();
    let status = tok_resp.status();
    let body: Value = tok_resp.json().await.unwrap_or(Value::Null);
    assert!(status.is_success(), "Paperless POST /api/token/ failed ({status}): {body}");
    let token = body["token"].as_str().expect("Paperless DRF token");

    // A document, dropped in the folder Paperless consumes.
    app.exec(&[
        "sh",
        "-c",
        "printf 'Council tax bill 2026\\nAmount due: 1,234.00\\n' > /tmp/Council-Tax-2026.txt \
         && mv /tmp/Council-Tax-2026.txt /usr/src/paperless/consume/",
    ])
    .unwrap();
    let documents = || async {
        let asked =
            http.get(format!("{}/api/documents/", app.base_url)).header("Authorization", format!("Token {token}"));
        asked.send().await.unwrap().json().await.unwrap()
    };
    let docs: Value =
        eventually_within(Duration::from_secs(180), Duration::from_secs(3), documents, |d: &Value| d["count"] == 1)
            .await;
    assert_eq!(docs["count"], 1, "never consumed: {docs}\n{}", app.logs());

    let mut stack = TestStack::start().await;
    stack
        .mount("paperless-integration", json!({ "url": app.base_url, "token": token, "publicUrl": app.base_url }))
        .await;

    stack.assert_doctor_checks("paperless-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "paperless library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "paperless library failures: {lib}");
    assert!(says(&lib["rows"], "Council-Tax-2026"), "the consumed document: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "paperless calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "paperless calendar failures: {cal}");

    let (st, search) = stack.get_json("search?q=tax&media_type=document").await;
    assert_eq!(st, 200, "paperless search failed: {search}");
    assert_eq!(search["failures"], json!([]), "paperless search failures: {search}");
    assert!(says(&search["results"], "Council-Tax-2026"), "{search}");

    let (st, fill) = stack.get_json("fills/paperless-integration/recent").await;
    assert_eq!(st, 200, "paperless fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");

    let (st, ds) = stack.get_json("datasets/paperless-integration/documents").await;
    assert_eq!(st, 200, "paperless dataset documents failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 1, "the consumed document: {ds}");

    let count = stack.assert_all_canned_reports_run("paperless-integration").await;
    assert_eq!(count, 2);
}
