import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  contentTypeMatches,
  deviceId,
  fitOf,
  inOrder,
  matchingViewers,
  moveViewer,
  openInOrder,
  orderFor,
  orderKind,
  orderedKinds,
  setViewerOrder,
  verbLabel,
  viewerContext,
  viewerItemId,
  viewerKey,
  viewerOrder,
  viewersForType,
  waysToOpen,
} from '../lib/viewers.js';

test('contentTypeMatches handles exact, wildcard, and case-insensitive opaque types', () => {
  assert.equal(contentTypeMatches('application/epub+zip', 'application/epub+zip'), true);
  assert.equal(contentTypeMatches('Video/MP4', 'video/*'), true);
  assert.equal(contentTypeMatches('audio/flac', 'video/*'), false);
  assert.equal(contentTypeMatches('application/x-cbz', '*'), true);
  assert.equal(contentTypeMatches('', 'video/*'), false);
});

test('matchingViewers matches contributed viewers against item.asset_types', () => {
  const viewers = [
    { plugin: 'reader', id: 'epub', label: 'Reader', verb: 'read', accepts: ['application/epub+zip'] },
    { plugin: 'player', id: 'video', label: 'Player', verb: 'play', accepts: ['video/*'] },
    { plugin: 'alt-reader', id: 'web', label: 'Alt Reader', verb: 'read', accepts: ['application/epub+zip', 'application/pdf'] },
  ];
  const book = { id: 'b1', asset_types: ['application/epub+zip'] };
  const matched = matchingViewers(book, viewers);
  assert.deepEqual(matched.map(viewerKey), ['reader:epub', 'alt-reader:web']);
  assert.equal(verbLabel(matched[0].verb), 'Read');
  assert.deepEqual(matchingViewers({ id: 'empty' }, viewers), []);
});

import { frameAllow, framePolicy } from '../lib/frame-policy.js';
import { HOST_CALLS } from '../lib/host.js';

test('only viewer frames (given a mediaOrigin) may go full screen, autoplay and read gamepads', () => {
  assert.equal(frameAllow(), null);
  assert.equal(frameAllow({ mediaOrigin: null }), null);
  assert.equal(frameAllow({ mediaOrigin: 'javascript:alert(1)' }), null);
  assert.equal(frameAllow({ mediaOrigin: 'http://palantarr.localhost' }), 'fullscreen; autoplay; gamepad');
});

test('framePolicy allows media-src and connect-src for viewer mediaOrigin only when provided', () => {
  const plain = framePolicy([]);
  assert.doesNotMatch(plain, /media-src/);
  assert.doesNotMatch(plain, /wasm-unsafe-eval/);
  const viewerCsp = framePolicy([], { mediaOrigin: 'http://palantarr.localhost' });
  assert.match(viewerCsp, /script-src blob: 'wasm-unsafe-eval'/);
  assert.match(viewerCsp, /media-src blob: http:\/\/palantarr\.localhost/);
  // nginx's frame header has object-src 'none', which no frame policy widens.
  assert.doesNotMatch(viewerCsp, /object-src/);
  assert.match(viewerCsp, /worker-src blob:/);
  assert.match(viewerCsp, /connect-src blob: data: http:\/\/palantarr\.localhost/);
  const rejected = framePolicy([], { mediaOrigin: 'javascript:alert(1)' });
  assert.doesNotMatch(rejected, /media-src/);
});

test('HOST_CALLS exposes viewer asset grant and progress helpers, and no audio dock', () => {
  for (const name of ['uiBytes', 'itemAssets', 'assetGrantUrl', 'itemProgress', 'saveItemProgress']) {
    assert.ok(HOST_CALLS.includes(name), `missing HOST_CALLS entry: ${name}`);
  }
  assert.ok(!HOST_CALLS.includes('dockAudio'));
});

test("a link viewer matches only items its own plugin has; a component viewer any", () => {
  const viewers = [
    { plugin: 'server-a', id: 'web', verb: 'play', accepts: ['video/*'], open: { kind: 'link' } },
    { plugin: 'player', id: 'video', verb: 'play', accepts: ['video/*'], open: { kind: 'component' } },
  ];
  const own = { id: 'm1', plugin: 'server-a', asset_types: ['video/mp4'] };
  const merged = { id: 'm1', plugin: 'manager', sources: [{ plugin: 'manager', item_id: 'm1' }, { plugin: 'server-a', item_id: 'x9' }], asset_types: ['video/mp4'] };
  const elsewhere = { id: 'm2', plugin: 'manager', asset_types: ['video/mp4'] };
  assert.deepEqual(matchingViewers(own, viewers).map(viewerKey), ['server-a:web', 'player:video']);
  assert.deepEqual(matchingViewers(merged, viewers).map(viewerKey), ['server-a:web', 'player:video']);
  assert.deepEqual(matchingViewers(elsewhere, viewers).map(viewerKey), ['player:video']);
});

test("a link viewer taking any type opens every item its plugin has, typed or not", () => {
  const viewers = [{ plugin: 'server-a', id: 'web', verb: 'read', accepts: ['*/*'], open: { kind: 'link' } }];
  assert.deepEqual(matchingViewers({ id: 's1', plugin: 'server-a' }, viewers).map(viewerKey), ['server-a:web']);
  assert.deepEqual(matchingViewers({ id: 's1', plugin: 'other' }, viewers), []);
  // A component viewer streams an asset, so it needs the item's types.
  const component = [{ plugin: 'player', id: 'any', verb: 'play', accepts: ['*/*'], open: { kind: 'component' } }];
  assert.deepEqual(matchingViewers({ id: 's1', plugin: 'server-a' }, component), []);
});

test("a link viewer opens its own plugin's item", () => {
  const merged = { id: 'm1', plugin: 'manager', sources: [{ plugin: 'manager', item_id: 'm1' }, { plugin: 'server-a', item_id: 'x9' }] };
  assert.equal(viewerItemId(merged, { plugin: 'server-a' }), 'x9');
  assert.equal(viewerItemId(merged, { plugin: 'manager' }), 'm1');
  assert.equal(viewerItemId(merged, { plugin: 'other' }), null);
});

// ── Which copy a viewer opens (backlog 251) ───────────────────────────

const PLAYER = { plugin: 'player', id: 'video', label: 'Player', verb: 'play', accepts: ['video/*'], open: { kind: 'component' } };
const LINK = { plugin: 'server-a', id: 'web', label: 'Open in A', verb: 'play', accepts: ['*/*'], open: { kind: 'link' } };
const copy = (plugin, item_id, more = {}) => ({ plugin, item_id, available: true, asset_types: ['video/*'], ...more });
const heldBy = (...sources) => ({ id: 'm1', plugin: 'manager', asset_types: ['video/*'], sources });

test('a title several plugins hold is a way to open for each copy a viewer can play', () => {
  const item = heldBy(copy('manager', 'm1'), copy('server-a', 'x9'), copy('wanted', 'w1', { available: false }), copy('notes', 'n1', { asset_types: ['text/plain'] }));
  const ways = waysToOpen(item, [PLAYER, LINK]);
  assert.deepEqual(ways.map(viewerKey), ['player:video@manager', 'player:video@server-a', 'server-a:web']);
  assert.deepEqual(ways[1].source, item.sources[1]);
});

test("a title with one copy to play opens as it always did, and that copy may be another plugin's", () => {
  assert.deepEqual(waysToOpen({ id: 'm1', plugin: 'manager', asset_types: ['video/mp4'] }, [PLAYER]), [PLAYER]);
  assert.deepEqual(waysToOpen(heldBy(copy('manager', 'm1'), copy('server-a', 'x9', { available: false })), [PLAYER]), [PLAYER]);
  const [only, ...rest] = waysToOpen(heldBy(copy('manager', 'm1', { asset_types: [] }), copy('server-a', 'x9')), [PLAYER]);
  assert.deepEqual(rest, []);
  assert.equal(only.source.plugin, 'server-a');
});

test('the copy picked comes first, and an order of viewers alone still holds', () => {
  const ways = waysToOpen(heldBy(copy('manager', 'm1'), copy('server-a', 'x9')), [PLAYER, LINK]);
  const keys = (order) => inOrder(ways, order).map(viewerKey);
  assert.deepEqual(keys(['player:video@server-a'])[0], 'player:video@server-a');
  assert.deepEqual(keys(['server-a:web', 'player:video']), ['server-a:web', 'player:video@manager', 'player:video@server-a']);
  assert.deepEqual(inOrder([LINK, PLAYER], ['player:video@server-a']).map(viewerKey), ['player:video', 'server-a:web'], 'Settings lists viewers, not copies');
});

// ── How well each opens a type ────────────────────────────────────────

const says = (plugin, fits, accepts = Object.keys(fits)) => ({ plugin, id: 'v', label: plugin, verb: 'launch', accepts, fits });
const WELL = { is: 'well' };
const PARTLY = { is: 'partly', why: 'no sound' };

test('the best at opening a type is tried first, and none is left out for it', () => {
  const untried = says('a', {}, ['kind:x']);
  const partly = says('b', { 'kind:x': PARTLY });
  const newer = says('c', { 'kind:x': { is: 'sideways' } });
  const well = says('d', { 'kind:x': WELL, 'kind:y': PARTLY });
  const all = [untried, partly, newer, well];
  const order = (keys, types) => inOrder(all, keys, types).map((v) => v.plugin);
  assert.deepEqual(order([], ['kind:x']), ['d', 'b', 'a', 'c']);
  assert.deepEqual(order([], ['kind:y']), ['d', 'a', 'b', 'c']);
  assert.deepEqual(order(['c:v'], ['kind:x']), ['c', 'd', 'b', 'a'], "the user's choice is first whatever is said");
  assert.deepEqual(order([], undefined), ['a', 'b', 'c', 'd'], 'as they came where the type is not known');
});

test('a viewer of several of an item\'s types is as good as its best, and says so', () => {
  const v = says('a', { 'kind:x': PARTLY, 'image/*': WELL });
  assert.deepEqual(fitOf(v, ['KIND:X']), PARTLY);
  assert.deepEqual(fitOf(v, ['kind:x', 'image/png']), { is: 'well', why: '' });
  assert.equal(fitOf(v, ['kind:z']), null);
});

test('an order is kept for the kind of item, whichever viewer is chosen, else for its media type', () => {
  const [a, b] = [says('a', {}, ['kind:x', 'z/file']), says('b', {}, ['kind:x', 'video/*'])];
  const item = { media_type: 'thing', asset_types: ['z/file', 'kind:x', 'q/unnamed'] };
  assert.equal(orderKind(item, [a, b]), 'kind:x');
  assert.equal(orderKind({ media_type: 'thing', asset_types: ['video/mp4'] }, [b]), 'thing', 'any of a kind is the media type');

  const settings = {};
  setViewerOrder(settings, 'dev', 'thing', ['a:v']);
  assert.deepEqual(orderFor(settings, 'dev', item, [a, b]), ['a:v']);
  setViewerOrder(settings, 'dev', 'kind:x', ['b:v']);
  assert.deepEqual(orderFor(settings, 'dev', item, [a, b]), ['b:v']);
  assert.deepEqual(orderedKinds(settings, 'dev', ['thing']), ['kind:x'], 'Settings lists it');
  assert.deepEqual(orderedKinds(settings, 'other', ['thing']), []);
});

// ── The order viewers are tried in (backlog 227) ──────────────────────

function memory() {
  const m = new Map();
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k) };
}

const browser = { plugin: 'emu', id: 'play', label: 'In the browser', verb: 'launch' };
const local = { plugin: 'local-emu', id: 'run', label: 'On this device', verb: 'launch', check: 'installed' };
const streamA = { plugin: 'stream-a', id: 'stream', label: 'Streamed (host A)', verb: 'launch', check: 'host' };
const streamB = { plugin: 'stream-b', id: 'stream', label: 'Streamed (host B)', verb: 'launch', check: 'host' };

test('a_viewer_that_is_unavailable_falls_back_to_the_next', async () => {
  const asked = [];
  const opened = [];
  const told = [];
  const result = await openInOrder([local, streamA, browser], {
    available: async (v) => {
      asked.push(viewerKey(v));
      return v === local ? { available: false, missing: 'no emulator installed here' } : { available: true };
    },
    open: async (v) => { opened.push(viewerKey(v)); },
    skipped: (v, missing) => told.push(`${v.label}: ${missing}`),
  });
  assert.equal(viewerKey(result.opened), 'stream-a:stream');
  assert.deepEqual(opened, ['stream-a:stream'], 'only the first available one is opened');
  assert.deepEqual(asked, ['local-emu:run', 'stream-a:stream'], 'none is asked past the one opened');
  assert.deepEqual(told, ['On this device: no emulator installed here'], 'a skipped one is said, with why');
  assert.deepEqual(result.skipped.map((s) => [viewerKey(s.viewer), s.missing]), [['local-emu:run', 'no emulator installed here']]);
});

test("a viewer that declares no check isn't asked; one whose check or opening fails is skipped with the error", async () => {
  const asked = [];
  const result = await openInOrder([streamA, streamB, browser], {
    available: async (v) => { asked.push(viewerKey(v)); throw new Error('host A: timed out'); },
    open: async (v) => { if (v === streamB) throw new Error('never'); },
  });
  assert.deepEqual(asked, ['stream-a:stream', 'stream-b:stream']);
  assert.equal(viewerKey(result.opened), 'emu:play');
  assert.deepEqual(result.skipped.map((s) => s.missing), ['host A: timed out', 'host A: timed out']);

  const failing = await openInOrder([browser, streamA], {
    available: async () => ({ available: true }),
    open: async (v) => { if (v === browser) throw new Error('the frame was refused'); },
  });
  assert.equal(viewerKey(failing.opened), 'stream-a:stream');
  assert.deepEqual(failing.skipped.map((s) => s.missing), ['the frame was refused']);
});

test('with none available, nothing is opened and each says what it lacks', async () => {
  const result = await openInOrder([local, streamA], {
    available: async (v) => ({ available: false, missing: v === local ? 'not installed' : '' }),
    open: async () => assert.fail('nothing is opened'),
  });
  assert.equal(result.opened, null);
  assert.deepEqual(result.skipped.map((s) => s.missing), ['not installed', 'unavailable, and it said no more']);
});

test('the_order_is_kept_per_user_and_device', () => {
  // A device is this browser (or app): one id kept in its storage, for
  // every user of it; another browser has its own.
  const laptop = memory();
  const phone = memory();
  let n = 0;
  const make = () => `device-${++n}`;
  const laptopId = deviceId(laptop, make);
  assert.equal(deviceId(laptop, make), laptopId, 'the same device keeps its id');
  const phoneId = deviceId(phone, make);
  assert.notEqual(phoneId, laptopId);

  // Each user's settings are their own (the server keeps them by user).
  const ana = {};
  const bo = {};
  setViewerOrder(ana, laptopId, 'game', ['local-emu:run', 'emu:play']);
  setViewerOrder(ana, phoneId, 'game', ['stream-b:stream', 'stream-a:stream', 'emu:play']);
  setViewerOrder(ana, laptopId, 'video', ['player:video']);
  assert.deepEqual(viewerOrder(ana, laptopId, 'game'), ['local-emu:run', 'emu:play']);
  assert.deepEqual(viewerOrder(ana, phoneId, 'game'), ['stream-b:stream', 'stream-a:stream', 'emu:play']);
  assert.deepEqual(viewerOrder(ana, phoneId, 'video'), [], 'per media type');
  assert.deepEqual(viewerOrder(bo, laptopId, 'game'), [], "another user's settings have none of hers");

  // Several hosts of one tool are instances, each ordered by its own key.
  const matches = [browser, local, streamA, streamB];
  assert.deepEqual(inOrder(matches, viewerOrder(ana, phoneId, 'game')).map(viewerKey),
    ['stream-b:stream', 'stream-a:stream', 'emu:play', 'local-emu:run'], 'the unordered follow, as they came');
  assert.deepEqual(inOrder(matches, viewerOrder(bo, laptopId, 'game')), matches, 'no order: as they came');

  setViewerOrder(ana, phoneId, 'game', []);
  assert.deepEqual(viewerOrder(ana, phoneId, 'game'), [], 'an emptied order is removed');
  assert.deepEqual(Object.keys(ana.viewer_order), [laptopId]);
});

test('blocked storage still gives a device id, for this page', () => {
  const blocked = { getItem: () => { throw new Error('blocked'); }, setItem: () => { throw new Error('blocked'); } };
  assert.equal(deviceId(blocked, () => 'once'), 'once');
});

test('moveViewer moves one key up or down, within the list', () => {
  assert.deepEqual(moveViewer(['a', 'b', 'c'], 'c', -1), ['a', 'c', 'b']);
  assert.deepEqual(moveViewer(['a', 'b', 'c'], 'a', -1), ['a', 'b', 'c']);
  assert.deepEqual(moveViewer(['a', 'b', 'c'], 'a', 1), ['b', 'a', 'c']);
  assert.deepEqual(moveViewer(['a', 'b'], 'x', 1), ['a', 'b']);
});

test("a media type's viewers are those of plugins declaring it, or declaring none", () => {
  const viewers = [
    { plugin: 'emu', id: 'play' },
    { plugin: 'server-a', id: 'web' },
    { plugin: 'reader', id: 'read' },
  ];
  const plugins = [
    { id: 'emu', media_types: [] },
    { id: 'server-a', media_types: [{ id: 'game' }] },
    { id: 'reader', media_types: [{ id: 'book' }] },
  ];
  assert.deepEqual(viewersForType(viewers, plugins, 'game').map(viewerKey), ['emu:play', 'server-a:web']);
  assert.deepEqual(viewersForType(viewers, plugins, 'book').map(viewerKey), ['emu:play', 'reader:read']);
});

test('a session viewer opens each copy it can, as a component one does', () => {
  const viewer = { plugin: 'deck', id: 'play', accepts: ['audio/tape'], open: { kind: 'session' } };
  const copy = (plugin) => ({ plugin, item_id: `${plugin}-1`, available: true, asset_types: ['audio/tape'] });
  const item = { plugin: 'shelf', id: 'shelf-1', asset_types: ['audio/tape'], sources: [copy('shelf'), copy('attic')] };
  assert.deepEqual(waysToOpen(item, [viewer]).map(viewerKey), ['deck:play@shelf', 'deck:play@attic']);
});

test('a viewer opened from a title is told the asset types it was picked by', () => {
  const item = { plugin: 'shelf', id: 's1', asset_types: ['kind:a'] };
  const base = { plugin: 'shelf', item_id: 's1' };
  assert.deepEqual(viewerContext(item, null, base).asset_types, ['kind:a']);

  const copy = { plugin: 'other', item_id: 'o1', asset_types: ['kind:b'] };
  const told = viewerContext(item, copy, base);
  assert.deepEqual([told.plugin, told.item_id, told.asset_types], ['other', 'o1', ['kind:b']]);
  assert.deepEqual(viewerContext(item, { plugin: 'other', item_id: 'o1' }, base).asset_types, ['kind:a'], "a copy that doesn't say: the item's");

  const files = [{ name: 'a/one.x' }];
  assert.deepEqual(viewerContext({ ...item, files }, copy, base).files, files, 'and its files, as its library says');
  assert.equal(viewerContext(item, null, base).files, undefined);
});
