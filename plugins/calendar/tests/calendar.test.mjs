// The calendar screen against a fake host, a fake EventCalendar and a
// minimal DOM: what it says when a read fails. Run with
// `node --test plugins/calendar/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

/** `nodes` as children: nested lists flattened, nothing left out. */
const kept = (nodes) => nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== '');

/** An element as far as the screen uses one: attributes, children, text. */
class FakeElement {
  constructor(tag = 'palantarr-calendar', attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = attrs;
    this.classList = { add: () => {} };
    this.children = kept([children]);
  }

  replaceChildren(...nodes) { this.children = kept(nodes); }

  get textContent() {
    return (this.attrs.text || '') + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join('');
  }

  /** Every element under this one, this one first. */
  all() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.all())]; }
}

let View;
let options;
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { define: (_, cls) => { View = cls; } };
globalThis.EC_CSS = '';
globalThis.EventCalendar = { create: (_, opts) => { options = opts; return { refetchEvents: () => {} }; }, destroy: () => {} };
await import('../ui/calendar.js');

/** The screen, connected to a host answering as `over` says; its events
 *  asked for once. */
async function shown(over) {
  const view = new View();
  view.palantarr = {
    el: (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []),
    injectStyle: () => {},
    unanswered: () => null,
    failed: (message, error, retry) => {
      console.error(`${message}:`, error);
      return new FakeElement('div', { class: 'notice' }, [`${message}: ${error.message}`, retry ? new FakeElement('button', { text: 'Retry', onclick: retry }) : null]);
    },
    typeColour: () => '#888',
    localDay: (d) => d.toISOString().slice(0, 10),
    calendar: async () => ({ entries: [], failures: [] }),
    pluginNames: async () => ({}),
    mediaTypes: async () => [],
    ...over,
  };
  view.connectedCallback();
  await events();
  return view;
}

/** The calendar's events, asked for as EventCalendar does. */
const events = () => options.eventSources[0].events({ start: new Date('2026-12-01'), end: new Date('2026-12-31') });

for (const read of ['pluginNames', 'mediaTypes']) {
  test(`${read} failing is said so, and a retry asks again`, async (t) => {
    const told = [];
    t.mock.method(console, 'error', (...args) => told.push(args.join(' ')));
    let asked = 0;
    const view = await shown({ [read]: async () => { asked += 1; if (asked === 1) throw new Error('down'); return read === 'mediaTypes' ? [] : {}; } });
    const notices = view.children[0];
    assert.match(notices.textContent, /Couldn't load the calendar: down/);
    assert.equal(told.length, 1);

    notices.all().find((e) => e.attrs.text === 'Retry').attrs.onclick();
    await events();
    assert.equal(asked, 2);
    assert.doesNotMatch(notices.textContent, /Couldn't/);
  });
}
