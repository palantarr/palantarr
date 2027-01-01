// Every address of the app's own that its code, a plugin's screen or a plugin
// gives is one the app has: any other opens Home without a word. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const read = (file) => readFileSync(root + file, 'utf8');

/** The names in `text` it gives as the app's addresses: with a query, or as a
 *  link's or the page's own. */
const given = (text) => [
  ...text.matchAll(/["'`]#([a-z][\w-]*)\?/g),
  ...text.matchAll(/(?:navigate\(|location\.hash = |\bhref: |\blink: (?:Some\()?)["'`]#([a-z][\w-]*)["'`]/g),
].map((m) => m[1]);

test('an address given is found, and what only looks like one is not', () => {
  assert.deepEqual(given('href: `#search?q=${q}`; navigate("#plugins"); location.hash = \'#home\''), ['search', 'plugins', 'home']);
  assert.deepEqual(given('querySelector("#ejs-player"); color: "#abcdef"'), []);
});

test("every address of the app's own opens something", () => {
  const routes = [...read('web/app.js').match(/^const ROUTES = \{\n([^}]*)\}/m)[1].matchAll(/^ {2}(\w+):/gm)].map((m) => m[1]);
  assert.ok(routes.includes('home'));
  const files = execFileSync('git', ['ls-files', 'web/app.js', 'web/lib/*.js', 'plugins/*/ui/*.js', 'plugins/*/src/*.rs', 'crates/*/src/*.rs'], { cwd: root, encoding: 'utf8' }).trim().split('\n');
  const all = files.flatMap((file) => given(read(file)).map((name) => ({ file, name })));
  assert.ok(all.length > 20, 'some are given');
  assert.deepEqual(all.filter(({ name }) => !routes.includes(name)), []);
});
