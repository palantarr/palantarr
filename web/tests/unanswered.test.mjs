// The notice a merged view shows for the sources it didn't hear from: run
// with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

// Just enough of a document for the notice: text, attributes, listeners, children.
class Node {
  constructor(tag) { Object.assign(this, { tag, attributes: {}, listeners: {}, children: [], className: '', text: '' }); }
  set textContent(t) { this.text = t; }
  get textContent() { return this.text + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join(''); }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
  find(tag) { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.findAll())].find((n) => n.tag === tag); }
  findAll() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.findAll())]; }
}
globalThis.document = { createElement: (tag) => new Node(tag) };
const { unanswered, unansweredText } = await import('../lib/el.js');

const names = { shelf: 'Shelf', tower: 'Tower', proxy: 'Containers' };
const name = (id) => names[id] || id;
const NOT_SET_UP = { plugin: 'proxy', error: 'not configured: URL (set PALANTARR_PROXY_URL, or in Settings)', kind: 'not_set_up' };

test('the sources that failed read as one line, by name, without their errors', () => {
  const failures = [
    { plugin: 'shelf', error: 'HTTP 502: upstream down at http://10.0.0.5' },
    { plugin: 'tower', error: 'timed out' },
  ];
  assert.equal(unansweredText(failures, name), "2 sources didn't answer: Shelf, Tower.");
  assert.equal(unansweredText([failures[1]]), "1 source didn't answer: tower.");
});

test('one shown from what it last had says so, and none is nothing', () => {
  assert.equal(unansweredText([{ plugin: 'shelf', error: 'x', stale: true }]),
    "1 source didn't answer: shelf (showing what it last had).");
  assert.equal(unansweredText([]), '');
  assert.equal(unansweredText(undefined), '');
  assert.equal(unanswered([], { name }), null);
});

test('a source failing twice is named once', () => {
  assert.equal(unansweredText([{ plugin: 'a', error: 'x' }, { plugin: 'a', error: 'y' }]), "1 source didn't answer: a.");
});

test("one not set up isn't one that didn't answer", () => {
  assert.equal(unansweredText([NOT_SET_UP], name), '');
  assert.equal(unansweredText([NOT_SET_UP, { plugin: 'shelf', error: 'x' }], name), "1 source didn't answer: Shelf.");
});

test('an admin is told one isn\'t set up yet, with its settings, apart from those sent to the Doctor', () => {
  const opened = [];
  const notice = unanswered([NOT_SET_UP, { plugin: 'shelf', error: 'HTTP 502: at http://10.0.0.5' }], {
    name, doctor: true, settings: (id) => opened.push(id),
  });
  const text = notice.textContent;
  assert.match(text, /1 source didn't answer: Shelf\. See the Doctor\./);
  assert.match(text, /Containers isn't set up yet\. Settings/);
  assert.doesNotMatch(text, /Containers.*didn't answer|10\.0\.0\.5|PALANTARR_PROXY_URL|not configured/);
  notice.find('button').listeners.click();
  assert.deepEqual(opened, ['proxy']);
});

test("anyone else is told an admin sets it up, with nothing to open", () => {
  const notice = unanswered([NOT_SET_UP, { ...NOT_SET_UP, stale: true }], { name });
  assert.equal(notice.textContent, "Containers isn't set up yet: an admin sets it up.");
  assert.equal(notice.find('button'), undefined);
  assert.equal(notice.find('a'), undefined);
});

const REFUSED = { plugin: 'shelf', error: 'upstream: Shelf returned HTTP 401 at http://10.0.0.5', kind: 'refused' };
const SLOW = { plugin: 'tower', error: 'timed out: the call\'s deadline passed', kind: 'timed_out' };

test('one that took too long is said so, apart from one that didn\'t answer', () => {
  assert.equal(unansweredText([SLOW], name), 'Tower took too long.');
  assert.equal(unansweredText([SLOW, { plugin: 'shelf', error: 'x' }], name), "1 source didn't answer: Shelf. Tower took too long.");
  assert.equal(unansweredText([{ ...SLOW, stale: true }], name), 'Tower (showing what it last had) took too long.');
  const notice = unanswered([SLOW], { name, doctor: true });
  assert.equal(notice.textContent, 'Tower took too long. See the Doctor.');
});

test('a kind from a newer contract reads as one that didn\'t answer', () => {
  assert.equal(unansweredText([{ plugin: 'shelf', error: 'x', kind: 'on_fire' }], name), "1 source didn't answer: Shelf.");
});

test('an admin is told who refused palantarr\'s credentials, with its settings, never what it said', () => {
  const opened = [];
  const notice = unanswered([REFUSED], { name, doctor: true, settings: (id) => opened.push(id) });
  assert.equal(notice.textContent, "Shelf refused palantarr's credentials. Settings");
  assert.equal(unansweredText([REFUSED], name), '', "not one that didn't answer");
  notice.find('button').listeners.click();
  assert.deepEqual(opened, ['shelf']);
  const others = unanswered([REFUSED, { ...REFUSED, stale: true }], { name });
  assert.equal(others.textContent, "Shelf refused palantarr's credentials: an admin sets working ones.");
  assert.doesNotMatch(others.textContent, /401|10\.0\.0\.5|upstream/);
});

/** `d` as the notice says a time: its local day and hour, the day left out today. */
function shownAt(d) {
  const day = (t) => new Date(t.getTime() - t.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  const hm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  return day(d) === day(new Date()) ? hm : `${day(d)} ${hm}`;
}

test('one limited is said to be, and when it\'s tried again', () => {
  const soon = new Date(Date.now() + 60 * 60 * 1000);
  const limited = { plugin: 'shelf', error: 'upstream: HTTP 429', kind: 'limited', retry_after: soon.toISOString() };
  assert.equal(unanswered([limited], { name }).textContent, `Shelf is limiting requests; trying again after ${shownAt(soon)}.`);
  const far = new Date('2098-01-01T00:00:00Z');
  assert.match(shownAt(far), /^\d{4}-\d\d-\d\d \d\d:\d\d$/, 'another day: its day too');
  assert.equal(unanswered([{ ...limited, retry_after: far.toISOString() }], { name }).textContent,
    `Shelf is limiting requests; trying again after ${shownAt(far)}.`);
  const later = unanswered([{ ...limited, retry_after: undefined }], { name, doctor: true });
  assert.equal(later.textContent, 'Shelf is limiting requests; trying again later.');
});
