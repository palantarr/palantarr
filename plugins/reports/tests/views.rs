#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! A report of one media type asks the library and the calendar for that
//! type only; one of every type asks for all.

use palantarr_plugin_reports::{Reports, engine};
use palantarr_sdk::{http::Method::Post, testing::FakeServer};
use serde_json::json;

#[tokio::test]
async fn a_report_asks_only_for_its_media_type() {
    let server = FakeServer::start().await;
    let reports = server.serve(Reports).await;
    let mut spec = engine::templates().into_iter().find(|t| t.series.len() == 1).unwrap();
    spec.series[0].source = engine::Source::Library;
    let mut dated = spec.clone();
    dated.series[0].source = engine::Source::Calendar;
    dated.media_type = Some("zine".into());
    for spec in [&spec, &dated] {
        let r = reports.call(Post, "/v1/app/run", Some("browse"), Some(&json!({ "spec": spec }))).await;
        assert_eq!(r.status(), 200, "{}", r.text());
    }
    let asked = [("library/page".to_owned(), vec![]), ("calendar".to_owned(), vec!["zine".to_owned()])];
    assert_eq!(server.views(), asked);
}
