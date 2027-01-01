// The app's look is in its stylesheets: its own markup names classes, and
// keeps an inline style only for a value it computes (a colour, a span).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

const web = new URL('../', import.meta.url);
const sources = () => [
  'app.js',
  ...readdirSync(new URL('lib/', web)).filter((f) => f.endsWith('.js')).map((f) => 'lib/' + f),
];

test('no constant inline style in the app', () => {
  const found = sources().flatMap((f) =>
    readFileSync(new URL(f, web), 'utf8').split('\n')
      .map((line, i) => [f + ':' + (i + 1), line])
      .filter(([, line]) => /style: ['"`][^'"`$]*['"`]\s*[,}]/.test(line)));
  assert.deepEqual(found.map(([at]) => at), []);
});

test('the drawer is placed in styles.css and drawn in linear.css', () => {
  const base = readFileSync(new URL('styles.css', web), 'utf8');
  const drawer = base.slice(base.indexOf('A phone: the sidebar is a drawer'));
  for (const look of ['box-shadow', 'transition', 'background', 'safe-area-inset-bottom']) {
    assert.ok(!drawer.slice(0, drawer.indexOf('.card {')).includes(look), look + ' in styles.css');
  }
});

test('core stylesheets define no plugin-specific player, reader, emulator or cover rules', () => {
  for (const file of ['styles.css', 'linear.css']) {
    const css = readFileSync(new URL(file, web), 'utf8');
    for (const bad of [/\.player-/, /\.reader-/, /\.emulator-/, /\.covers\b/, /\.cover-/]) {
      assert.doesNotMatch(css, bad, `${file} must not define plugin-specific ${bad}`);
    }
  }
});
