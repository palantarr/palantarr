// The page before the app runs: it says "Loading…" itself, so what keeps the
// app from starting is said by a script of its own. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const read = (name) => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8');

/** The page as it starts, `starting.js` run in it: `tell(type, event)` sends
 *  its window one; `main` and `doctor` are what they say. */
function page() {
  const node = (over = {}) => ({ textContent: '', children: [], append(...c) { this.children.push(...c); }, addEventListener(_, f) { this.click = f; }, ...over });
  const doctor = node({ textContent: 'Checking…' });
  const starting = node({ textContent: 'Loading…', replaceWith(n) { shown.now = n; } });
  const shown = { now: starting };
  const on = {};
  let reloads = 0;
  const window = { addEventListener: (type, f) => { on[type] = f; } };
  vm.runInNewContext(read('starting.js'), {
    window,
    console: { error: () => {} },
    location: { reload: () => { reloads += 1; } },
    document: {
      createElement: (tag) => node({ tag }),
      getElementById: (id) => ({ starting: shown.now === starting ? starting : null, 'doctor-label': doctor })[id] ?? null,
    },
  });
  return {
    tell: (type, e) => on[type](e),
    painted: () => { shown.now = node({ textContent: 'Home' }); },
    main: () => shown.now.textContent + shown.now.children.map((c) => c.textContent ?? c).join(''),
    doctor: () => doctor.textContent,
    reload: () => { shown.now.children.at(-1).click(); return reloads; },
  };
}

test('the page runs it before the app, and says it is starting where it looks', () => {
  const html = read('app.html');
  assert.ok(html.indexOf('<script src="starting.js">') > 0);
  assert.ok(html.indexOf('<script src="starting.js">') < html.indexOf('src="app.js"'));
  assert.match(html, /<div id="starting" class="loading">/);
});

test("an app whose files don't load, or that stops as it starts, says so with a Reload", () => {
  const gone = page();
  gone.tell('error', { target: { tagName: 'SCRIPT', type: 'module' } });
  assert.match(gone.main(), /^The app didn't start: its files didn't load \(/);
  assert.equal(gone.doctor(), 'Not checked');
  assert.equal(gone.reload(), 1);

  const faulty = page();
  faulty.tell('error', { target: {}, message: 'x is not defined' });
  assert.match(faulty.main(), /^The app didn't start: x is not defined/);

  const refused = page();
  refused.tell('unhandledrejection', { reason: new Error('no storage') });
  assert.match(refused.main(), /^The app didn't start: no storage/);
});

test('once the app has drawn anything, or for a picture or a stylesheet, it says nothing', () => {
  const drawn = page();
  drawn.painted();
  drawn.tell('unhandledrejection', { reason: new Error('later') });
  assert.equal(drawn.main(), 'Home');
  const picture = page();
  picture.tell('error', { target: { tagName: 'IMG' } });
  picture.tell('error', { target: { tagName: 'SCRIPT', type: '' } });
  assert.equal(picture.main(), 'Loading…');
});
