// Keyboard, remote and gamepad navigation: an arrow moves focus to the
// nearest control that way; Back keys go back; a pad's d-pad and A/B are
// the same keys.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { HOLD_MS, closestTo, edgeOf, holdWatch, isBackKey, keepsArrow, nearestTo, padActions, padChord, padPresses, startFrameNav } from '../lib/spatial.js';

const box = (id, x, y, w = 100, h = 40) => ({ id, x, y, w, h });

test('an arrow picks the nearest control that way, not one behind', () => {
  const from = box('from', 200, 200);
  const all = [box('left', 50, 200), box('right', 350, 200), box('far right', 600, 200),
    box('up', 200, 100), box('down', 200, 300)];
  assert.equal(nearestTo(from, all, 'right').id, 'right');
  assert.equal(nearestTo(from, all, 'left').id, 'left');
  assert.equal(nearestTo(from, all, 'up').id, 'up');
  assert.equal(nearestTo(from, all, 'down').id, 'down');
});

test('a control in line beats a nearer one off to the side', () => {
  const from = box('from', 200, 200);
  const all = [box('in line', 200, 400), box('diagonal', 420, 290)];
  assert.equal(nearestTo(from, all, 'down').id, 'in line');
});

test('a row of cards moves along the row, then wraps nowhere', () => {
  const row = [0, 1, 2].map((i) => box(`card ${i}`, i * 120, 0));
  assert.equal(nearestTo(row[0], row, 'right').id, 'card 1');
  assert.equal(nearestTo(row[2], row, 'right'), null);
});

test('overlapping boxes, like a sidebar beside a page, still count as that way', () => {
  const sidebar = box('sidebar link', 0, 100, 220, 32);
  const page = box('page button', 240, 20, 120, 40);
  assert.equal(nearestTo(sidebar, [page], 'right').id, 'page button');
  assert.equal(nearestTo(page, [sidebar], 'left').id, 'sidebar link');
});

test('the control itself and empty boxes are never picked', () => {
  const from = box('from', 0, 0);
  assert.equal(nearestTo(from, [from, box('hidden', 200, 0, 0, 0)], 'right'), null);
});

test('Back is a remote\'s Back, and Escape or Backspace outside a text field', () => {
  assert.equal(isBackKey({ key: 'Escape' }), true);
  assert.equal(isBackKey({ key: 'BrowserBack' }), true);
  assert.equal(isBackKey({ key: 'GoBack' }), true);
  assert.equal(isBackKey({ key: 'Backspace' }), true);
  assert.equal(isBackKey({ key: 'Backspace', editing: true }), false);
  assert.equal(isBackKey({ key: 'Escape', editing: true }), false);
  assert.equal(isBackKey({ key: 'BrowserBack', editing: true }), true);
  assert.equal(isBackKey({ key: 'Escape', alt: true }), false);
  assert.equal(isBackKey({ key: 'Enter' }), false);
});

test('a pad\'s d-pad and A/B press the keys once per press, not while held', () => {
  const pressed = (...ix) => Array.from({ length: 16 }, (_, i) => ix.includes(i));
  assert.deepEqual(padPresses(pressed(), pressed(15)), ['ArrowRight']);
  assert.deepEqual(padPresses(pressed(15), pressed(15)), []);
  assert.deepEqual(padPresses(pressed(15), pressed(12, 0)), ['Enter', 'ArrowUp']);
  assert.deepEqual(padPresses(pressed(), pressed(1, 13, 14)), ['Escape', 'ArrowDown', 'ArrowLeft']);
  assert.deepEqual(padPresses(undefined, pressed(3)), []);
});

test('focus coming into a frame lands on the control nearest the edge it came in by', () => {
  const view = { w: 800, h: 600 };
  const grid = [box('top left', 20, 20), box('top right', 600, 20), box('bottom left', 20, 500)];
  assert.equal(nearestTo(edgeOf(view, 'down'), grid, 'down').id, 'top left');
  assert.equal(nearestTo(edgeOf(view, 'left'), grid, 'left').id, 'top right');
  assert.equal(nearestTo(edgeOf(view, 'up'), grid, 'up').id, 'bottom left');
  assert.equal(nearestTo(edgeOf(view, 'right'), grid, 'right').id, 'top left');
});

test('a one-line text field keeps left and right; up and down move on', () => {
  const search = { tag: 'INPUT', type: 'search' };
  assert.equal(keepsArrow(search, 'left'), true);
  assert.equal(keepsArrow(search, 'right'), true);
  assert.equal(keepsArrow(search, 'up'), false);
  assert.equal(keepsArrow(search, 'down'), false);
  for (const own of [{ tag: 'TEXTAREA' }, { tag: 'SELECT', list: true }, { tag: 'INPUT', type: 'number' },
    { tag: 'DIV', editable: true }]) {
    for (const dir of ['up', 'down', 'left', 'right']) assert.equal(keepsArrow(own, dir), true, JSON.stringify(own) + dir);
  }
  for (const not of [{ tag: 'BUTTON' }, { tag: 'A' }, { tag: 'INPUT', type: 'checkbox' }]) {
    assert.equal(keepsArrow(not, 'down'), false);
  }
});

test('a control drawn again where a focused one was takes the focus: the closest, any way', () => {
  const was = box('was', 200, 200);
  const all = [box('far', 900, 900), box('redrawn', 205, 200), box('beside', 320, 200)];
  assert.equal(closestTo(was, all).id, 'redrawn');
  assert.equal(closestTo(was, []), null);
  assert.equal(closestTo(was, [box('hidden', 200, 200, 0, 0), box('only', 600, 0)]).id, 'only');
});

test('a closed list and a slider never take a step past them: arrows move on, Enter opens a list', () => {
  for (const dir of ['up', 'down', 'left', 'right']) assert.equal(keepsArrow({ tag: 'SELECT' }, dir), false, dir);
  const slider = { tag: 'INPUT', type: 'range' };
  assert.equal(keepsArrow(slider, 'left'), true);
  assert.equal(keepsArrow(slider, 'right'), true);
  assert.equal(keepsArrow(slider, 'up'), false);
  assert.equal(keepsArrow(slider, 'down'), false);
});

// A viewer that takes the input (a game) gets every button while it's open
// full: the pad stands aside, but for the exit chord.
const held = (...ix) => Array.from({ length: 17 }, (_, i) => ix.includes(i));

test('Select and Start pressed together are the exit chord, once as the second goes down', () => {
  assert.equal(padChord(held(8), held(8, 9)), true);
  assert.equal(padChord(held(9), held(8, 9)), true);
  assert.equal(padChord(held(), held(8, 9)), true);
  assert.equal(padChord(held(8, 9), held(8, 9)), false, 'held, not pressed again');
  assert.equal(padChord(held(), held(8)), false);
  assert.equal(padChord(held(), held(9, 0)), false);
  assert.equal(padChord(undefined, held(8, 9)), false, 'not on the first look at a pad');
});

test('while the input is captured, a pad presses no keys: only its chord exits', () => {
  assert.deepEqual(padActions(held(), held(1, 12), true), { keys: [], exit: false });
  assert.deepEqual(padActions(held(0), held(0, 13), true), { keys: [], exit: false });
  assert.deepEqual(padActions(held(8), held(8, 9), true), { keys: [], exit: true });
});

test('otherwise a pad presses its keys and its chord is nothing of its own', () => {
  assert.deepEqual(padActions(held(), held(1, 12), false), { keys: ['Escape', 'ArrowUp'], exit: false });
  assert.deepEqual(padActions(held(8), held(8, 9), false), { keys: [], exit: false });
});

test('a key held down, seen by its repeats, counts once it has been held long enough', () => {
  const hold = holdWatch('Escape');
  assert.equal(hold({ key: 'Escape', repeat: false }, 0), false, 'a press is not a hold');
  assert.equal(hold({ key: 'Escape', repeat: true }, HOLD_MS - 1), false);
  assert.equal(hold({ key: 'Escape', repeat: true }, HOLD_MS), true);
});

test('pressing a key again, rather than holding it, starts the hold over', () => {
  const hold = holdWatch('Escape', 1000);
  assert.equal(hold({ key: 'Escape', repeat: false }, 0), false);
  assert.equal(hold({ key: 'Escape', repeat: false }, 900), false);
  assert.equal(hold({ key: 'Escape', repeat: true }, 1500), false);
  assert.equal(hold({ key: 'Escape', repeat: true }, 1900), true);
});

test('only the watched key holds; a repeat seen first starts the hold', () => {
  const hold = holdWatch('Escape', 1000);
  assert.equal(hold({ key: 'x', repeat: true }, 5000), false);
  assert.equal(hold({ key: 'Escape', repeat: true }, 6000), false);
  assert.equal(hold({ key: 'Escape', repeat: true }, 7000), true);
});

test('what opens and closes a section is a control too', () => {
  const win = emptyFrame();
  let asked = '';
  win.document.querySelectorAll = (what) => { asked += what; return []; };
  startFrameNav(win, () => {});
  win.dispatchEvent(keydown('ArrowDown'));
  assert.match(asked, /, summary,/);
});

test('a pad\'s arrow in a frame is the screen\'s to use before it moves focus', () => {
  const win = emptyFrame();
  const sent = [];
  const pressed = [];
  globalThis.KeyboardEvent ??= class extends Event { constructor(type, init) { super(type, init); this.key = init.key; } };
  win.document.body = { tagName: 'BODY', dispatchEvent: (e) => { pressed.push(e.key); if (e.key === 'ArrowRight') e.preventDefault(); win.dispatchEvent(e); } };
  startFrameNav(win, (m) => sent.push(m));
  for (const key of ['ArrowRight', 'ArrowUp']) {
    win.dispatchEvent(Object.assign(new Event('message'), { source: win.parent, data: { palantarrKey: key } }));
  }
  assert.deepEqual(pressed, ['ArrowRight', 'ArrowUp']);
  assert.deepEqual(sent, [{ edge: 'up' }]);
});

/** A frame's window with nothing to focus in it: just enough for its
 *  navigation, which tells `sent` what it would ask of the shell. */
function emptyFrame() {
  const win = new EventTarget();
  Object.assign(win, {
    innerWidth: 800,
    innerHeight: 600,
    parent: {},
    MutationObserver: class { observe() {} disconnect() {} },
  });
  win.document = { querySelectorAll: () => [], activeElement: null, body: {}, hasFocus: () => true, addEventListener() {}, defaultView: win };
  return win;
}

const keydown = (key) => Object.assign(new Event('keydown', { cancelable: true }), { key });

test('in a frame, an arrow with nowhere to go and Back are passed to the shell', () => {
  const win = emptyFrame();
  const sent = [];
  startFrameNav(win, (m) => sent.push(m));
  win.dispatchEvent(keydown('ArrowUp'));
  win.dispatchEvent(keydown('Backspace'));
  assert.deepEqual(sent, [{ edge: 'up' }, { key: 'Backspace' }]);
});

test('in a frame whose screen takes the input, arrows and Back are its own', () => {
  const win = emptyFrame();
  const sent = [];
  startFrameNav(win, (m) => sent.push(m), null, { captured: true });
  const arrow = keydown('ArrowUp');
  win.dispatchEvent(arrow);
  win.dispatchEvent(keydown('Backspace'));
  assert.deepEqual(sent, []);
  assert.equal(arrow.defaultPrevented, false);
});
