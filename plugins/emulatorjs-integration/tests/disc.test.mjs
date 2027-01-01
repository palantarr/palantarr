import { test } from 'node:test';
import assert from 'node:assert/strict';

import { AT_ONCE, brokenOf, discsOf, given, inPlace } from '../ui/disc.js';

const CUE = (name) => `FILE "${name}" BINARY\n  TRACK 01 MODE2/2352\n`;
const file = (name, kind = null) => ({ name, kind });
const bytes = (text) => new TextEncoder().encode(text);

/** The assets an item with `files` lists, and a reader of them holding
 *  `texts` (by path; else a file's own path). */
function item(files, texts = {}) {
  const assets = inPlace(files, files.map((f, i) => ({ id: `a:${i}`, filename: f.name.split('/').pop(), size_bytes: 10 })));
  const read = [];
  return { assets, read, reader: async (asset) => { read.push(asset.path); return bytes(texts[asset.path] ?? asset.path); } };
}

const text = (files) => Object.fromEntries(Object.entries(files).map(([k, v]) => [k, new TextDecoder().decode(v)]));

test("a game's copies, updates and add-ons are not its game", () => {
  const { assets } = item([file('snes/a.sfc'), file('snes/b.sfc', 'copy'), file('snes/c.ips', 'patch'), file('snes/d.bin', 'data')]);
  assert.deepEqual(assets.map((a) => a.path), ['snes/a.sfc', 'snes/d.bin']);
  // One that's an update and nothing else is what there is to open.
  assert.equal(item([file('x (Update).nsp', 'update')]).assets.length, 1);
  // A plugin that says no kinds, or lists what's in an archive.
  assert.equal(inPlace(undefined, [{ id: 'a', filename: 'a.gb' }])[0].path, 'a.gb');
});

test('a file alone is left to EmulatorJS', async () => {
  const { assets, reader, read } = item([file('ps1/Orbit Racer.chd')]);
  assert.equal(await given(assets, [assets[0]], reader), null);
  assert.deepEqual(read, []);
});

test("a disc's sheet comes with what it names, by the names it gives them", async () => {
  const files = [file('ps1/Orbit Racer.cue'), file('ps1/Orbit Racer.BIN', 'data'), file('ps1/Racer.bin', 'data')];
  const { assets, reader } = item(files, { 'ps1/Orbit Racer.cue': CUE('Orbit Racer.bin') });
  const got = await given(assets, [assets[0]], reader);
  assert.equal(got.name, 'Orbit Racer.cue');
  assert.deepEqual(text(got.files), { '/Orbit Racer.bin': 'ps1/Orbit Racer.BIN' });
});

test('a sheet whose format names nothing goes with the files of its name', async () => {
  const { assets, reader } = item([file('ps1/a.ccd'), file('ps1/a.img', 'data'), file('ps1/a.sub', 'data'), file('ps1/b.img', 'data')]);
  assert.deepEqual(Object.keys((await given(assets, [assets[0]], reader)).files), ['/a.img', '/a.sub']);
});

test('several discs are one playlist, each with its own data', async () => {
  const files = [
    file('ps1/Orbit Racer/Disc 1/disc.cue'), file('ps1/Orbit Racer/Disc 1/image.bin', 'data'),
    file('ps1/Orbit Racer/Disc 2/disc.cue', 'disc'), file('ps1/Orbit Racer/Disc 2/image.bin', 'data'),
  ];
  const cue = CUE('image.bin');
  const { assets, reader } = item(files, { [files[0].name]: cue, [files[2].name]: cue });
  const discs = discsOf(assets, assets[0], ['cue', 'm3u']);
  assert.equal(discs.length, 2);
  const got = await given(assets, discs, reader);
  assert.equal(new TextDecoder().decode(got.bytes), 'Disc 1/disc.cue\nDisc 2/disc.cue');
  assert.match(got.name, /\.m3u$/);
  assert.deepEqual(text(got.files), {
    '/Disc 1/disc.cue': cue, '/Disc 1/image.bin': files[1].name, '/Disc 2/disc.cue': cue, '/Disc 2/image.bin': files[3].name,
  });
});

test("a playlist that's there is the game, with all it names", async () => {
  const files = [file('ps1/a.m3u'), file('ps1/a (Disc 1).cue', 'disc'), file('ps1/a (Disc 2).chd', 'disc'), file('ps1/a (Disc 1).bin', 'data')];
  const { assets, reader } = item(files, { 'ps1/a.m3u': 'a (Disc 1).cue\r\na (Disc 2).chd\r\n', 'ps1/a (Disc 1).cue': CUE('a (Disc 1).bin') });
  assert.deepEqual(discsOf(assets, assets[0], ['m3u', 'cue', 'chd']), [assets[0]]);
  const got = await given(assets, [assets[0]], reader);
  assert.deepEqual(Object.keys(got.files).sort(), ['/a (Disc 1).bin', '/a (Disc 1).cue', '/a (Disc 2).chd']);
});

test('discs its core opens none of are not offered', () => {
  const { assets } = item([file('ps1/a (Disc 1).chd'), file('ps1/a (Disc 2).7z', 'disc')]);
  assert.equal(discsOf(assets, assets[0], ['chd', 'm3u']).length, 1);
  assert.ok(AT_ONCE > 0);
});

test("a .chd's first bytes alone are read, and the plugin says whether it can be whole", async () => {
  const asked = [];
  const heads = [];
  const host = (says) => ({
    assetGrantUrl: async (id) => ({ url: `/grant/${id}` }),
    // The host's, as the contract has it.
    fetchStart: async (url, count) => { asked.push([url, count]); return new Uint8Array(count).fill(7); },
    call: async (method, path, { body: sent }) => { heads.push([method, path, atob(sent.head).length, sent.size_bytes]); return { broken: says }; },
  });
  const discs = [{ id: 'a', path: 'One.cue' }, { id: 'b', path: 'x/Two.CHD', size_bytes: 900 }, { id: 'c', path: 'Three.chd', filename: 'Three.chd' }];
  assert.equal(await brokenOf(host(null), discs), null);
  assert.deepEqual(asked, [['/grant/b', 64], ['/grant/c', 64]]);
  assert.deepEqual(heads, [['POST', 'whole', 64, 900], ['POST', 'whole', 64, null]]);
  assert.equal(await brokenOf(host("it isn't finished"), discs), "Two.CHD: it isn't finished");
  const gone = { ...host(null), fetchStart: async () => { throw new Error('HTTP 404'); } };
  await assert.rejects(brokenOf(gone, discs.slice(2)), /Three\.chd.*404/);
});

test("a sheet naming a file the game hasn't is said, not played without its disc", async () => {
  const { assets, reader } = item([file('Orbit.cue'), file('orbit (track 1).bin')], { 'Orbit.cue': CUE('Orbit (Track 1).bin') + CUE('discs\\Orbit (Track 2).bin') });
  await assert.rejects(given(assets, [assets[0]], reader), /Orbit\.cue names Orbit \(Track 2\)\.bin, which isn't among this game's files/);
});
