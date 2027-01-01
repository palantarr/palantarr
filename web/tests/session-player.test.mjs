// The session player: what it reads off the stream, where the pointer is
// on the picture, its gamepads, its frame's policy, and what the shell does
// for it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

globalThis.location = new URL('https://palantarr.example/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.HTMLElement ??= class {};
let element = null;
let Player = null;
globalThis.customElements ??= { define: (name, cls) => { element = name; Player = cls; } };
const { PROTOCOL, Places, TEXT_MAX_BYTES, asksForBar, padStates, parseFrame, placeFrom, pointIn } = await import('../lib/session-player.js');
const { frameAllow, sessionPolicy } = await import('../lib/frame-policy.js');
const { PLAYER, recordingOrigin, sessionHost, streamOrigin } = await import('../lib/sessions.js');
const { api } = await import('../lib/api.js');

test('a binary message is its header, then its bytes', () => {
  const frame = parseFrame(new Uint8Array([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 7, 8]).buffer);
  assert.deepEqual({ ...frame, data: [...frame.data] }, { kind: 1, alone: true, time: 258, data: [7, 8] });
  assert.equal(parseFrame(new ArrayBuffer(11)), null);
});

test('the pointer is a part of the picture, which is shown whole in the middle', () => {
  const box = { left: 10, top: 0, width: 400, height: 100 };
  const wide = { width: 200, height: 100 };
  assert.deepEqual(pointIn(box, wide, 210, 50), { x: 0.5, y: 0.5 });
  assert.deepEqual(pointIn(box, wide, 110, 0), { x: 0, y: 0 });
  assert.deepEqual(pointIn(box, wide, 20, 200), { x: 0, y: 1 }, 'beside it is its edge');
});

test('in full screen the bottom edge asks for the bar, unless something is dragged there', () => {
  const box = { bottom: 1080 };
  assert.deepEqual([asksForBar(box, 1070, 0), asksForBar(box, 900, 0), asksForBar(box, 1070, 1)], [true, false, false]);
  assert.equal(asksForBar(box, 1070, 1, true), true, 'a finger is a button held');
});

test('gamepads are the first few plugged in, to a hundredth', () => {
  const pad = (x) => ({ connected: true, buttons: [{ value: x }], axes: [x] });
  assert.deepEqual(padStates([null, pad(0.123), pad(1)], 1), [{ type: 'pad', index: 0, buttons: [0.12], axes: [0.12] }]);
  assert.deepEqual(padStates(null, 2), []);
});

test('a place kept is given as the plugin said it, and none as none', () => {
  const kept = { item_id: 't1', position: 0.5, cursor: 'side b', finished: false, updated_at: 'x' };
  assert.deepEqual(placeFrom([kept, {}]), { position: 0.5, cursor: 'side b', finished: false });
  assert.deepEqual(placeFrom([{ finished: true }]), { position: null, cursor: null, finished: true });
  assert.equal(placeFrom([]), null);
});

test('places are kept the newest every so often, the last at the end, a finished one at once', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const saved = [];
  const places = new Places(async (p) => { saved.push(p.cursor); }, 1000);
  places.take({ cursor: 'a' });
  places.take({ cursor: 'b' });
  assert.deepEqual(saved, []);
  t.mock.timers.tick(1000);
  await places.saving;
  assert.deepEqual(saved, ['b']);
  places.take({ cursor: 'c' });
  await places.flush();
  await places.flush();
  assert.deepEqual(saved, ['b', 'c'], 'and nothing twice');
  places.take({ cursor: 'd', finished: true });
  await places.saving;
  assert.deepEqual(saved, ['b', 'c', 'd']);
  const unread = new Places(null);
  unread.take({ cursor: 'a', finished: true });
  await unread.flush();
});

test("the player's frame reaches the app's own address by WebSocket, and nothing else", () => {
  assert.equal(streamOrigin(), 'wss://palantarr.example');
  const policy = sessionPolicy(streamOrigin());
  assert.equal(policy, "default-src 'none'; script-src blob:; style-src 'unsafe-inline'; connect-src wss://palantarr.example");
  for (const other of ['https://a.example', 'wss://a.example *', "wss://a.example; img-src *", 'wss:', null]) {
    assert.throws(() => sessionPolicy(other), String(other));
  }
  assert.equal(frameAllow({ streamOrigin: streamOrigin() }), 'fullscreen; autoplay; gamepad');
  assert.equal(recordingOrigin(), null, 'a server has sessions, not recordings of them');
  assert.equal(sessionPolicy(streamOrigin(), { mediaOrigin: 'https://demo.example' }), `${policy}; media-src https://demo.example`);
  assert.throws(() => sessionPolicy(streamOrigin(), { mediaOrigin: 'https://a.example *' }), /not an address/);
});

test('the player imports nothing, defines the element the shell asks for, and speaks the version the contract names', () => {
  const text = readFileSync(new URL(`../lib/${PLAYER.module}`, import.meta.url), 'utf8');
  assert.doesNotMatch(text, /^import /m);
  assert.equal(element, PLAYER.element);
  const contract = readFileSync(new URL('../../crates/sdk/src/sessions.rs', import.meta.url), 'utf8');
  assert.ok(contract.includes(`"${PROTOCOL}"`));
  assert.equal(TEXT_MAX_BYTES, 64 * 1024);
  assert.ok(contract.includes('SESSION_TEXT_MAX_BYTES: usize = 64 * 1024;'));
});

test("the shell starts, keeps and ends the player's session, and ends it as the page is left", async () => {
  const asked = [];
  api.startSession = async (...args) => { asked.push(['start', ...args]); return { state: 'started', id: 's1', url: '/api/v1/session-grants/t' }; };
  api.keepSession = async (...args) => { asked.push(['keep', ...args]); return { state: 'running' }; };
  api.endSession = async (...args) => { asked.push(['end', ...args]); };
  const page = new EventTarget();
  const item = { plugin: 'shelf', media_type: 'tape', item_id: 't1' };
  const host = sessionHost({ version: 1 }, { plugin: 'deck', id: 'play' }, item, page);
  assert.equal(host.version, 1);
  const size = { width: 2, height: 1 };
  assert.equal((await host.startSession(size, { position: 0.5 })).url, 'wss://palantarr.example/api/v1/session-grants/t');
  await host.keepSession('s1');
  page.dispatchEvent(new Event('pagehide'));
  await host.endSession('s1');
  page.dispatchEvent(new Event('pagehide'));
  assert.deepEqual(asked, [
    ['start', 'deck', 'play', item, size, { position: 0.5 }],
    ['keep', 'deck', 'play', 's1'],
    ['end', 'deck', 'play', 's1', { leaving: true }],
    ['end', 'deck', 'play', 's1'],
  ]);
});

test('one that is full is told as it is, with nothing to end', async () => {
  api.startSession = async () => ({ state: 'full', message: 'In use' });
  api.endSession = async () => assert.fail('nothing runs');
  const page = new EventTarget();
  const host = sessionHost({}, { plugin: 'deck', id: 'play' }, {}, page);
  assert.deepEqual(await host.startSession({}), { state: 'full', message: 'In use' });
  page.dispatchEvent(new Event('pagehide'));
});

test('a failed session with retry false has no Retry and says why; one without retry has one', () => {
  const calls = [];
  const player = new Player();
  Object.assign(player, {
    over: { hidden: true, firstChild: null, replaceChildren() {} },
    says: { textContent: '' },
    runs() {},
    end: () => Promise.resolve(),
    palantarr: {
      failed: (message, error, action) => {
        calls.push({ message, error: error.message, hasAction: typeof action === 'function' });
        return {};
      },
    },
  });
  player.heard(JSON.stringify({ type: 'ended', message: 'Encrypted disc', failed: true, retry: false }));
  player.heard(JSON.stringify({ type: 'ended', message: 'Stopped', failed: true }));
  assert.deepEqual(calls, [
    { message: 'The session failed', error: 'Encrypted disc', hasAction: false },
    { message: 'The session failed', error: 'Stopped', hasAction: true },
  ]);
});
