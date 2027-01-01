// What a framed plugin screen is written with to look like the app: the
// rules of the app's own stylesheets, then a reset of the shell's page
// layout (the frame is a screen inside the page, not the page). The theme's
// tokens and the plugin's own styles come after, and win.

/** The app's stylesheets, by file name. */
const LOOK = ['styles.css', 'linear.css'];

/** The theme's tokens a frame is given. */
const THEME = [
  '--bg-canvas', '--bg-surface', '--bg-elevated', '--fg-primary', '--fg-muted', '--border',
  '--accent-primary', '--accent-ink', '--ok', '--warn', '--err', '--hover', '--selected',
  '--radius-sm', '--radius-md', '--radius-lg', '--font-sans', '--font-mono',
];

/** The shell lays out its page on `body`; a frame's body is just a body,
 *  its children's margins inside it, so its height is all there is. */
const RESET = 'html,body{height:auto;overflow:visible}body{display:flow-root;min-height:0}';

/** CSS text for a frame, from the page's stylesheets (`document.styleSheets`). */
export function frameStyles(sheets) {
  const parts = [];
  for (const name of LOOK) {
    const s = [...sheets].find((x) => x && typeof x.href === 'string' && new URL(x.href).pathname.endsWith('/' + name));
    if (!s) continue;
    try {
      parts.push([...s.cssRules].map((r) => r.cssText).join('\n'));
    } catch { /* told: another origin's sheet isn't readable: the frame goes without it */ }
  }
  parts.push(RESET);
  return parts.join('\n');
}

/** A frame's root: the app's tokens, and the page's own colour scheme. An
 *  iframe whose scheme differs from its page's gets an opaque backdrop from
 *  the browser, so it can't be `light dark` while the page is one of them.
 *  `zoom` is its share of the large controls' (`frameZoom`, zoom.js). */
export function frameRoot(tokens, scheme, font, zoom = '') {
  return `:root{${tokens};${zoom}color-scheme:${scheme || 'normal'}}html,body{margin:0;background:transparent;color:var(--fg-primary);font:13px/1.45 ${font}}`;
}

/** A frame's root as the page looks now: its tokens and colour scheme from
 *  `style` (the root's computed style), and `font`. Sent when a frame
 *  starts and again whenever the page's look changes. */
export function frameLook(style, font, zoom = '') {
  const tokens = THEME.map((t) => `${t}:${style.getPropertyValue(t).trim()}`).join(';');
  return frameRoot(tokens, style.colorScheme, font, zoom);
}
