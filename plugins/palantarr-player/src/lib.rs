//! Native direct-play `<video>` and `<audio>` viewer plugin.
//!
//! Declares component viewers for `video/*` and `audio/*` assets, streaming
//! over short-lived HTTP Range grant URLs, converting sidecar `.srt` subtitles
//! to WebVTT in-browser, and syncing playback progress.

use async_trait::async_trait;
use palantarr_sdk::{
    Doc, Manifest, Viewer, ViewerOpen, ViewerVerb,
    runtime::{Plugin, UiFile},
};

const ID: &str = "palantarr-player";
const PLAYER_JS: &str = include_str!("../ui/player.js");
const SRT_JS: &str = include_str!("../ui/srt.js");
const SESSION_JS: &str = include_str!("../ui/session.js");
const STREAM_JS: &str = include_str!("../ui/stream.js");
const HLS_JS: &str = include_str!("../vendor/hlsjs/hls.light.min.mjs");
const DOC_OPERATING: &str = include_str!("../docs/operating.md");
const DOC_README: &str = include_str!("../docs/README.md");

#[derive(Clone, Default)]
pub struct PalantarrPlayer;

#[async_trait]
impl Plugin for PalantarrPlayer {
    fn manifest(&self) -> Manifest {
        let ui = ViewerOpen::Component { module: "player.js".into(), element: "palantarr-player".into() };
        Manifest {
            id: ID.into(),
            on_devices: palantarr_sdk::OnDevices::Always,
            name: "Player".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            viewers: vec![
                Viewer::new("video", "Palantarr Player (Video)", ViewerVerb::Play, ["video/*"], ui.clone()),
                Viewer::new("audio", "Palantarr Player (Audio)", ViewerVerb::Play, ["audio/*"], ui),
            ],
            docs: vec![
                Doc::operating("Player", "Direct-play video and audio viewer with SRT subtitles and progress sync."),
                Doc::administering("Player", "Native direct-play video and audio viewer plugin."),
            ],
            ..Default::default()
        }
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "player.js" => Some(UiFile::module(PLAYER_JS)),
            "srt.js" => Some(UiFile::module(SRT_JS)),
            "session.js" => Some(UiFile::module(SESSION_JS)),
            "stream.js" => Some(UiFile::module(STREAM_JS)),
            "hls.js" => Some(UiFile::module(HLS_JS)),
            _ => None,
        }
    }

    fn doc_file(&self, path: &str) -> Option<UiFile> {
        let md = match path {
            "operating.md" => DOC_OPERATING,
            "README.md" => DOC_README,
            _ => return None,
        };
        Some(UiFile::markdown(md))
    }
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(PalantarrPlayer, PalantarrPlayer);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_video_and_audio_play_viewers_and_serves_ui() {
        let plugin = PalantarrPlayer;
        let m = plugin.manifest();
        assert_eq!(m.id, "palantarr-player");
        assert_eq!(m.viewers.len(), 2);
        assert_eq!(m.viewers[0].verb, ViewerVerb::Play);
        assert_eq!(m.viewers[0].accepts, vec!["video/*"]);
        assert_eq!(m.viewers[1].verb, ViewerVerb::Play);
        assert_eq!(m.viewers[1].accepts, vec!["audio/*"]);
        for file in ["player.js", "srt.js", "session.js", "stream.js", "hls.js"] {
            assert!(plugin.ui_file(file).is_some(), "{file}");
        }
        assert!(plugin.doc_file("README.md").is_some());
    }
}
