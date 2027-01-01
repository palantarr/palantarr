// Every call the app makes of its API client gives it only what it takes: a
// value more is dropped without a word. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const asked = [];
globalThis.location = new URL('https://palantarr.example/');
globalThis.localStorage = { getItem: () => null, setItem: () => {}, removeItem: () => {} };
globalThis.window = Object.assign(new EventTarget(), { location: globalThis.location });
globalThis.fetch = async (url) => { asked.push(String(url)); return new Response('{}', { headers: { 'content-type': 'application/json' } }); };
const { api } = await import('../lib/api.js');

/** How many values are between the bracket before `text[from]` and the one
 *  closing it; Infinity where one spreads (`...`). */
function values(text, from) {
  let [depth, quote, n, some] = [0, null, 0, false];
  for (let i = from; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (c === '\\') i++;
      else if (c === quote) quote = null;
      continue;
    }
    if (!depth && c === ')') return n + (some ? 1 : 0);
    if (!depth && text.startsWith('...', i)) return Infinity;
    if ('"\'`'.includes(c)) quote = c;
    else if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) depth--;
    else if (!depth && c === ',') { n++; some = false; continue; }
    if (c.trim()) some = true;
  }
  throw new Error('no closing bracket');
}

/** How many values `fn` takes. */
const taken = (fn) => {
  const text = fn.toString();
  const one = text.match(/^(?:async )?(\w+) =>/);
  return one ? 1 : values(text, text.indexOf('(') + 1);
};

test('values are counted, whatever is inside them', () => {
  assert.equal(values('a, [b, c], f(d, e), "x, y")', 0), 4);
  assert.equal(values(')', 0), 0);
  assert.equal(values('a, { b, c },\n)', 0), 2);
  assert.equal(values('a, ...rest)', 0), Infinity);
  assert.deepEqual([(a) => a, (a, b = [1, 2], { c, d } = {}) => [a, b, c, d], () => 0].map(taken), [1, 3, 0]);
});

test('no call of the API client gives more than it takes', () => {
  const root = fileURLToPath(new URL('../../', import.meta.url));
  const files = execFileSync('git', ['ls-files', 'web/app.js', 'web/lib/*.js'], { cwd: root, encoding: 'utf8' }).trim().split('\n');
  let calls = 0;
  const over = [];
  for (const file of files) {
    const text = readFileSync(root + file, 'utf8');
    for (const m of text.matchAll(/(?<![\w.])api\.(\w+)\(/g)) {
      if (typeof api[m[1]] !== 'function') continue;
      calls++;
      const [given, takes] = [values(text, m.index + m[0].length), taken(api[m[1]])];
      if (given !== Infinity && given > takes) over.push(`${file}: api.${m[1]} is given ${given} and takes ${takes}`);
    }
  }
  assert.ok(calls > 50, `${calls} calls found`);
  assert.deepEqual(over, []);
});

test("whether a viewer is ready is asked for the item's own types", async () => {
  await api.viewerAvailable('shelf', 'reader', ['nes', 'snes']);
  assert.equal(new URL(asked.at(-1), location).searchParams.get('types'), 'nes,snes');
});
