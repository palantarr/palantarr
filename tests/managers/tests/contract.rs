//! The managers' group against the contract, as their server reaches them.
// Test support: a panic is the failure report.
#![allow(clippy::unwrap_used)]

use palantarr_stack_tests::keep_the_contract;

#[tokio::test]
async fn the_plugins_keep_the_contract() {
    keep_the_contract! {
        "inbox" => palantarr_plugin_inbox::Inbox::default(),
        "palantarr-comics" => palantarr_plugin_palantarr_comics::Comics::default(),
        "palantarr-fingerprinter" => palantarr_plugin_palantarr_fingerprinter::Fingerprinter,
        "palantarr-games" => palantarr_plugin_palantarr_games::Games::default(),
        "palantarr-http-directory" => palantarr_plugin_palantarr_http_directory::HttpDirectory::default(),
        "palantarr-http-download" => palantarr_plugin_palantarr_http_download::HttpDownload::default(),
        "palantarr-movies" => palantarr_plugin_palantarr_movies::Movies::default(),
        "palantarr-nfo" => palantarr_plugin_palantarr_nfo::SidecarMetadata::default(),
        "palantarr-quality" => palantarr_plugin_palantarr_quality::Quality,
        "palantarr-tv" => palantarr_plugin_palantarr_tv::Tv::default(),
        "palantarr-videos" => palantarr_plugin_palantarr_videos::Videos,
        "palantarr-wanted" => palantarr_plugin_palantarr_wanted::Wanted::default(),
        "yt-dlp-integration" => palantarr_plugin_yt_dlp_integration::YtDlp::default(),
    }
}
