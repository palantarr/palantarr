//! What the plugin store shows a manager asks for before it's installed is
//! what its manifest asks for once it runs.

use palantarr_sdk::runtime::Plugin;
use palantarr_stack_tests::contract::listed_with_what_they_ask;

#[test]
fn the_index_says_what_each_plugin_asks_for() {
    listed_with_what_they_ask(&[
        palantarr_plugin_palantarr_comics::Comics::default().manifest(),
        palantarr_plugin_palantarr_games::Games::default().manifest(),
        palantarr_plugin_palantarr_movies::Movies::default().manifest(),
        palantarr_plugin_palantarr_tv::Tv::default().manifest(),
    ]);
}
