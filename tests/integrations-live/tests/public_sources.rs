use palantarr_e2e_integration::TestStack;
use serde_json::json;

#[tokio::test]
async fn gutenberg_and_archive_org_live_public_apis() {
    let mut stack = TestStack::start().await;
    stack.mount("gutenberg-integration", json!({ "language": "en" })).await;
    stack.mount("archive-org-integration", json!({})).await;

    stack.assert_doctor_checks("gutenberg-integration", &["upstream"]).await;
    stack.assert_doctor_checks("archive-org-integration", &["upstream"]).await;

    // Live Project Gutenberg search via Gutendex.
    let (st, search) = stack.get_json("search?q=pride%20and%20prejudice&media_type=book").await;
    assert_eq!(st, 200, "gutenberg search failed: {search}");
    assert_eq!(search["failures"], json!([]), "search failures: {search}");
    assert!(!search["results"].as_array().unwrap().is_empty(), "expected live Gutenberg results: {search}");

    // Live Internet Archive search for public-domain films.
    let (st, films) = stack.get_json("search?q=night%20of%20the%20living%20dead&media_type=movie").await;
    assert_eq!(st, 200, "archive.org search failed: {films}");
    assert_eq!(films["failures"], json!([]), "archive.org search failures: {films}");
    assert!(!films["results"].as_array().unwrap().is_empty(), "expected live archive.org film results: {films}");

    assert_eq!(stack.assert_all_canned_reports_run("gutenberg-integration").await, 1);
    assert_eq!(stack.assert_all_canned_reports_run("archive-org-integration").await, 1);
}
