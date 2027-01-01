// No listing's picture is taken of a palantarr the Doctor minds something of.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { healthy } from '../../../crates/sdk/e2e/doctor.mjs';

const LOGIN = { id: 'login', label: 'Sign-in', ok: true, message: 'Required' };
const report = (health, ...checks) => [...checks, { health }].map((l) => `${JSON.stringify(l)}\n`).join('');
/** A page whose Doctor answers each of `reports` in turn, then the last again. */
const asked = (...reports) => ({
  request: { get: async () => ({ ok: () => true, status: () => 200, text: async () => (reports.length > 1 ? reports.shift() : reports[0]) }) },
});

test('a healthy palantarr may be shown', async () => {
  await healthy(asked(report('green', LOGIN)));
});

test("one that isn't is refused, with what the Doctor minds", async () => {
  const amber = report('amber', LOGIN, { id: 'plugin-check:shelf:up', label: 'Shelf: reachable', ok: false, message: 'refused' });
  await assert.rejects(healthy(asked(amber)), /Shelf: reachable: refused/);
  await assert.rejects(healthy(asked(report('unknown'))), /unknown/, 'nothing checked is no health');
});

test('it waits, for as long as it may, for what was just set up', async () => {
  const amber = report('amber', { id: 'x', label: 'X', ok: false, message: 'not yet' });
  const page = asked(amber, amber, report('green', LOGIN));
  const paths = [];
  const get = page.request.get;
  page.request.get = (path) => { paths.push(path); return get(path); };
  await healthy(page, { within: 1000, every: 1 });
  assert.deepEqual(paths, ['/api/v1/doctor', '/api/v1/doctor?fresh=true', '/api/v1/doctor?fresh=true'], "past what its checks answered before");
  await assert.rejects(healthy(asked(amber), { within: 5, every: 1 }), /not yet/);
});

test("a Doctor that can't be read is no health", async () => {
  await assert.rejects(healthy({ request: { get: async () => ({ ok: () => false, status: () => 502, text: async () => '<html>' }) } }), /502/);
});
