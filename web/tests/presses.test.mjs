// Every screen's buttons go through el's hold (lib/el.js), so one pressed
// twice does its work once: none listens for a press with work of its own
// around it. A plugin's screen has no form either: the sandbox of a frame
// blocks submitting one, silently. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';

const web = new URL('../', import.meta.url);
const scripts = (folder) => readdirSync(new URL(folder, web)).filter((f) => f.endsWith('.js')).map((f) => `${folder}${f}`);
const screens = readdirSync(new URL('../plugins/', web)).map((p) => `../plugins/${p}/ui/`).filter((ui) => existsSync(new URL(ui, web))).flatMap(scripts);

/** Where a line of `paths` matches `pattern`. */
const lines = (paths, pattern) => paths.flatMap((path) => readFileSync(new URL(path, web), 'utf8').split('\n')
  .flatMap((line, i) => (pattern.test(line) ? [`${path}:${i + 1}`] : [])));

test('work a press starts is held by el, or by held()', () => {
  const found = lines(['app.js', ...scripts('lib/'), ...screens], /(addEventListener\('(click|submit)',|\.on(click|submit) =) *async\b/);
  assert.deepEqual(found, [], "give el the handler (onclick, onsubmit), or wrap it in the host's held()");
});

test("a plugin's screen submits no form", () => {
  assert.deepEqual(lines(screens, /<form\b|(createElement|el)\('form'|type="submit"/), [], 'a button, and Enter in the box');
});
