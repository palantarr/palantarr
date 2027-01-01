// Failed saves and reads, told to the user rather than swallowed: a change
// that didn't save would otherwise show, then revert on reload unannounced.

/** What a failed save says: "Not saved: " and why. */
export const notSaved = (e) => `Not saved: ${(e && e.message) || e}`;

/** A runner for saves: `save(work)` answers what `work` answers, or, when it
 *  fails, tells `notify(message, true)` and answers undefined. */
export function saving(notify) {
  return async (work) => {
    try {
      return await work();
    } catch (e) {
      notify(notSaved(e), true);
      return undefined;
    }
  };
}

/** `reads` (name → [promise, fallback]), settled: the screens' readAll
 *  (lib/el.js), whose failures are logged; the shell tells them through
 *  failureNotice. */
export { readAll } from './el.js';

/** A runner for one of the shell's reads: `read(name, promise, fallback)`
 *  answers what `promise` does, or, when it failed, `fallback`, logged and
 *  told through `notify(message, true)` (a background read: the page goes
 *  on without it, and it's read again next time). */
export function reading(notify) {
  return async (name, promise, fallback) => {
    try {
      return await promise;
    } catch (e) {
      console.error(`Couldn't load ${name}:`, e);
      notify(`Couldn't load ${name} from the server: ${(e && e.message) || e}`, true);
      return fallback;
    }
  };
}

/** `notice(failed)`: the message for reads that failed, or null when none
 *  did or they're the ones last told. */
export function failureNotice() {
  let last = '';
  return (failed) => {
    const key = failed.join(', ');
    const told = key === last;
    last = key;
    return key && !told ? `Couldn't load ${key} from the server` : null;
  };
}
