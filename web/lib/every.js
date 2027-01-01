// A timer that rests while the tab is hidden: `fn` every `ms` while shown,
// and once on coming back if a turn was missed. Returns what stops it.
export function every(ms, fn, doc = globalThis.document) {
  let missed = false;
  const tick = () => {
    if (doc.hidden) missed = true;
    else fn();
  };
  const shown = () => {
    if (doc.hidden || !missed) return;
    missed = false;
    fn();
  };
  const timer = setInterval(tick, ms);
  doc.addEventListener('visibilitychange', shown);
  return () => {
    clearInterval(timer);
    doc.removeEventListener('visibilitychange', shown);
  };
}
