use std::time::Duration;

use palantarr_e2e_integration::{ContainerSpec, DockerContainer, TestStack, says};
use palantarr_sdk::testing::eventually_within;
use serde_json::{Value, json};

#[tokio::test]
async fn metube_live_container() {
    let container = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::METUBE,
        container_port: 8081,
        env: vec![],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    container.wait_http("/history", Duration::from_secs(45), |s| s == 200).await;

    // A download it can't fetch: it ends up done, failed, without reaching out.
    let http = reqwest::Client::new();
    let r = http
        .post(format!("{}/add", container.base_url))
        .json(&json!({ "url": "https://video.invalid/night-of-the-living-dead", "quality": "best" }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "adding a download: {}", r.status());
    let history =
        || async { http.get(format!("{}/history", container.base_url)).send().await.unwrap().json().await.unwrap() };
    let finished = |h: &Value| h["done"].as_array().is_some_and(|d| !d.is_empty());
    let h: Value = eventually_within(Duration::from_secs(60), Duration::from_secs(1), history, finished).await;
    assert!(finished(&h), "never finished: {h}");

    let mut stack = TestStack::start().await;
    stack.mount("metube-integration", json!({ "url": container.base_url, "publicUrl": container.base_url })).await;

    stack.assert_doctor_checks("metube-integration", &["upstream"]).await;

    let (st, fill) = stack.get_json("fills/metube-integration/queue").await;
    assert_eq!(st, 200, "fill queue failed: {fill}");
    assert_eq!(fill["kind"], "stat");

    let (st, hist) = stack.get_json("plugins/metube-integration/app/history").await;
    assert_eq!(st, 200, "app history failed: {hist}");
    assert!(says(&hist["done"], "video.invalid"), "the failed download: {hist}");

    let (st, ds) = stack.get_json("datasets/metube-integration/downloads").await;
    assert_eq!(st, 200, "dataset downloads failed: {ds}");
    assert_eq!(ds["rows"].as_array().unwrap().len(), 1, "the failed download: {ds}");

    let count = stack.assert_all_canned_reports_run("metube-integration").await;
    assert!(count >= 1);
}
