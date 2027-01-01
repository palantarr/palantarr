#![allow(clippy::unwrap_used)] // test helpers: a panic is the failure report

//! Home's week ahead asks the calendar for its media type only, when it
//! has one, and for every type when it hasn't.

use palantarr_plugin_calendar::Calendar;
use palantarr_sdk::{http::Method::Get, testing::FakeServer};

#[tokio::test]
async fn the_week_asks_only_for_its_media_type() {
    let server = FakeServer::start().await;
    let calendar = server.serve(Calendar).await;
    for path in ["/v1/fills/week?param.media_type=Zine", "/v1/fills/week?param.media_type=", "/v1/fills/week"] {
        let r = calendar.call(Get, path, Some("browse"), None).await;
        assert_eq!(r.status(), 200, "{path}: {}", r.text());
    }
    let asked: Vec<_> = server.views().into_iter().map(|(view, types)| (view, types.join(","))).collect();
    let calendar = |types: &str| ("calendar".to_owned(), types.to_owned());
    assert_eq!(asked, [calendar("zine"), calendar(""), calendar("")]);
}
