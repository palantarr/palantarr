// What the Calendar's screen is checked by: its own markup
// (plugins/calendar/ui/calendar.js) and EventCalendar's.

/** The screen's element, in the page or its frame. */
export const SCREEN = 'palantarr-calendar';
/** The month (or list) shown, as EventCalendar titles it. */
export const TITLE = '.ec-title';
/** A day's cell in the month grid. */
export const DAY = '.ec-day';
/** An event drawn on the calendar. */
export const EVENT = '.ec-event';
/** The "+N more" overflow link on a busy day. */
export const MORE_LINK = '.ec-more-link';
/** The media-type filter pills bar above the calendar. */
export const FILTER_BAR = '.cal-filters';
/** A media-type filter pill button. */
export const FILTER_PILL = '.cal-filters button.chip';
/** The expanded cluster dialog/list when clicking a collapsed plugin cluster. */
export const CLUSTER_PANEL = '.cal-cluster-panel';
/** Where the server answers the merged calendar. */
export const CALENDAR_API = '**/api/v1/calendar?*';

/** The merged calendar's answer for `url`'s range: `entries` and `failures`. */
export function fakeCalendar(url, entries = [], failures = []) {
  const q = new URL(url).searchParams;
  return { start: q.get('start'), end: q.get('end'), entries, failures };
}
