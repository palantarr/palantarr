// A minimal DOM and a fake host for the Activity plugin's screens, for its
// tests.

import { pictureBy } from '../../../web/lib/el.js';

/** `nodes` as children: nested lists flattened, nothing left out. */
const kept = (nodes) => nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== '');

/** An element as far as the screen uses one: attributes, children, text. */
export class FakeElement {
  constructor(tag = 'screen', attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = attrs;
    this.children = kept([children]);
    this.style = {};
  }

  setAttribute(name, value) { this.attrs[name] = value; }

  replaceChildren(...nodes) { this.children = kept(nodes); }

  set textContent(value) { this.attrs.text = value; this.children = []; }

  get textContent() {
    if (this.tag === 'style') return '';
    return (this.attrs.text || '') + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join('');
  }
}

globalThis.HTMLElement = FakeElement;
globalThis.window = new EventTarget();
globalThis.document = { hidden: false };
const screens = {};
globalThis.customElements = { get: () => undefined, define: (name, cls) => { screens[name] = cls; } };
await import('../ui/discover.js');
await import('../ui/activity.js');

/** Screen `name`, connected to a host answering as `over` says, and settled. */
export async function shown(name, over) {
  const view = new screens[name]();
  view.palantarr = {
    el: (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []),
    picture: pictureBy((tag, attrs) => new FakeElement(tag, attrs)),
    bytes: (n) => (n ? `${n} B` : ''),
    unanswered: () => null,
    failed: (message, error, retry) => {
      console.error(`${message}:`, error);
      return new FakeElement('div', { class: 'notice' }, [`${message}: ${error.message}`, retry ? new FakeElement('button', { text: 'Retry', onclick: retry }) : null]);
    },
    pluginNames: async () => ({ fetcher: 'Fetcher', other: 'The other one' }),
    mediaTypes: async () => [{ id: 'movie', name: 'Films' }],
    ...over,
  };
  view.connectedCallback();
  await settled();
  return view;
}

export const settled = () => new Promise((r) => setImmediate(r));
