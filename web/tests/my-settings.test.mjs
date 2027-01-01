// A user's settings, changed a piece at a time: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { mergeSettings, settingsPatch, settingsStore } from '../lib/my-settings.js';

/** A server's settings: patched as the server patches them. */
function server(initial, wait = async () => {}) {
  const at = { kept: structuredClone(initial), patches: [] };
  at.load = async () => { await wait(); return structuredClone(at.kept); };
  at.patch = async (p) => {
    await wait();
    at.patches.push(p);
    at.kept = mergeSettings(at.kept, p);
    return structuredClone(at.kept);
  };
  return at;
}

test('a merge replaces the keys sent whole, removes those sent as null, and keeps the rest', () => {
  const before = { theme: 'dark', start_page: 'home', home: { a: 1, b: 2 } };
  assert.deepEqual(mergeSettings(before, { home: { a: 3 }, start_page: null }), { theme: 'dark', home: { a: 3 } });
  assert.deepEqual(before, { theme: 'dark', start_page: 'home', home: { a: 1, b: 2 } });
  assert.deepEqual(mergeSettings(null, { x: 1 }), { x: 1 });
});

test('a change is sent as the keys it changed, and null for those it removed', () => {
  assert.deepEqual(settingsPatch({ a: 1, b: [1], c: 'x' }, { a: 1, b: [1, 2], d: true }), { b: [1, 2], c: null, d: true });
  assert.deepEqual(settingsPatch({ a: { x: 1 } }, { a: { x: 1 } }), {});
  assert.deepEqual(settingsPatch({ a: 1 }, { a: undefined }), { a: null });
});

test('changes made at once are all kept', async () => {
  const wait = () => new Promise((r) => setTimeout(r, 5));
  const at = server({ theme: 'dark' }, wait);
  const store = settingsStore(at);
  await Promise.all([
    store.update((s) => { s.start_page = 'home'; }),
    store.update((s) => { s.sidebar_folded = { a: true }; }),
    store.update((s) => { delete s.theme; }),
  ]);
  assert.deepEqual(at.kept, { start_page: 'home', sidebar_folded: { a: true } });
});

test('a change sends only what it changed, so another writer\'s keys are kept', async () => {
  const at = server({ theme: 'dark', start_page: 'home' });
  const store = settingsStore(at);
  await store.get();
  at.kept.home = { widgets: [1] }; // another tab, or a test's own restore
  delete at.kept.start_page;
  const saved = await store.update((s) => { s.theme = 'light'; });
  assert.deepEqual(at.patches, [{ theme: 'light' }]);
  assert.deepEqual(at.kept, { theme: 'light', home: { widgets: [1] } });
  // What the server answered is what's kept from then on.
  assert.deepEqual(saved, at.kept);
  assert.deepEqual(await store.get(), at.kept);
});

test('a change that changes nothing sends nothing', async () => {
  const at = server({ theme: 'dark' });
  const store = settingsStore(at);
  assert.deepEqual(await store.update((s) => { s.theme = 'dark'; }), { theme: 'dark' });
  assert.deepEqual(at.patches, []);
});

test('a failed change is reported, and the next one still made', async () => {
  const at = server({});
  const store = settingsStore(at);
  await assert.rejects(store.update(() => { throw new Error('no'); }), /no/);
  assert.deepEqual(await store.update((s) => { s.a = 1; }), { a: 1 });
  assert.deepEqual(at.kept, { a: 1 });
});

test('settings are read once, and each reader gets its own copy', async () => {
  let reads = 0;
  const at = server({ theme: 'dark' });
  const store = settingsStore({ load: () => { reads++; return at.load(); }, patch: at.patch });
  const [a, b] = await Promise.all([store.get(), store.get()]);
  a.theme = 'light';
  assert.deepEqual(b, { theme: 'dark' });
  assert.deepEqual(await store.get(), { theme: 'dark' });
  await store.update((s) => { s.start_page = 'home'; });
  assert.deepEqual(await store.get(), { theme: 'dark', start_page: 'home' });
  assert.equal(reads, 1);
});

test('a settings read that fails is tried again', async () => {
  let fail = true;
  const store = settingsStore({
    load: async () => { if (fail) throw new Error('offline'); return { a: 1 }; },
    patch: async (p) => p,
  });
  await assert.rejects(store.get(), /offline/);
  fail = false;
  assert.deepEqual(await store.get(), { a: 1 });
});

test('settings changed elsewhere are read again once forgotten, and a change keeps them', async () => {
  const at = server({ theme: 'dark' });
  const store = settingsStore(at);
  await store.get();
  at.kept = { theme: 'light', start_page: 'doctor' }; // an import, on the server
  store.forget();
  await store.update((s) => { s.sidebar_folded = { a: true }; });
  assert.deepEqual(at.kept, { theme: 'light', start_page: 'doctor', sidebar_folded: { a: true } });
});
