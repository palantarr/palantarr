// A framed screen's host call across postMessage, where a function can't
// go. The frame (frame.html) sends a progress callback as the mark below,
// keeps the callback, and calls it with each `progress` message for its
// call; the shell (frame.js) calls the host with a reporter in its place.

/** The mark a progress callback is sent as. */
export const PROGRESS = 'palantarr:progress';

/** A call's `args` as the shell calls the host with them: the progress
 *  mark becomes `report`; anything but a list is no arguments. */
export function shellArgs(args, report) {
  return (Array.isArray(args) ? args : []).map((a) => (a && typeof a === 'object' && a[PROGRESS] === true ? report : a));
}
