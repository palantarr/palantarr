//! The plugins that stay in this repository against the contract, the demos
//! among them, as their server reaches them.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_stack_tests::keep_the_contract;

#[tokio::test]
async fn the_plugins_keep_the_contract() {
    keep_the_contract! {
        "activity" => palantarr_plugin_activity::Activity::default(),
        "age-restriction" => palantarr_plugin_age_restriction::AgeRestriction,
        "calendar" => palantarr_plugin_calendar::Calendar,
        "custom-css" => palantarr_plugin_custom_css::CustomCss,
        "dashboard" => palantarr_plugin_dashboard::Dashboard::default(),
        "demo-books" => palantarr_plugin_demo_books::DemoBooks::default(),
        "demo-films-music" => palantarr_plugin_demo_films_music::DemoFilmsMusic::default(),
        "demo-games" => palantarr_plugin_demo_games::DemoGames::default(),
        "demo-manga-comics" => palantarr_plugin_demo_manga_comics::DemoMangaComics::default(),
        "demo-sessions" => palantarr_plugin_demo_sessions::DemoSessions::default(),
        "device-sync" => palantarr_plugin_device_sync::DeviceSync,
        "library" => palantarr_plugin_library::Library,
        "llm" => palantarr_plugin_llm::Llm::default(),
        "notifications" => palantarr_plugin_notifications::Notifications::default(),
        "palantarr-opds" => palantarr_plugin_palantarr_opds::Opds,
        "palantarr-requests" => palantarr_plugin_palantarr_requests::Requests,
        "registry" => palantarr_plugin_registry::Registry::new(),
        "reports" => palantarr_plugin_reports::Reports,
        "search" => palantarr_plugin_search::Search,
    }
}
