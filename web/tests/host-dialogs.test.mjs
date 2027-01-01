// A screen's dialogs and downloads, drawn by the app through the host API:
// a framed screen's sandbox allows scripts only, so its own confirm(),
// prompt() and downloads do nothing. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

const clicks = [];
// Just enough of a document for a dialog: elements with attributes,
// listeners and children, a body to add them to, focus and clicks.
class FakeNode {
  constructor(tag) {
    Object.assign(this, { tag, attributes: {}, listeners: {}, children: [], className: '', textContent: '', parent: null });
  }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { for (const n of c) { if (n && typeof n === 'object') n.parent = this; this.children.push(n); } }
  remove() { if (this.parent) this.parent.children = this.parent.children.filter((c) => c !== this); this.parent = null; }
  focus() { globalThis.document.activeElement = this; }
  click() { clicks.push(this); }
  /** Every node under this one, itself first. */
  all() { return [this, ...this.children.filter((c) => c instanceof FakeNode).flatMap((c) => c.all())]; }
  appendChild(n) { this.append(n); return n; }
  /** The first node under this one a selector of tags (`h1, h2`) or `[attr]` names. */
  querySelector(sel) {
    const wanted = sel.split(',').map((x) => x.trim());
    return this.all().slice(1).find((n) => wanted.some((w) => (w.startsWith('[') ? w.slice(1, -1) in n.attributes : n.tag === w))) || null;
  }
  getClientRects() { return [1]; }
  contains(n) { return this.all().includes(n); }
}
const body = new FakeNode('body');
const keyListeners = new Set();
globalThis.document = {
  createElement: (tag) => new FakeNode(tag), body, activeElement: null,
  addEventListener: (k, f) => { if (k === 'keydown') keyListeners.add(f); },
  removeEventListener: (k, f) => { if (k === 'keydown') keyListeners.delete(f); },
  querySelectorAll: (sel) => (sel === '.dc-overlay' ? body.children.filter((c) => c.className === 'dc-overlay') : []),
};
globalThis.location = new URL('http://palantarr.localhost/');
globalThis.window = { location: globalThis.location, addEventListener() {}, dispatchEvent() {} };
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.sessionStorage = { getItem: () => null, setItem() {}, removeItem() {} };
const { createHost, framedHost, HOST_CALLS } = await import('../lib/host.js');

const host = createHost({ plugin: 'shelf' });
const shown = () => body.children.filter((c) => c.className === 'dc-overlay');
const button = (text) => shown()[0].all().find((n) => n.tag === 'button' && n.textContent === text);
const input = () => shown()[0].all().find((n) => n.tag === 'input');
// A key as the browser sends it: to the document's listeners, then the target's.
const key = (k, target = document.activeElement) => {
  const e = { key: k, target, preventDefault() {}, stopPropagation() {} };
  for (const f of [...keyListeners]) f(e);
  if (target && target.listeners && target.listeners.keydown) target.listeners.keydown(e);
};
const settle = () => new Promise((r) => setTimeout(r, 0));

test('a framed screen is offered the dialogs and downloads', () => {
  for (const name of ['confirm', 'prompt', 'download']) assert.ok(HOST_CALLS.includes(name), name);
});

test("confirm asks in the app's own dialog, named for the plugin, and answers OK as true", async () => {
  const answer = host.confirm('Delete "Old"?');
  assert.equal(shown().length, 1);
  const texts = shown()[0].all().map((n) => n.textContent);
  assert.ok(texts.includes('shelf') && texts.includes('Delete "Old"?'), texts.join('|'));
  assert.equal(document.activeElement, button('OK'));
  button('OK').listeners.click();
  assert.equal(await answer, true);
  assert.equal(shown().length, 0);
});

test('confirm answers Cancel, Escape and a click outside as false', async () => {
  let answer = host.confirm('Sure?');
  button('Cancel').listeners.click();
  assert.equal(await answer, false);
  answer = host.confirm('Sure?');
  key('Escape');
  assert.equal(await answer, false);
  answer = host.confirm('Sure?');
  const overlay = shown()[0];
  overlay.listeners.click({ target: overlay });
  assert.equal(await answer, false);
  assert.equal(shown().length, 0);
});

test('prompt starts from the value given and answers what was typed, or null when cancelled', async () => {
  let answer = host.prompt('Save as', 'Mine');
  assert.equal(input().value, 'Mine');
  assert.equal(document.activeElement, input());
  input().value = 'Ours';
  key('Enter', input());
  assert.equal(await answer, 'Ours');
  answer = host.prompt('A reason (optional):');
  assert.equal(input().value, '');
  button('OK').listeners.click();
  assert.equal(await answer, '');
  answer = host.prompt('A reason (optional):');
  key('Escape');
  assert.equal(await answer, null);
});

test('a dialog asked while another is open answers that one as cancelled: one at a time', async () => {
  const first = host.prompt('First');
  const second = host.confirm('Second');
  assert.equal(await first, null);
  assert.equal(shown().length, 1);
  button('OK').listeners.click();
  assert.equal(await second, true);
});

test('what a dialog says is text, whatever it holds', async () => {
  const answer = host.confirm('<img src=x onerror=alert(1)>');
  const p = shown()[0].all().find((n) => n.textContent === '<img src=x onerror=alert(1)>');
  assert.ok(p, 'the markup is a text node');
  assert.ok(!shown()[0].all().some((n) => 'innerHTML' in n));
  button('Cancel').listeners.click();
  await answer;
});

test('download saves text or a Blob under a safe file name, of its type', async () => {
  const made = [];
  const createObjectURL = URL.createObjectURL;
  URL.createObjectURL = (blob) => { made.push(blob); return `blob:test/${made.length}`; };
  try {
    await host.download('../../etc/re:port?.csv', 'a,b\n', 'text/csv');
    const a = clicks.at(-1);
    assert.equal(a.tag, 'a');
    assert.equal(a.attributes.download, 're_port_.csv');
    assert.equal(a.attributes.href, 'blob:test/1');
    assert.equal(a.parent, null, 'the link is gone once clicked');
    assert.equal(made.length, 1);
    assert.equal(made[0].type, 'text/csv');
    assert.equal(await made[0].text(), 'a,b\n');
    await host.download('notes.txt', new Blob(['hi'], { type: 'text/plain' }));
    assert.equal(made[1].type, 'text/plain');
    await assert.rejects(host.download('x.bin', { not: 'data' }), /text or a Blob/);
  } finally {
    URL.createObjectURL = createObjectURL;
  }
});

// A framed screen's own code may ask without the user doing anything: the
// app asks the user first, and saves only on their OK (which is also the
// click a browser wants before it downloads).
test("a framed screen's download is the user's to allow", async () => {
  const createObjectURL = URL.createObjectURL;
  URL.createObjectURL = () => 'blob:test/framed';
  try {
    const framed = framedHost(createHost({ plugin: 'shelf' }), 'shelf');
    const before = clicks.length;
    let answer = framed.download('../report.csv', 'a,b\n', 'text/csv');
    await settle();
    assert.equal(clicks.length, before, 'nothing saved before the user answers');
    const texts = shown()[0].all().map((n) => n.textContent);
    assert.ok(texts.includes('shelf') && texts.some((t) => t.includes('report.csv')), texts.join('|'));
    button('Cancel').listeners.click();
    assert.equal(await answer, false);
    assert.equal(clicks.length, before, 'declined: nothing saved');
    answer = framed.download('report.csv', 'a,b\n', 'text/csv');
    await settle();
    button('OK').listeners.click();
    assert.equal(await answer, true);
    assert.equal(clicks.at(-1).attributes.download, 'report.csv');
    await assert.rejects(framed.download('x.bin', { not: 'data' }), /text or a Blob/);
    assert.equal(shown().length, 0, 'no question for what is no download');
  } finally {
    URL.createObjectURL = createObjectURL;
  }
});

test('framing changes only the download, and adds what its storage keeps', () => {
  const host = createHost({ plugin: 'shelf' });
  const framed = framedHost(host, 'shelf');
  assert.deepEqual(Object.keys(framed).sort(), [...Object.keys(host), 'keep', 'kept'].sort());
  for (const k of Object.keys(host)) if (k !== 'download') assert.equal(framed[k], host[k], k);
});

test('a downloaded file is named by its last part, without what a file system would refuse', async () => {
  const { fileName } = await import('../lib/dialogs.js');
  assert.equal(fileName('../../etc/re:port?.csv'), 're_port_.csv');
  assert.equal(fileName('a\\b\\c.txt'), 'c.txt');
  assert.equal(fileName('...hidden'), 'hidden');
  assert.equal(fileName(''), 'download');
  assert.equal(fileName(null), 'download');
  assert.equal(fileName('x'.repeat(300)).length, 120);
  await settle();
});
