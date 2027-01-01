# Player

Native direct-play video and audio viewer plugin for palantarr.

## What it does

- Contributes `Play` viewers for `video/*` and `audio/*` assets.
- Streams media directly from short-lived HTTP `Range` grant URLs (never holds
  the user's session cookie).
- Converts sidecar `.srt` subtitle assets to WebVTT in-browser for `<track>`
  elements.
- Resumes from saved playback progress and reports progress updates to
  palantarr and the plugins offering `progress.write` on the user's account.

## Settings

None. Install and enable the plugin; any item reporting `video/*` or `audio/*`
asset content types gains a **Play** button in the item inspector.
