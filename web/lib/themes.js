// Plugins' themes (`shell.theme` fills) and always-on styles (`shell.style`
// fills): stylesheets the app applies to itself, on its own origin.

function trustedStylesheets(fills, inApp, slot) {
  const trusted = new Set(Array.isArray(inApp) ? inApp : []);
  return (Array.isArray(fills) ? fills : []).filter(
    (f) => f && f.slot === slot && trusted.has(f.plugin) && f.content && f.content.kind === 'stylesheet' && f.content.stylesheet,
  );
}

/** The theme fills the app may offer and apply: a stylesheet runs on the
 *  app's origin, where it could read the page through selectors and send it
 *  out through `url()`, so only from plugins whose screens run in-app
 *  (built in, signed, or set so by an admin). */
export function themes(fills, inApp) {
  return trustedStylesheets(fills, inApp, 'shell.theme');
}

/** Always-on stylesheet fills (`shell.style`), held to the same in-app trust
 *  boundary as `shell.theme`. */
export function shellStyles(fills, inApp) {
  return trustedStylesheets(fills, inApp, 'shell.style');
}
