// Every control a real button or link (199): nothing else in the app's or a
// plugin's screens takes a click or a key, so a keyboard, remote, pad or
// screen reader finds each one. A backdrop closing on a click beside its
// panel, a panel keeping a click from it, and a container's Escape aren't
// controls.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';

const ROOT = new URL('../../', import.meta.url);
const CONTROLS = new Set(['button', 'a', 'input', 'select', 'textarea', 'label', 'summary', 'iframe', 'form']);
const NOT_A_CONTROL = [
  /onclick: \(e\) => e\.stopPropagation\(\)\s*([,}]|$)/,
  /onclick: \(e\) => \{ if \(e\.target === \w+\)/,
  /onkeydown: \(e\) => \{ if \(e\.key === 'Escape'\)/,
];

function sources() {
  const web = ['web/app.js', ...readdirSync(new URL('web/lib/', ROOT)).filter((f) => f.endsWith('.js')).map((f) => `web/lib/${f}`)];
  const plugins = readdirSync(new URL('plugins/', ROOT), { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .flatMap((d) => {
      try {
        return readdirSync(new URL(`plugins/${d.name}/ui/`, ROOT)).filter((f) => f.endsWith('.js')).map((f) => `plugins/${d.name}/ui/${f}`);
      } catch { return []; }
    });
  return [...web, ...plugins];
}

/** Each `el('<tag>', { … })` in `src`: its tag, attributes and line. */
function elements(src) {
  const found = [];
  const re = /\bel\('([a-z0-9]+)',\s*\{/g;
  let m;
  while ((m = re.exec(src))) {
    let i = m.index + m[0].length;
    for (let depth = 1; i < src.length && depth; i += 1) {
      if (src[i] === '{') depth += 1;
      else if (src[i] === '}') depth -= 1;
    }
    found.push({ tag: m[1], attrs: src.slice(m.index + m[0].length, i - 1), line: src.slice(0, m.index).split('\n').length });
  }
  return found;
}

test('only buttons and links take a click or a key', () => {
  const missing = [];
  for (const file of sources()) {
    for (const { tag, attrs, line } of elements(readFileSync(new URL(file, ROOT), 'utf8'))) {
      if (CONTROLS.has(tag) || !/\bon(click|keydown|dblclick)\s*:/.test(attrs)) continue;
      if (NOT_A_CONTROL.some((ok) => ok.test(attrs))) continue;
      missing.push(`${file}:${line} <${tag}>`);
    }
  }
  assert.deepEqual(missing, []);
});
