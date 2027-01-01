// Nothing is hover-only (199): whatever a hover shows in another element, a
// keyboard, remote or pad shows too, by a focus variant in the same rule.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const SHEETS = ['../linear.css', '../styles.css'];
const REVEALS = /\b(opacity|display|visibility)\s*:/;

/** Each rule's selector list and declarations, comments and at-rules' own
 *  braces aside. */
function rules(css) {
  const flat = css.replace(/\/\*[\s\S]*?\*\//g, '');
  return [...flat.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, sel, body]) => ({
    selectors: sel.split(',').map((s) => s.trim()).filter(Boolean),
    body,
  }));
}

test('a hover that shows another element has a focus variant beside it', () => {
  const missing = [];
  for (const sheet of SHEETS) {
    for (const { selectors, body } of rules(readFileSync(new URL(sheet, import.meta.url), 'utf8'))) {
      if (!REVEALS.test(body)) continue;
      const reveals = selectors.filter((s) => /:hover\s*[>+~ ]\s*\S/.test(s));
      if (reveals.length && !selectors.some((s) => /:focus-(visible|within)/.test(s))) {
        missing.push(`${sheet}: ${reveals.join(', ')}`);
      }
    }
  }
  assert.deepEqual(missing, []);
});

test("a primary button keeps its colour under the pointer: its ink is for that", () => {
  const over = [];
  for (const sheet of SHEETS) {
    for (const { selectors, body } of rules(readFileSync(new URL(sheet, import.meta.url), 'utf8'))) {
      if (!/\bbackground(-color)?\s*:/.test(body)) continue;
      over.push(...selectors.filter((s) => /^\.btn:(hover|active|focus)/.test(s) && !s.includes(':not(.btn-primary)')));
    }
  }
  assert.deepEqual(over, []);
});
