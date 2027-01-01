//! What the plugin store shows a plugin asks for before it's installed is
//! what its manifest asks for once it runs.

use palantarr_sdk::runtime::Plugin;
use palantarr_stack_tests::contract::listed_with_what_they_ask;

#[test]
fn the_index_says_what_each_plugin_asks_for() {
    listed_with_what_they_ask(&[
        palantarr_plugin_age_restriction::AgeRestriction.manifest(),
        palantarr_plugin_calendar::Calendar.manifest(),
        palantarr_plugin_library::Library.manifest(),
        palantarr_plugin_llm::Llm::default().manifest(),
        palantarr_plugin_registry::Registry::new().manifest(),
        palantarr_plugin_reports::Reports.manifest(),
        palantarr_plugin_palantarr_requests::Requests.manifest(),
        palantarr_plugin_search::Search.manifest(),
    ]);
}
