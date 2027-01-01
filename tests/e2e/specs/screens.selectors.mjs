// What every screen is checked by: the shell's own markup (web/app.js,
// web/lib/frame.js), the same on every screen.

/** The sidebar, there once the app has booted. */
export const SIDEBAR = '.sidebar';
/** A screen's heading: the view's label. */
export const HEADING = 'main h1, main h2';
/** A notice: something went wrong, said on the screen (the shell's and a screen's own). */
export const NOTICE = '.notice';
/** A plugin's sandboxed frame; it has a height once its screen started. */
export const FRAME = 'main iframe.plugin-frame';
/** What a screen shows until it has drawn. */
export { loadingIn } from '@palantarr/e2e';
/** The shell's answer for a view no live plugin offers. */
export const NOT_OFFERED = 'Not offered right now';
/** The sidebar's link to one view for one media type. */
export const byTypeLinks = (plugin, id) => `${SIDEBAR} a[href*="plugin=${plugin}&id=${id}&type="]:not(.nav-filter-link)`;
/** The links to the values media type `label` is browsed by, in the sidebar. */
export const browseList = (page, label) => page.locator(`${SIDEBAR} .nav-browse[aria-label="${label}"]`);
/** The sidebar's link to a view. */
export const viewLink = (plugin, id) => `${SIDEBAR} a[href*="plugin=${plugin}&id=${id}"]`;
