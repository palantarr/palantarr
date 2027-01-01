// What a capture approves before its pictures are taken.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { approve } from '../../../crates/sdk/e2e/grants.mjs';

const ASKED = [
  { consumer: 'shelf', capability: 'indexer.search', approved: null },
  { consumer: 'shelf', capability: 'fetches.reader', approved: null },
  { consumer: 'shelf', capability: 'runs.binder', approved: null },
  { consumer: 'shelf', capability: 'hears.*', approved: true },
];

/** A page of a server that's asked for ASKED, and what's approved there. */
function asking({ launcher = false, ok = true } = {}) {
  const given = [];
  const get = async () => ({ ok: () => true, json: async () => ({ grants: ASKED, launcher }) });
  const put = async (path, { data }) => {
    given.push([path, data]);
    return { ok: () => ok, text: async () => 'no such set' };
  };
  return { given, page: { request: { get, put } } };
}

const approved = (capability) => [`/api/v1/broker/grants/shelf/${encodeURIComponent(capability)}`, { approved: true }];

test('all that plugins ask for is approved, their files too, but programs where none can run', async () => {
  const { page, given } = asking();
  await approve(page);
  assert.deepEqual(given, [approved('indexer.search'), approved('fetches.reader')]);
});

test('programs too where they can', async () => {
  const { page, given } = asking({ launcher: true });
  await approve(page);
  assert.deepEqual(given.at(-1), approved('runs.binder'));
});

test('one refused is told', async () => {
  await assert.rejects(approve(asking({ ok: false }).page), /shelf's indexer\.search: no such set/);
});
