// Failed saves and reads, told rather than swallowed. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { saving, reading, readAll, failureNotice } from '../lib/failures.js';
import { HOST_HELPERS } from '../lib/el.js';

// Just enough of a document for a notice: elements with children and listeners.
class FakeNode {
  constructor(tag) { Object.assign(this, { tag, listeners: {}, children: [], className: '', textContent: '' }); }
  setAttribute() {}
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
  get text() { return this.textContent + this.children.map((c) => (typeof c === 'string' ? c : c.text)).join(''); }
}
globalThis.document = { createElement: (tag) => new FakeNode(tag) };

/** console.error's calls while `run` runs. */
async function logged(run) {
  const orig = console.error;
  const calls = [];
  console.error = (...a) => calls.push(a);
  try { await run(); } finally { console.error = orig; }
  return calls;
}

test('a failed save is told, and answers nothing', async () => {
  const told = [];
  const save = saving((m, isError) => told.push([m, isError]));
  assert.equal(await save(async () => { throw new Error('offline'); }), undefined);
  assert.deepEqual(told, [['Not saved: offline', true]]);
});

test('a save that works is told nothing, and answers its value', async () => {
  const told = [];
  const save = saving((m) => told.push(m));
  assert.equal(await save(async () => 7), 7);
  assert.deepEqual(told, []);
});

test('reads answer their values, a failed one its fallback and its name', async () => {
  let read;
  await logged(async () => {
    read = await readAll({
      types: [Promise.resolve([1]), []],
      plugins: [Promise.reject(new Error('down')), []],
      me: [Promise.resolve(null), null],
    });
  });
  const { values, failed } = read;
  assert.deepEqual(values, { types: [1], plugins: [], me: null });
  assert.deepEqual(failed, ['plugins']);
});

test('a failed read is logged, and with a retry, shown with its reason and a Retry', async () => {
  let read;
  let retried = 0;
  const calls = await logged(async () => {
    read = await readAll({
      'media types': [Promise.reject(new Error('HTTP 503')), []],
      names: [Promise.resolve({ a: 'A' }), {}],
    }, () => { retried += 1; });
  });
  assert.deepEqual(read.values, { 'media types': [], names: { a: 'A' } });
  assert.equal(calls.length, 1);
  assert.match(read.notice.text, /Couldn't load media types: HTTP 503/);
  read.notice.children.find((c) => c.tag === 'button').listeners.click();
  assert.equal(retried, 1);

  const fine = await readAll({ names: [Promise.resolve({}), {}] }, () => {});
  assert.equal(fine.notice, null);
  const shell = await logged(async () => { read = await readAll({ me: [Promise.reject(new Error('down')), null] }); });
  assert.equal(read.notice, null, 'no retry, no notice: the shell tells its own');
  assert.equal(shell.length, 1, 'but logged all the same');
});

test('a screen reads through the host API the same readAll', () => {
  assert.equal(HOST_HELPERS.readAll, readAll);
});

test('the notice names what failed, once until that changes', () => {
  const notice = failureNotice();
  assert.equal(notice([]), null);
  assert.equal(notice(['plugins', 'media types']), "Couldn't load plugins, media types from the server");
  assert.equal(notice(['plugins', 'media types']), null, 'the same failures again');
  assert.equal(notice([]), null);
  assert.equal(notice(['plugins']), "Couldn't load plugins from the server");
});

test("one of the shell's reads answers its value, or its fallback, logged and told", async () => {
  const told = [];
  const read = reading((m, isError) => told.push([m, isError]));
  assert.equal(await read('branding', Promise.resolve(7), null), 7);
  let got;
  const calls = await logged(async () => { got = await read('branding', Promise.reject(new Error('down')), null); });
  assert.equal(got, null);
  assert.equal(calls.length, 1);
  assert.deepEqual(told, [["Couldn't load branding from the server: down", true]]);
});

// What a screen or the shell couldn't read or run is said through `failed`
// (or `partFailed`): logged, with why, and a Retry. A sentence of its own in
// a notice has neither.
test("what couldn't be read is said through failed, with a Retry, in every screen and the shell", () => {
  const repo = new URL('../../', import.meta.url);
  const js = (dir) => readdirSync(new URL(dir, repo)).filter((f) => f.endsWith('.js')).map((f) => dir + f);
  const screens = ['plugins/', 'crates/'].flatMap((top) => readdirSync(new URL(top, repo)).map((name) => `${top}${name}/ui/`))
    .filter((dir) => existsSync(new URL(dir, repo))).flatMap(js);
  const own = /class: '(notice|muted|empty-state)[^']*'.*\b(e|err|error)(\.message| && )/;
  const found = ['web/app.js', ...js('web/lib/'), ...screens].flatMap((path) => readFileSync(new URL(path, repo), 'utf8').split('\n')
    .flatMap((line, i) => (own.test(line) ? [`${path}:${i + 1}`] : [])));
  assert.deepEqual(found, []);
});
