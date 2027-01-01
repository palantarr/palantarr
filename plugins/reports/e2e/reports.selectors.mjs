// What Reports is checked by (ui/reports.js, ui/draw.js).

/** The screen's element. */
export const REPORTS = 'palantarr-reports';
/** Its run call, as the app sends it. */
export const RUN_CALL = '/api/v1/plugins/reports/app/run';
/** A report in the list, and the one open. */
export const CARD = '.report-card';
export const ACTIVE = /active/;
export const OPEN = '.report-card.active';
/** A report card's name. */
export const CARD_NAME = '.name > span:first-child';
/** The new report's name box. */
export const NAME = 'Report name';
/** The preview, and its text while a run is out. */
export const PREVIEW = '.preview';
export const RUNNING = 'Running…';
/** The app's dialog (in the page, framed screen or not), titled with the plugin's id. */
export const DIALOG = { name: 'reports' };
