import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { folderOf, namedUrl, saveKeyFor } from '../ui/rom.js';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const SYSTEMS = JSON.parse(read('src/systems.json'));
// The systems the bundled EmulatorJS knows, each with its cores, the first
// its default: `getCores()` in emulator.min.js.
const KNOWN = JSON.parse(read('tests/emulatorjs-systems.json'));
const lines = (path) => read(path).trim().split('\n').map((l) => l.trim().split(/\s+/));
const CARRIED = new Map(lines('emulatorjs.sha256').map(([sha256, path]) => [path, sha256]));
const PINNED = new Set(lines('cores.txt').map(([, , path]) => path));

test("a game's folder is its library's one, by its item's files", () => {
  const files = (...names) => names.map((name) => ({ name }));
  const both = files('Pocket/Orbit.gb', 'Console/Orbit.nes');
  assert.equal(folderOf(both, 'Orbit.nes'), 'Console');
  assert.equal(folderOf(files('Discs/Orbit/Orbit.chd'), 'Orbit.chd'), 'Discs', 'not its own within that');
  assert.equal(folderOf(files('Pocket\\Orbit.gb'), 'orbit.GB'), 'Pocket');
  assert.equal(folderOf(files('D:\\Games\\Orbit.gb'), 'Orbit.gb'), null, 'no path within a library');
  // One opened from inside an archive goes by the archive's.
  assert.equal(folderOf(files('Pocket/Orbit.zip'), 'Orbit (World).gb'), 'Pocket');
  assert.equal(folderOf(both, 'elsewhere.gb'), null, 'which, is not known');
  for (const none of [files('Orbit.gb'), files('/Orbit.gb'), [], undefined, [{}]]) assert.equal(folderOf(none, 'Orbit.gb'), null);
});

test('the systems known are the pinned EmulatorJS\'s', () => {
  assert.equal(KNOWN['emulator.min.js'], CARRIED.get('data/emulator.min.js'), 'another version: take its getCores() again');
});

test('every system EmulatorJS has is offered', () => {
  // Game Gear's own has fewer cores than Master System's, which plays it.
  const theirs = Object.keys(KNOWN.systems).filter((s) => s !== 'segaGG');
  assert.deepEqual(SYSTEMS.map((s) => s.system).sort(), theirs.sort());
  for (const s of SYSTEMS) assert.equal(s.core, KNOWN.systems[s.system][0], s.system);
});

test('every core of every system is pinned, with its report', () => {
  const wrong = [];
  for (const core of new Set(SYSTEMS.flatMap((s) => KNOWN.systems[s.system]))) {
    if (!PINNED.has(`cores/reports/${core}.json`)) wrong.push(`${core}: no report`);
    // The one that needs WebGL 2 has no build for without.
    for (const build of core === 'ppsspp' ? ['wasm'] : ['wasm', 'legacy-wasm']) {
      const has = [`${core}-${build}.data`, `${core}-thread-${build}.data`].some((f) => PINNED.has(`cores/${f}`));
      if (!has) wrong.push(`${core}: no ${build}`);
    }
  }
  assert.deepEqual(wrong, []);
});

test('no platform, type or extension of its own is two systems\'', () => {
  for (const of of ['platforms', 'types', 'extensions']) {
    const all = SYSTEMS.flatMap((s) => s[of] || []);
    assert.equal(new Set(all).size, all.length, of);
  }
});

test('EmulatorJS reads the game\'s own name from its address', () => {
  // As its getBaseFileName does.
  const theirs = (url) => url.split('/').pop().split('#')[0].split('?')[0];
  assert.equal(theirs(namedUrl('https://p.example/api/v1/asset-grants/abc', { filename: 'dir/Tën #1?.gg' })), 'Tën _1_.gg');
});

test('saveKeyFor produces stable safe keys', () => {
  assert.equal(saveKeyFor({ plugin: 'palantarr-games', item_id: 'gbc-ucity' }), 'palantarr-games:gbc-ucity');
  assert.equal(saveKeyFor({ plugin: 'p', item_id: 'a/b?c' }), 'p:a_b_c');
});
