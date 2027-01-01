use std::time::Duration;

use palantarr_e2e_integration::{ContainerSpec, DockerContainer, TestStack, says, seed};
use palantarr_sdk::testing::eventually;
use serde_json::{Value, json};

#[tokio::test]
async fn suwayomi_live_container() {
    // A one-chapter manga in its local source.
    let local = std::env::temp_dir().join(format!("palantarr-suwayomi-{}", std::process::id()));
    std::fs::create_dir_all(local.join("Norakuro")).unwrap();
    std::fs::write(local.join("Norakuro/Chapter 1.cbz"), seed::cbz("Norakuro", 1, 1931, "Kodansha", None)).unwrap();
    let container = DockerContainer::start(ContainerSpec {
        image: palantarr_e2e_integration::images::SUWAYOMI,
        container_port: 4567,
        env: vec![("TZ", "UTC")],
        args: vec![],
        extra_docker_args: vec![
            "-v".into(),
            format!("{}:/home/suwayomi/.local/share/Tachidesk/local", local.display()),
        ],
        temp_dir: Some(local),
    });
    container.wait_http("/api/graphql", Duration::from_secs(120), |s| s == 200 || s == 400 || s == 405).await;

    // Into the library, through its API.
    let http = reqwest::Client::new();
    let graphql =
        |query: &str| http.post(format!("{}/api/graphql", container.base_url)).json(&json!({ "query": query })).send();
    // It answers a GET before it answers a query.
    let ready =
        eventually(|| async { graphql("{ __typename }").await.map(|r| r.status().as_u16()).ok() }, |s| *s == Some(200));
    assert_eq!(ready.await, Some(200), "Suwayomi never answered a query");
    let found: Value = graphql(
        r#"mutation { fetchSourceManga(input: { source: "0", type: POPULAR, page: 1 }) { mangas { id title } } }"#,
    )
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    let id = found["data"]["fetchSourceManga"]["mangas"][0]["id"].as_i64().unwrap_or_else(|| panic!("{found}"));
    let added: Value = graphql(&format!(
        "mutation {{ updateManga(input: {{ id: {id}, patch: {{ inLibrary: true }} }}) {{ manga {{ id inLibrary }} }} }}"
    ))
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(added["data"]["updateManga"]["manga"]["inLibrary"], true, "{added}");

    let mut stack = TestStack::start().await;
    stack.mount("suwayomi-integration", json!({ "url": container.base_url, "publicUrl": container.base_url })).await;

    stack.assert_doctor_checks("suwayomi-integration", &["upstream"]).await;

    let (st, lib) = stack.get_json("library/page?limit=500").await;
    assert_eq!(st, 200, "suwayomi library failed: {lib}");
    assert_eq!(lib["failures"], json!([]), "suwayomi library failures: {lib}");
    assert!(says(&lib["rows"], "Norakuro"), "the added manga: {lib}");

    let (st, cal) = stack.get_json("calendar?start=2026-11-01&end=2026-12-31").await;
    assert_eq!(st, 200, "suwayomi calendar failed: {cal}");
    assert_eq!(cal["failures"], json!([]), "suwayomi calendar failures: {cal}");

    let (st, fill) = stack.get_json("fills/suwayomi-integration/recent").await;
    assert_eq!(st, 200, "suwayomi fill recent failed: {fill}");
    assert_eq!(fill["kind"], "list");

    let (st, ds) = stack.get_json("datasets/suwayomi-integration/manga").await;
    assert_eq!(st, 200, "suwayomi dataset manga failed: {ds}");
    assert!(says(&ds["rows"], "Norakuro"), "the added manga: {ds}");

    let count = stack.assert_all_canned_reports_run("suwayomi-integration").await;
    assert_eq!(count, 2);
}
