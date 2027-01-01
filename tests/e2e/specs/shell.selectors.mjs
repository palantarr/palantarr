// What the shell's specs find: its own markup (web/app.html, web/app.js,
// web/lib), the same on every route, and the API answers they stand in for.

export { HEADING, SIDEBAR, browseList, byTypeLinks } from './screens.selectors.mjs';

/** The toast, saying what just happened. */
export const TOAST = '#toast';
/** The health light's words at the sidebar's foot. */
export const HEALTH_LABEL = '#doctor-label';
/** The sidebar's Search… button, opening the palette. */
export const SEARCH_BUTTON = '#search-btn';
/** The palette, while it's open. */
export const PALETTE = '#palette';
/** The palette's input. */
export const PALETTE_INPUT = '#palette input';
/** The palette's line when its search has nothing to show. */
export const PALETTE_EMPTY = '#palette .palette-empty';
/** The page while the inspector is open. */
export const INSPECTOR_OPEN = 'body.with-inspector';
/** The inspector's contents. */
export const INSPECTOR = '#inspector';
export const INSPECTOR_HEAD = '#inspector .inspector-head';
/** The inspector's hero header, backdrop, poster, actions, fields grid and collapsed Details block. */
export const INSPECTOR_HERO = '#inspector .inspector-hero';
export const INSPECTOR_BACKDROP = '#inspector .inspector-backdrop';
export const INSPECTOR_POSTER = '#inspector .inspector-poster';
export const INSPECTOR_ACTIONS = '#inspector .inspector-actions';
export const INSPECTOR_FIELDS = '#inspector .inspector-fields';
export const INSPECTOR_DETAILS = '#inspector details.inspector-details';
/** The banner offering a newer version. */
export const UPDATE_BANNER = '#update-banner';
/** The signed-in user's name at the sidebar's foot (opens Your settings). */
export const USER_NAME = '#user-menu .user-name';
/** The sidebar's Settings and Documentation buttons. */
export const SETTINGS_BUTTON = '#settings-btn';
export const DOCS_BUTTON = '#docs-btn';
/** The collapsible Activity section container and sidebar footer rows. */
export const NAV_ACTIVITY = '#nav-activity-views';
export const SIDEBAR_FOOT = '.sidebar-foot';
export const DOCTOR_INDICATOR = '#doctor-indicator';
/** The instance's name at the top of the sidebar. */
export const BRAND_NAME = '#brand-name';
/** A dialog of the shell's (Settings, Your settings, the docs, Home's). */
export const DIALOG = '[role="dialog"]';
/** A widget card on Home's grid. */
export const HOME_WIDGET = '.home-grid .grid-stack-item';
/** A widget's inner card on Home's grid. */
export const HOME_WIDGET_CARD = '.home-grid .home-widget-card';
/** A check row on the Doctor page. */
export const DOCTOR_ROW = 'main .rows .row';
/** The Doctor's and health light's text while checks are still running. */
export const DOCTOR_CHECKING = 'Checking…';
/** A doc card on the Documentation viewer's index. */
export const DOCS_CARD = '.docs-card';

/** The merged search's address, with any query. */
export const SEARCH_API = /\/api\/v1\/search(\?|$)/;
/** The library's counts by media type. */
export const LIBRARY_SUMMARY_API = /\/api\/v1\/library\/summary(\?|$)/;
/** The media types. */
export const MEDIA_TYPES_API = /\/api\/v1\/media-types(\?|$)/;
/** The count beside a sidebar link. */
export const NAV_COUNT = '.nav-count';
/** The Doctor's address, with any query. */
export const DOCTOR_API = /\/api\/v1\/doctor(\?|$)/;

/** A search result of no real plugin, for the palette and the inspector. */
export const probeItem = (fields = {}) => ({
  plugin: 'probe', media_type: 'probe', id: 'probe-1', title: 'Probe title', in_library: false, fields: {}, ...fields,
});

/** `url`'s answers on `page` changed by `change` (the server's JSON in,
 *  what the page gets out). */
export async function rewrite(page, url, change) {
  // Its routes end with the test: the page fixture unroutes them all
  // (ignoring answers still on their way) in its teardown.
  await page.route(url, async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: change(await response.json()) });
  });
}

/** Clicks `selector` twice in one go, as a double press lands before the
 *  first has drawn anything. */
export async function clickTwice(page, selector) {
  await page.locator(selector).first().evaluate((node) => { node.click(); node.click(); });
}

/** The signed-in user's settings, as the server keeps them. */
export async function settingsOf(page) {
  return (await page.request.get('/api/v1/settings')).json();
}

/** The signed-in user's settings on `page` stood in for: `kept` to begin
 *  with, changed there as the server would, so nothing they set is stored.
 *  `refuse` says why a save is refused. Answers what's kept as it changes. */
export async function ownSettings(page, kept = {}, { refuse } = {}) {
  const own = { kept };
  await page.route(/\/api\/v1\/settings$/, (route) => {
    if (route.request().method() === 'PATCH') {
      if (refuse) return route.fulfill({ status: 500, json: { error: refuse } });
      const next = { ...own.kept, ...route.request().postDataJSON() };
      own.kept = Object.fromEntries(Object.entries(next).filter(([, v]) => v !== null));
    }
    return route.fulfill({ json: own.kept });
  });
  return own;
}
