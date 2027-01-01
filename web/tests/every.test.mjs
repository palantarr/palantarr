// A timer that rests while the tab is hidden. Run with
// `node --test web/tests/*.test.mjs`.
import { test, mock } from 'node:test';
import assert from 'node:assert/strict';
import { every } from '../lib/every.js';

function page() {
  const doc = new EventTarget();
  doc.hidden = false;
  doc.show = (shown) => { doc.hidden = !shown; doc.dispatchEvent(new Event('visibilitychange')); };
  return doc;
}

test('it runs every turn while shown, none while hidden, and once on coming back', () => {
  mock.timers.enable({ apis: ['setInterval'] });
  try {
    const doc = page();
    let runs = 0;
    const stop = every(1000, () => runs++, doc);
    mock.timers.tick(2000);
    assert.equal(runs, 2);
    doc.show(false);
    mock.timers.tick(5000);
    assert.equal(runs, 2, 'hidden');
    doc.show(true);
    assert.equal(runs, 3, 'the turns missed, once');
    doc.show(false);
    doc.show(true);
    assert.equal(runs, 3, 'nothing missed, nothing run');
    stop();
    mock.timers.tick(5000);
    doc.show(false);
    doc.show(true);
    assert.equal(runs, 3, 'stopped');
  } finally {
    mock.timers.reset();
  }
});
