// What the emulator keeps for the user (ui/keep.js), through a fake host
// whose plugin backend is a map, and a fake EmulatorJS with the calls and
// events of the pinned 4.2.3 it uses.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { gunzipSync, gzipSync } from 'node:zlib';

import { base64ToBytes, bytesToBase64, keepCopy, keptGame, keptLabel, keptSettings, sha256Hex } from '../ui/keep.js';

/** A host whose `call` is the plugin's app over `kept` (path to data), by
 *  its rules (tests/saves.rs): a write over a version not seen, by another
 *  writer, is kept beside it. `fail` makes every write throw it. Its toasts
 *  are kept, as said. */
function fakeHost(kept = new Map(), { fail = null } = {}) {
  const toasts = [];
  const files = new Map(); // by digest, as src/parts.rs keeps them
  const meta = new Map(); // by path: { version, writer }
  const of = (path) => (kept.has(path) ? meta.get(path) || { version: 1 } : { version: 0 });
  const put = (path, data, writer) => {
    meta.set(path, { version: ((meta.get(path) || of(path)).version || 0) + 1, writer });
    kept.set(path, structuredClone(data));
  };
  return {
    kept,
    files,
    toasts,
    toast: (message, isError) => toasts.push({ message, isError: !!isError }),
    async call(method, path, { body, query } = {}) {
      if (path.startsWith('parts/')) {
        const sha256 = path.slice('parts/'.length);
        const there = files.get(sha256) || Buffer.alloc(0);
        const state = (bytes) => ({ held: createHash('sha256').update(bytes).digest('hex') === sha256, got: bytes.length });
        if (method === 'GET') {
          if (query && query.size != null) return state(there);
          return { data: there.subarray(query.from, query.from + 700 * 1024).toString('base64') };
        }
        if (fail) throw new Error(fail);
        assert.ok(JSON.stringify(body).length <= 1024 * 1024, 'a part passes the server');
        assert.equal(body.at, there.length, 'the next part');
        const now = Buffer.concat([there, Buffer.from(body.data, 'base64')]);
        files.set(sha256, now);
        assert.ok(now.length < body.size || state(now).held, 'the bytes its digest names');
        return state(now);
      }
      if (method === 'GET' && !path.includes('/')) {
        const items = [...kept.keys()].filter((k) => k.startsWith(`${path}/${(query && query.prefix) || ''}`)).map((k) => {
          const key = k.slice(path.length + 1);
          const [document, at] = key.split('#conflict-');
          return { key, version: of(k).version, ...(at ? { conflict: { of: document, at } } : {}) };
        });
        return { items };
      }
      if (method === 'GET') return { found: kept.has(path), version: of(path).version, [path.startsWith('saves/') ? 'file' : 'data']: kept.has(path) ? kept.get(path) : null };
      if (fail) throw new Error(fail);
      const copy = path.match(/^(.*)#conflict-[^/]*\/keep$/);
      if (copy) {
        // The app's keep: the copy becomes its document.
        const from = path.slice(0, -'/keep'.length);
        put(copy[1], kept.get(from), of(from).writer);
        kept.delete(from);
        return { kept: copy[1] };
      }
      const { version, writer } = body;
      const data = path.startsWith('saves/') ? body.file : body.data;
      if (path.startsWith('saves/')) assert.ok(files.has(data.sha256), 'its bytes come first');
      const there = of(path);
      const over = path.startsWith('settings/') || !there.version || there.version === version || there.writer === writer;
      if (!over && JSON.stringify(kept.get(path)) !== JSON.stringify(data)) {
        const beside = `${path}#conflict-`;
        const mine = [...kept.keys()].find((k) => k.startsWith(beside) && of(k).writer === writer) || `${beside}${kept.size}`;
        put(mine, data, writer);
        return { saved: true, copy: mine.slice(mine.indexOf('/') + 1) };
      }
      if (over) put(path, data, writer);
      return { saved: true, version: of(path).version };
    },
  };
}

/** A state of `bytes` on `host`, as it's kept: what its document holds. */
function stateOn(host, bytes) {
  const packed = gzipSync(bytes);
  const sha256 = createHash('sha256').update(packed).digest('hex');
  host.files.set(sha256, packed);
  return { sha256, size: packed.length };
}

/** The state kept at `path`. */
const stateAt = (host, path) => Uint8Array.from(gunzipSync(host.files.get(host.kept.get(path).sha256)));

/** The emulator's file system: files by path, and directories, with the
 *  saves' that EmulatorJS mounts before it starts. */
function fakeFs() {
  const files = new Map();
  const dirs = new Set(['/', '/data', '/data/saves']);
  return {
    files,
    analyzePath: (p) => ({ exists: files.has(p) || dirs.has(p) }),
    mkdir: (p) => { dirs.add(p); },
    unlink: (p) => { files.delete(p); },
    writeFile: (p, bytes) => {
      assert.ok(dirs.has(p.slice(0, p.lastIndexOf('/')) || '/'), `${p}'s directory is made first`);
      files.set(p, Uint8Array.from(bytes));
    },
    readFile: (p) => files.get(p),
  };
}

/** EmulatorJS as the viewer uses it: `on` and its events, a game manager
 *  whose save file is at `path` and written (with its event) by
 *  saveSaveFiles, read back from the file system. */
function fakeEmulator(path = '/data/saves/game.srm') {
  const handlers = {};
  const FS = fakeFs();
  const calls = [];
  const ejs = {
    started: true,
    calls,
    on: (name, fn) => { (handlers[name] ||= []).push(fn); },
    emit: (name, value) => (handlers[name] || []).map((fn) => fn(value)),
    getSettingValue: () => null,
    gameManager: {
      FS,
      getSaveFilePath: () => path,
      getState: () => Uint8Array.of(0),
      loadState: (bytes) => { calls.push(['loadState', bytes]); },
      loadSaveFiles: () => { calls.push(['loadSaveFiles', FS.files.get(path)]); },
      saveSaveFiles: () => { ejs.emit('saveSaveFiles', FS.analyzePath(path).exists ? FS.readFile(path) : null); },
    },
  };
  return ejs;
}

test('emulator_settings_survive_a_relaunch', async () => {
  const host = fakeHost();
  const first = keptSettings(host, { delay: 5 });
  await first.load();
  first.storage.setItem('ejs-settings', '{"volume":0.3,"muted":false}');
  first.storage.setItem('ejs-1-gambatte-Game-settings', '{"settings":{"shader":"crt"}}');
  // Written back once it's been quiet a while, without being asked.
  while (!host.kept.size) await new Promise((r) => setTimeout(r, 5));
  assert.equal(host.kept.size, 1, 'one document a user');

  const again = keptSettings(host, { delay: 5 });
  assert.equal(again.storage.getItem('ejs-settings'), null, 'nothing before it is read');
  await again.load();
  assert.equal(again.storage.getItem('ejs-settings'), '{"volume":0.3,"muted":false}');
  assert.equal(again.storage.getItem('ejs-1-gambatte-Game-settings'), '{"settings":{"shader":"crt"}}');

  // A change at close is written at once.
  again.storage.removeItem('ejs-settings');
  assert.equal(await again.flush(), true);
  const third = keptSettings(host);
  await third.load();
  assert.equal(third.storage.getItem('ejs-settings'), null);
  assert.equal(third.storage.length, 1);
});

test('the_game_boots_with_its_stored_in_game_save', async () => {
  const host = fakeHost(new Map([['sram/p:g1', bytesToBase64(Uint8Array.of(1, 2, 3))]]));
  const game = keptGame(host, { game: 'p:g1', title: 'Game' });
  await game.read();
  const ejs = fakeEmulator('/data/saves/sub/game.srm');
  game.attach(ejs);
  ejs.emit('start');
  // In the file system at the core's own path, then read into the core.
  assert.deepEqual(ejs.calls, [['loadSaveFiles', Uint8Array.of(1, 2, 3)]]);

  // The core writing its file sends it; the same bytes again aren't sent.
  ejs.gameManager.FS.writeFile('/data/saves/sub/game.srm', Uint8Array.of(4, 5));
  let writes = 0;
  const call = host.call;
  host.call = (...a) => { if (a[0] === 'POST') writes += 1; return call(...a); };
  await Promise.all(ejs.emit('saveSaveFiles', Uint8Array.of(4, 5)));
  await Promise.all(ejs.emit('saveSaveFiles', Uint8Array.of(4, 5)));
  assert.equal(writes, 1);
  assert.deepEqual(base64ToBytes(host.kept.get('sram/p:g1')), Uint8Array.of(4, 5));
});

test('a game with no stored in-game save boots with none written', async () => {
  const game = keptGame(fakeHost(), { game: 'p:g1' });
  await game.read();
  const ejs = fakeEmulator();
  game.attach(ejs);
  ejs.emit('start');
  assert.deepEqual(ejs.calls, []);
  assert.equal(ejs.gameManager.FS.files.size, 0);
});

test('a_failed_save_on_close_is_said', async (t) => {
  const errors = t.mock.method(console, 'error', () => {});
  const host = fakeHost(new Map(), { fail: 'server down' });
  const game = keptGame(host, { game: 'p:g1' });
  await game.read();
  const ejs = fakeEmulator();
  game.attach(ejs);
  ejs.emit('start');
  ejs.gameManager.FS.writeFile('/data/saves/game.srm', Uint8Array.of(9));

  assert.equal(await game.finish(ejs), false, 'not finished: the close can be held');
  assert.equal(errors.mock.callCount(), 1);
  assert.deepEqual(host.toasts, [{ message: 'In-game save not kept: server down', isError: true }]);

  // Tried again once the server answers.
  host.call = fakeHost(host.kept).call;
  assert.equal(await game.finish(ejs), true);
  assert.deepEqual(base64ToBytes(host.kept.get('sram/p:g1')), Uint8Array.of(9));
});

test('a save state goes to the slot the emulator has chosen', async () => {
  const host = fakeHost();
  const game = keptGame(host, { game: 'p:g1', title: 'Game' });
  const ejs = fakeEmulator();
  ejs.getSettingValue = (name) => (name === 'save-state-slot' ? '3' : null);
  game.attach(ejs);
  await Promise.all(ejs.emit('saveState', { state: Uint8Array.of(7) }));
  assert.deepEqual([...host.kept.keys()], ['saves/p:g1:3']);
  assert.deepEqual(host.toasts, [{ message: 'State saved to slot 3', isError: false }]);
  assert.deepEqual(stateAt(host, 'saves/p:g1:3'), Uint8Array.of(7));
});

test('a state many times what one call holds is kept, said as it goes, and loads', async () => {
  const host = fakeHost();
  const state = new Uint8Array(randomBytes(3 * 1024 * 1024)); // it doesn't pack
  const open = async () => {
    const game = keptGame(host, { game: 'p:g1' });
    await game.read();
    const ejs = fakeEmulator();
    const said = [];
    game.attach(ejs, () => {}, (what) => said.push(what));
    return { game, ejs, said };
  };
  const { game, ejs, said } = await open();
  ejs.emit('saveState', { state });
  assert.equal(await game.finish(null), true, 'closing waits for it');
  assert.deepEqual(stateAt(host, 'saves/p:g1:1'), state);
  assert.ok(said.some((s) => /^Saving slot 1: \d+%$/.test(s)), String(said));
  assert.equal(said.at(-1), null, 'done');

  const again = await open();
  await Promise.all(again.ejs.emit('loadState'));
  assert.deepEqual(again.ejs.calls, [['loadState', state]]);
  assert.ok(again.said.some((s) => /^Loading slot 1: \d+%$/.test(s)), String(again.said));
  assert.equal(again.said.at(-1), null);

  // The same state again sends none of its bytes.
  const sent = [];
  const { call } = host;
  host.call = (method, path, options) => { if (method === 'POST') sent.push(path); return call(method, path, options); };
  await Promise.all(again.ejs.emit('saveState', { state }));
  assert.deepEqual(sent, ['saves/p:g1:1']);
});

test('a state that could not be sent is said, and holds the close', async (t) => {
  t.mock.method(console, 'error', () => {});
  const host = fakeHost(new Map(), { fail: 'server down' });
  const game = keptGame(host, { game: 'p:g1' });
  const ejs = fakeEmulator();
  game.attach(ejs);
  ejs.emit('saveState', { state: Uint8Array.of(7) });
  assert.equal(await game.finish(null), false);
  assert.deepEqual(host.toasts, [{ message: 'State not saved to slot 1: server down', isError: true }]);
  // Sent as the close is tried again, once the server answers.
  const back = fakeHost(host.kept);
  Object.assign(host, { call: back.call, files: back.files });
  assert.equal(await game.finish(null), true);
  assert.deepEqual(stateAt(host, 'saves/p:g1:1'), Uint8Array.of(7));
});

test('a digest is worked out as any other SHA-256 is', () => {
  for (const n of [0, 1, 55, 56, 63, 64, 65, 1000]) {
    const bytes = new Uint8Array(randomBytes(n));
    const is = createHash('sha256').update(bytes).digest('hex');
    assert.equal(sha256Hex(bytes), is, `${n} bytes`);
  }
});

/** A second copy, as the plugin lists it. */
const COPY = '#conflict-20261214T101112.345Z';
const copyRow = (collection, of, title = 'Game One') =>
  ({ collection, key: `${of}${COPY}`, title, bytes: 6, conflict: { of, at: '2026-12-14T10:11:12.345Z' } });

test('a_save_changed_on_both_sides_keeps_both: the second copy is its own entry, labelled', () => {
  const when = (iso) => `at ${iso}`;
  assert.equal(keptLabel({ collection: 'saves', key: 'p:g1:2', title: 'Game One' }, when), 'Game One: state, slot 2');
  assert.equal(
    keptLabel(copyRow('saves', 'p:g1:2'), when),
    'Game One: state, slot 2, a second copy, saved at 2026-12-14T10:11:12.345Z',
  );
  assert.equal(
    keptLabel(copyRow('sram', 'p:g1'), when),
    'Game One: in-game save, a second copy, saved at 2026-12-14T10:11:12.345Z',
  );
  assert.equal(
    keptLabel(copyRow('settings', 'emulatorjs', null), when),
    'Emulator settings, a second copy, saved at 2026-12-14T10:11:12.345Z',
  );
  assert.equal(keptLabel({ collection: 'sram', key: 'p:g1', title: null }, when), 'p:g1: in-game save', 'untitled: its key');
});

test('a state from another device loads into the running game like a slot', async () => {
  const host = fakeHost();
  host.kept.set(`saves/p:g1:2${COPY}`, stateOn(host, Uint8Array.of(8)));
  const game = keptGame(host, { game: 'p:g1' });
  const ejs = fakeEmulator();
  game.attach(ejs);
  const row = copyRow('saves', 'p:g1:2');
  assert.equal(game.owns(row), true);
  assert.equal(game.owns(copyRow('saves', 'p:g10:2')), false, "another game's");
  assert.equal(game.owns(copyRow('sram', 'p:g1')), true);
  await game.load(ejs, row);
  assert.deepEqual(ejs.calls, [['loadState', Uint8Array.of(8)]]);
  assert.equal(host.toasts.length, 1);
  assert.match(host.toasts[0].message, /^Loaded Game One: state, slot 2, a second copy, saved /);
});

test('a state loads into a core that refuses one until it has been asked for its own', async () => {
  const host = fakeHost();
  host.kept.set('saves/p:g1:1', stateOn(host, Uint8Array.of(8)));
  const game = keptGame(host, { game: 'p:g1' });
  const ejs = fakeEmulator();
  let asked = false;
  let running = null;
  ejs.gameManager.getState = () => { asked = true; return Uint8Array.of(0); };
  // As a core does: refused, with nothing thrown.
  ejs.gameManager.loadState = (bytes) => { if (asked) running = bytes; };
  game.attach(ejs);
  await Promise.all(ejs.emit('loadState'));
  assert.deepEqual(running, Uint8Array.of(8));
});

test("keeping another device's in-game save makes it the running game's", async () => {
  const host = fakeHost(new Map([
    ['sram/p:g1', bytesToBase64(Uint8Array.of(1))],
    [`sram/p:g1${COPY}`, bytesToBase64(Uint8Array.of(2))],
  ]));
  const game = keptGame(host, { game: 'p:g1' });
  await game.read();
  const ejs = fakeEmulator();
  game.attach(ejs);
  ejs.emit('start');

  assert.deepEqual(await keepCopy(host, copyRow('sram', 'p:g1')), { kept: 'sram/p:g1' });
  assert.deepEqual([...host.kept.keys()], ['sram/p:g1']);
  await game.reload(ejs, copyRow('sram', 'p:g1'));
  assert.deepEqual(ejs.calls.at(-1), ['loadSaveFiles', Uint8Array.of(2)], 'the core reads the kept one');

  // The core writing it back isn't a change: the kept one isn't written over.
  let writes = 0;
  const call = host.call;
  host.call = (...a) => { if (a[0] === 'POST') writes += 1; return call(...a); };
  await Promise.all(ejs.emit('saveSaveFiles', Uint8Array.of(2)));
  assert.equal(writes, 0);
});

/** The game open in one more browser on `host`, its save file at hand. */
async function openIn(host) {
  const game = keptGame(host, { game: 'p:g1', title: 'Game' });
  await game.read();
  const ejs = fakeEmulator();
  let told = 0;
  game.attach(ejs, () => { told += 1; });
  ejs.emit('start');
  const saves = (name, value) => Promise.all(ejs.emit(name, value));
  return {
    game,
    ejs,
    told: () => told,
    save: (n) => saves('saveSaveFiles', Uint8Array.of(n)),
    saveState: (n) => saves('saveState', { state: Uint8Array.of(n) }),
    loadState: () => saves('loadState'),
  };
}
const data = (host) => [...host.kept.entries()].map(([path, d]) => (d.sha256 ? stateAt(host, path) : base64ToBytes(d))[0]);

/** [`fakeEmulator`] with a core that reads its save file once, as it loads
 *  the game (`fileName`), and holds that whatever is written after. */
function readsAsItLoads() {
  const path = '/data/saves/melonDS/A Game v1.2.sav';
  const ejs = Object.assign(fakeEmulator(path), {
    started: false,
    fileName: 'A Game v1.2.nds',
    getCore: () => 'melonds',
    holds: null,
    startGame() {
      this.holds = this.gameManager.FS.files.get(path) || null;
      this.started = true;
      this.emit('start');
    },
  });
  return ejs;
}

test('a core that reads its save as it loads the game finds it there', async () => {
  const host = fakeHost(new Map([['sram/p:g1', bytesToBase64(Uint8Array.of(1, 2, 3))]]));
  const game = keptGame(host, { game: 'p:g1' });
  await game.read();
  const ejs = readsAsItLoads();
  game.attach(ejs);
  ejs.startGame();
  assert.deepEqual(ejs.holds, Uint8Array.of(1, 2, 3));

  const none = keptGame(fakeHost(), { game: 'p:g1' });
  await none.read();
  const fresh = readsAsItLoads();
  none.attach(fresh);
  fresh.startGame();
  assert.equal(fresh.holds, null, 'nothing kept, nothing written');
});

test("a save kept over one such a core holds is for the next launch, and the core's next is beside it", async () => {
  const host = fakeHost(new Map([
    ['sram/p:g1', bytesToBase64(Uint8Array.of(1))],
    [`sram/p:g1${COPY}`, bytesToBase64(Uint8Array.of(2))],
  ]));
  const game = keptGame(host, { game: 'p:g1' });
  await game.read();
  const ejs = readsAsItLoads();
  game.attach(ejs);
  ejs.startGame();
  await keepCopy(host, copyRow('sram', 'p:g1'));
  assert.equal(await game.reload(ejs, copyRow('sram', 'p:g1')), false, 'not in use yet');
  assert.deepEqual(ejs.gameManager.FS.files.get(ejs.gameManager.getSaveFilePath()), Uint8Array.of(1), 'its file is left as it is');

  // It saves on from what it holds: neither is lost.
  await Promise.all(ejs.emit('saveSaveFiles', Uint8Array.of(9)));
  assert.deepEqual(base64ToBytes(host.kept.get('sram/p:g1')), Uint8Array.of(2));
  assert.equal(host.kept.size, 2);
});

test('a game saved in two browsers keeps both in-game saves, and the second is told once', async () => {
  const host = fakeHost();
  const [a, b] = [await openIn(host), await openIn(host)];
  await a.save(1);
  await b.save(2);
  await b.save(3);
  await a.save(4);
  assert.deepEqual(data(host), [4, 3], "the first's, and beside it the second's latest");
  assert.deepEqual([a.told(), b.told()], [0, 1]);
  assert.equal(host.toasts.length, 1);
  assert.match(host.toasts[0].message, /^Your in-game save was also saved in another browser or on another device\. Both are kept/);
  assert.equal((await openIn(host)).game.twice, true, 'said again when the game is next opened');
});

test('one browser saving, closed and opened again never conflicts with itself', async () => {
  const host = fakeHost();
  const first = await openIn(host);
  assert.equal(first.game.twice, false);
  // Two at once: the second waits for the first's answer.
  await Promise.all([first.save(1), first.save(2)]);
  await first.saveState(5);
  const again = await openIn(host);
  await again.save(3);
  await again.saveState(6);
  assert.deepEqual([...host.kept.keys()], ['sram/p:g1', 'saves/p:g1:1']);
  assert.deepEqual(data(host), [3, 6]);
});

test('a save whose answer was lost is sent again over itself', async (t) => {
  t.mock.method(console, 'error', () => {});
  const host = fakeHost();
  const a = await openIn(host);
  const { call } = host;
  host.call = async (...args) => { await call(...args); throw new Error('connection lost'); };
  await a.save(1);
  host.call = call;
  await a.save(2);
  assert.deepEqual([...host.kept.keys()], ['sram/p:g1']);
  assert.deepEqual(data(host), [2]);
});

test('a slot saved in two browsers keeps both states, and each loads its own', async () => {
  const host = fakeHost();
  host.kept.set('saves/p:g1:1', stateOn(host, Uint8Array.of(9)));
  const [a, b] = [await openIn(host), await openIn(host)];
  await a.saveState(1);
  await b.saveState(2);
  assert.deepEqual(data(host), [1, 2]);
  assert.match(host.toasts.at(-1).message, /^The state in slot 1 was also saved in another browser/);
  await b.loadState();
  assert.deepEqual(b.ejs.calls.at(-1), ['loadState', Uint8Array.of(2)]);

  // The copy loaded over by the slot's own, a save then goes over that.
  await b.game.load(b.ejs, { collection: 'saves', key: 'p:g1:1', title: 'Game' });
  assert.deepEqual(b.ejs.calls.at(-1), ['loadState', Uint8Array.of(1)]);
  await b.saveState(3);
  assert.deepEqual(data(host), [3, 2]);
});

test('a state kept over its slot is what the next save goes over', async () => {
  const host = fakeHost();
  const [a, b] = [await openIn(host), await openIn(host)];
  await a.saveState(1);
  await b.saveState(2);
  const copy = [...host.kept.keys()].find((k) => k.includes('#')).slice('saves/'.length);
  const row = { collection: 'saves', key: copy, conflict: { of: 'p:g1:1' } };
  await keepCopy(host, row);
  await a.game.reload(a.ejs, row);
  await a.saveState(3);
  assert.deepEqual([...host.kept.keys()], ['saves/p:g1:1']);
  assert.deepEqual(data(host), [3]);
});

test('a save says which game it is of, for its file to be named by', async () => {
  const host = fakeHost();
  const calls = [];
  const { call } = host;
  host.call = (method, path, options) => { calls.push([method, path, options]); return call(method, path, options); };
  const game = keptGame(host, { game: 'p:g1', title: 'Orbit', file: 'Orbit (World).gb', folder: 'Pocket' });
  await game.read();
  const of = { title: 'Orbit', file: 'Orbit (World).gb', folder: 'Pocket' };
  assert.deepEqual(calls.find(([, path]) => path === 'sram/p:g1')[2].query, of);
  const ejs = fakeEmulator();
  game.attach(ejs);
  ejs.emit('saveSaveFiles', Uint8Array.of(1));
  assert.equal(await game.finish(null), true);
  const { title, file, folder } = calls.find(([method]) => method === 'POST')[2].body;
  assert.deepEqual({ title, file, folder }, of);
});
