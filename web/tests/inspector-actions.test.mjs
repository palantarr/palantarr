// An item's actions in the inspector: the app's buttons and plugins' action
// fills share one row that wraps in the narrow panel. A framed fill can't
// size itself to its content's width, so it takes a line of its own rather
// than be squeezed beside the buttons.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../linear.css', import.meta.url), 'utf8');

/** The declarations of the rule whose selector is exactly `selector`. */
function rule(selector) {
  const at = css.indexOf('\n' + selector + ' {');
  assert.ok(at >= 0, `no rule for ${selector}`);
  const body = css.slice(css.indexOf('{', at) + 1, css.indexOf('}', at));
  return Object.fromEntries(body.split(';').map((d) => d.split(':').map((s) => s.trim())).filter(([k]) => k));
}

test('the actions wrap, each at its own height', () => {
  const r = rule('.inspector-actions');
  assert.equal(r.display, 'flex');
  assert.equal(r['flex-wrap'], 'wrap');
  assert.equal(r['align-items'], 'flex-start');
});

test("a framed action fill takes a line of its own, spaced by the row's gap", () => {
  const r = rule('.inspector-actions .fill-component');
  assert.equal(r.flex, '1 1 100%');
  assert.equal(r['margin-top'], '0');
});

test("an in-app action fill sits with the buttons, no wider than the panel", () => {
  const r = rule('.inspector-actions .fill-component:has(> .plugin-in-app)');
  assert.equal(r.flex, '0 1 auto');
  assert.equal(r['min-width'], '0');
  assert.equal(r['max-width'], '100%');
});
