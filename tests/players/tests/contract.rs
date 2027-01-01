//! The players' group against the contract, as their server reaches them.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_stack_tests::keep_the_contract;

#[tokio::test]
async fn the_plugins_keep_the_contract() {
    keep_the_contract! {
        "dolphin-integration" => palantarr_plugin_dolphin_integration::Dolphin::default(),
        "emulatorjs-integration" => palantarr_plugin_emulatorjs_integration::EmulatorJs,
        "palantarr-player" => palantarr_plugin_palantarr_player::PalantarrPlayer,
        "palantarr-reader" => palantarr_plugin_palantarr_reader::PalantarrReader,
        "vlc-integration" => palantarr_plugin_vlc_integration::Vlc::default(),
    }
}
