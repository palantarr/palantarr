// A game's start: EmulatorJS said "Loading…" for as long as a request went
// unanswered, and its failures reached the console without a reason.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { refusal, watchStart } from '../ui/start.js';

/** The host's `watcher`, as the contract has it
 *  (docs/developing/plugins/ui-and-contributions.md), by the test's clock:
 *  what's unsettled past ten seconds is logged and told, until it settles. */
function watcher({ waiting, now, later, cancel, warn }) {
  const slow = new Set();
  let told = () => {};
  return {
    onChange(fn) { told = fn; },
    watch(what, promise) {
      const since = now();
      const one = { what, since };
      const timer = later(() => {
        warn(`${what}: ${waiting} after ${(now() - since) / 1000} s`);
        slow.add(one);
        told([...slow]);
      }, 10_000);
      return promise.finally(() => {
        cancel(timer);
        if (slow.delete(one)) told([...slow]);
      });
    },
  };
}

/** A game starting, with its clock, its text and what's said of it in hand. */
function rig() {
  let now = 0;
  const timers = new Set();
  const later = (fn, ms, every) => { const t = { fn, at: now + ms, every }; timers.add(t); return t; };
  const clock = { now: () => now, later: (fn, ms) => later(fn, ms), every: (fn, ms) => later(fn, ms, ms), cancel: (t) => timers.delete(t) };
  const settled = () => new Promise((r) => { setImmediate(r); });
  const pass = async (ms) => {
    await settled();
    for (const end = now + ms; now < end;) {
      now += 1000;
      for (const t of [...timers]) if (t.at <= now) { if (t.every) t.at += t.every; else timers.delete(t); t.fn(); }
    }
    await settled();
  };
  let changed;
  globalThis.MutationObserver = class {
    constructor(fn) { changed = fn; }
    observe() {}
    disconnect() { changed = () => {}; }
  };
  const said = { logged: [], shown: '', failed: [], ran: [], running: false };
  const text = { textContent: 'Loading...', style: {}, classList: { contains: () => said.error } };
  const on = {};
  const ejs = {
    textElem: text,
    on: (event, fn) => { on[event] = fn; },
    startGameError: () => { throw new Error('its own takes the page down'); },
    startGame: () => said.ran.push('startGame'),
    initModule: () => said.ran.push('initModule'),
    initGameCore: () => said.ran.push('initGameCore'),
    downloadFiles: () => said.ran.push('downloadFiles'),
  };
  const start = watchStart(ejs, {}, {
    watcher: (given) => watcher({ ...given, now: clock.now, later: clock.later, cancel: clock.cancel, warn: (m) => said.logged.push(m) }),
    show: (line) => { said.shown = line; },
    game: 'Orbit.chd, 7 MB',
    running: (is) => { said.running = is; },
    fail: (what, why) => said.failed.push([what, String((why && why.message) || why)]),
    clock,
  });
  const says = async (line, error = false) => { said.error = error; text.textContent = line; changed(); await pass(0); };
  return { said, ejs, start, says, pass, on };
}

test('a step that moves nowhere for long is said and logged, with how long, until it moves', async () => {
  const { said, says, pass } = rig();
  await says('Download Game Data');
  await pass(9_000);
  assert.deepEqual([said.shown, said.logged], ['', []]);
  await pass(3_000);
  assert.match(said.shown, /Download Game Data.*12 s/);
  assert.equal(said.logged.length, 1);
  assert.match(said.logged[0], /emulatorjs-integration.*Download Game Data.*10 s/);
  await says('Download Game Data 4%');
  assert.equal(said.shown, '', 'it moved');
});

test('one that keeps moving, however long it takes, says nothing', async () => {
  const { said, says, pass } = rig();
  for (let i = 0; i < 20; i += 1) { await says(`Download Game Core ${i}%`); await pass(5_000); }
  assert.deepEqual([said.shown, said.logged], ['', []]);
});

test('a game that started is watched no longer', async () => {
  const { said, on, pass } = rig();
  await pass(12_000);
  assert.match(said.shown, /Loading/);
  on.start();
  await pass(60_000);
  assert.equal(said.shown, '');
  assert.equal(said.failed.length, 0);
});

test("EmulatorJS's own failure is told once, with why its request failed, and goes no further", async () => {
  const { said, ejs, start, says, pass } = rig();
  start.because(new Error('its file: HTTP 502'));
  ejs.startGameError('Network Error');
  ejs.startGameError('Network Error');
  await says('Network Error');
  assert.deepEqual(said.failed, [['Network Error', 'its file: HTTP 502']]);
  await pass(60_000);
  assert.equal(said.shown, '', 'said to have failed, not to be waiting');
});

test('one with no reason known says where there may be more', async () => {
  const { said, says } = rig();
  await says('Network Error');
  assert.match(said.failed[0][1], /console/);
});

test('one that failed as it was made is told too', async () => {
  const { said, says } = rig();
  await says('Outdated graphics driver', true);
  assert.equal(said.failed[0][0], 'Outdated graphics driver');
});

test('what EmulatorJS caught, wherever it was thrown, is why it failed to start', async () => {
  const { warn } = console;
  const warned = [];
  console.warn = (...args) => warned.push(args);
  try {
    const { said, ejs } = rig();
    // As its own catch does: to the console, and then only that it failed.
    console.warn('Failed to start game', new TypeError("Cannot set properties of undefined (setting 'disk')"));
    ejs.startGameError('Failed to start game');
    assert.deepEqual(said.failed, [['Failed to start game', "Cannot set properties of undefined (setting 'disk')"]]);
    assert.equal(warned.length, 1, 'and is still in the console');

    console.warn('Failed to start game', new Error('said after it failed'));
    assert.equal(said.failed.length, 1);
    assert.equal(warned.length, 2);
  } finally {
    console.warn = warn;
  }
});

test("a core that throws as it's made is a start that failed, which EmulatorJS hears of", async () => {
  const { ejs } = rig();
  const thrown = new Error('made up to throw');
  globalThis.window = { EJS_Runtime: () => { throw thrown; } };
  ejs.initModule();
  await assert.rejects(globalThis.window.EJS_Runtime({}), thrown);
});

test('a start that ended, however it did, leaves the console as it was', async () => {
  const { warn } = console;
  for (const ends of [({ on }) => on.start(), ({ start }) => start.leave(), ({ ejs }) => ejs.startGameError('no')]) {
    const at = rig();
    assert.notEqual(console.warn, warn);
    ends(at);
    assert.equal(console.warn, warn);
  }
});

test('one left behind for another try starts nothing', async () => {
  const { said, ejs, start, pass } = rig();
  start.leave();
  for (const step of ['initGameCore', 'initModule', 'downloadFiles', 'startGame']) ejs[step]();
  await pass(60_000);
  assert.deepEqual([said.ran, said.shown, said.logged], [[], '', []]);
});

test("why a core didn't take a game is in its log, whatever the core", () => {
  for (const { why, log, said } of JSON.parse(readFileSync(new URL('refusals.json', import.meta.url), 'utf8'))) {
    assert.equal(refusal(log), said, why);
  }
});

/** `rig`, its core run with a game, saying `log` as it does; `throws`, as
 *  some do once they've refused one. */
async function plays(log, throws = null) {
  const at = rig();
  const { ejs, said, on } = at;
  let given;
  globalThis.window = { EJS_Runtime: async (options) => { given = options; return {}; } };
  ejs.initModule();
  await globalThis.window.EJS_Runtime({ printErr: () => {} });
  let args;
  ejs.Module = {
    callMain: (its) => {
      args = its;
      log.forEach((line) => given.printErr(line));
      if (throws) throw throws;
    },
  };
  // As EmulatorJS's own.
  ejs.startGame();
  try {
    ejs.Module.callMain(['/Orbit.chd']);
    on.start();
  } catch {
    ejs.startGameError('Failed to start game');
  }
  return { ...at, args, tell: (line) => given.printErr(line), said };
}
const TOOK = ['[INFO] RetroArch 1.21.0', '[INFO] [Content]: Loading content file: "/Orbit.gb".'];
const REFUSED = ['[INFO] RetroArch 1.21.0', '[libretro ERROR] no such track', '[ERROR] [Content]: Failed to load content'];

test("a game its core didn't take is said, with why, never left at the emulator's own menu", async () => {
  const { said, args } = await plays(REFUSED);
  assert.deepEqual(args, ['-v', '/Orbit.chd'], 'it says what it does only when asked to');
  assert.deepEqual(said.failed, [["its core didn't take Orbit.chd, 7 MB", 'no such track']]);
  assert.equal(said.running, false);
});

test('one whose core then throws is told as refused, not as that', async () => {
  const { said } = await plays(REFUSED, new Error('table index is out of bounds'));
  assert.deepEqual(said.failed, [["its core didn't take Orbit.chd, 7 MB", 'no such track']]);
});

test("a game is running once its core took it; one that's refused later, off the page's thread, isn't", async () => {
  const { said, tell } = await plays(TOOK);
  assert.deepEqual([said.running, said.failed], [true, []]);
  REFUSED.slice(1).forEach(tell);
  tell(REFUSED[2]);
  assert.deepEqual([said.running, said.failed.length], [false, 1]);
});

test("a console started with no disc, its core couldn't read it, is no game running", async () => {
  const { said } = await plays([TOOK[0], '[libretro ERROR] Yabause: Cannot initialize ISO-File Virtual Drive', '[INFO] [Core]: Geometry: 320x240']);
  assert.equal(said.running, false);
  assert.deepEqual(said.failed, [["its core didn't take Orbit.chd, 7 MB", 'Yabause: Cannot initialize ISO-File Virtual Drive']]);
});

test('one whose core has said nothing yet is not known to run', async () => {
  const { said, tell } = await plays([]);
  assert.deepEqual([said.running, said.failed], [false, []]);
  tell(TOOK[0]);
  assert.equal(said.running, true, 'one with threads says it later');
});

test('the discs of a game can be listed as it starts, before its settings are', () => {
  const { ejs } = rig();
  ejs.Module = { callMain: () => {} };
  ejs.startGame();
  ejs.allSettings.disk = '0';
});
