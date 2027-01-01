// The requests plugin's screens against a fake host and a minimal DOM, for
// its tests.
import { afterEach } from "node:test";
import assert from "node:assert/strict";

import { pictureBy, sameTitle } from "../../../web/lib/el.js";
import * as asking from "../ui/asking.js";

/** `nodes` as children: nested lists flattened, nothing left out. */
const kept = (nodes) => nodes.flat(Infinity).filter((n) => n !== null && n !== undefined && n !== false && n !== "");

/** An element as far as the screens use one. */
export class FakeElement {
  constructor(tag = "screen", attrs = {}, children = []) {
    this.tag = tag;
    this.attrs = { ...attrs };
    this.disabled = !!attrs.disabled;
    this.value = attrs.value;
    this.parentElement = null;
    this.classList = { add: () => {} };
    this.adopt(kept([children]));
  }

  // As the DOM does: a null given is the text "null" (el() leaves it out).
  replaceChildren(...nodes) {
    this.adopt(nodes.map((c) => (c === null || c === undefined ? String(c) : c)));
  }

  adopt(nodes) {
    this.children = nodes;
    for (const c of this.children) if (typeof c !== "string") c.parentElement = this;
  }

  prepend(...nodes) { this.adopt([...nodes, ...this.children]); }

  contains(other) { return this.all().includes(other); }

  remove() {
    const p = this.parentElement;
    if (p) p.children = p.children.filter((c) => c !== this);
    this.parentElement = null;
  }

  setAttribute(k, v) { this.attrs[k] = v; }

  addEventListener() {}

  set textContent(value) { this.attrs.text = value; this.children = []; }

  get textContent() {
    return (this.attrs.text || "") + this.children.map((c) => (typeof c === "string" ? c : c.textContent)).join("");
  }

  /** Every element under this one, this one first. */
  all() { return [this, ...this.children.filter((c) => typeof c !== "string").flatMap((c) => c.all())]; }

  querySelectorAll(selector) {
    const tags = selector.split(",").map((s) => s.trim());
    return this.all().slice(1).filter((e) => tags.includes(e.tag));
  }

  /** The button reading `text` (a RegExp, or exactly), if any. */
  button(text) {
    return this.all().find((e) => e.tag === "button" && (text instanceof RegExp ? text.test(e.textContent) : e.textContent === text));
  }

  /** Clicks button `text`, and lets what it started settle. */
  async click(text) {
    const b = this.button(text);
    assert.ok(b, `a button ${text} in: ${this.textContent}`);
    await b.attrs.onclick({ currentTarget: b, target: b, stopPropagation() {} });
    await settled();
  }
}

export const settled = () => new Promise((r) => setTimeout(r, 0));

const screens = {};
const open = [];
afterEach(() => { for (const s of open.splice(0)) if (s.disconnectedCallback) s.disconnectedCallback(); });
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { define: (name, cls) => { screens[name] = cls; } };
globalThis.window = new EventTarget();
globalThis.document = { hidden: false, activeElement: null };
await import("../ui/requests.js");
await import("../ui/request.js");

/** A host answering `routes` (`"<METHOD> <path>"` → a function of the
 *  body, or a value); what was called kept in `calls`, toasts in `toasts`. */
export function fakeHost(routes, over = {}) {
  const calls = [];
  const toasts = [];
  const el = (tag, attrs, children) => new FakeElement(tag, attrs || {}, children || []);
  const host = {
    el,
    picture: pictureBy(el),
    sameTitle,
    module: async () => asking,
    call: async (method, path, { body } = {}) => {
      calls.push([method, path, body]);
      const route = routes[`${method} ${path}`];
      if (route === undefined) throw new Error(`no route ${method} ${path}`);
      return typeof route === "function" ? route(body) : route;
    },
    toast: (message, isError) => toasts.push([message, !!isError]),
    failed: (message, error, retry) => {
      console.error(`${message}:`, error);
      return el("div", { class: "notice" }, [`${message}: ${error.message}`, retry ? el("button", { text: "Retry", onclick: retry }) : null]);
    },
    readAll: async (reads, retry) => {
      const values = {};
      const down = [];
      for (const [name, [promise, fallback]] of Object.entries(reads)) {
        try { values[name] = await promise; } catch (e) { values[name] = fallback; down.push(`${name}: ${e.message}`); }
      }
      return { values, failed: down, notice: down.length ? host.failed(`Couldn't load ${down.join(", ")}`, new Error(down.join("; ")), retry) : null };
    },
    unanswered: () => null,
    mediaTypes: async () => [{ id: "movie", name: "Movies" }],
    navigate: () => {},
    prompt: async () => null,
    ...over,
  };
  return { host, calls, toasts };
}

/** Screen `name`, connected to `host` (with `context`) and settled. */
export async function shown(name, host, setup = () => {}) {
  asking.forget();
  const screen = new screens[name]();
  screen.palantarr = host;
  setup(screen);
  screen.isConnected = true;
  open.push(screen);
  await screen.connectedCallback();
  await settled();
  return screen;
}

/** console.error, quieted and kept, for the test. */
export function errors(t) {
  const told = [];
  t.mock.method(console, "error", (...args) => told.push(args.join(" ")));
  return told;
}
