// What History is checked by (ui/history.js).

/** The screen's element. */
export const HISTORY = 'palantarr-history';
/** Its backend call, as the app sends it. */
export const HISTORY_CALL = '/api/v1/plugins/activity/app/history';
/** What it shows once loaded: rows, or that none match. */
export const ROW = '.row';
export const EMPTY = 'No history events match these filters.';
/** What it shows when the call fails. */
export const NOT_LOADED = /Couldn't load history/;
/** A highlighted filter button. */
export const CHOSEN = /btn-primary/;
