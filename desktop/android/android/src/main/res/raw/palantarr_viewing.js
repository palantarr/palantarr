// Whether a viewer is open, asked of the app's own page (MediaControls.kt): a
// plugin's frame can say anything of itself, but not change how it's framed.
// A viewer's is the only one that may play by itself (web/lib/frame-policy.js).
[...document.querySelectorAll('iframe.plugin-frame')].some((frame) => frame.allow.includes('autoplay'))
