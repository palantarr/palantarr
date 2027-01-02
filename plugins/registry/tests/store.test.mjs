// The store's screen over a stand-in host: what it says when it can't be
// shown. Run with `node --test plugins/registry/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";

class FakeElement {
  constructor(tag = "palantarr-store", attrs = {}, children = []) { Object.assign(this, { tag, attrs, children: [children].flat() }); }
  replaceChildren(...nodes) { this.children = nodes; }
  get textContent() { return (this.attrs.text || "") + this.children.map((c) => c?.textContent ?? "").join(""); }
}

let View;
globalThis.HTMLElement = FakeElement;
globalThis.customElements = { define: (_, cls) => { View = cls; } };
await import("../ui/store.js");

test("opened for a capability, it shows what offers that, or says that nothing listed does", async () => {
  const open = async (capability) => {
    const view = new View();
    view.palantarr = {
      params: { capability },
      el: (tag, attrs, children = []) => new FakeElement(tag, attrs, children),
      module: () => import("../ui/install.js"),
      call: async () => ({
        listings: [{ id: "a", name: "Asked", group: "x", offers: ["thing.lookup"] }, { id: "b", name: "Other", group: "x", offers: [] }],
        uses: [{ id: "x", label: "X" }],
        capabilities: { "thing.lookup": "Looks things up" },
      }),
    };
    view.card = (l) => new FakeElement("div", { text: l.name });
    await view.connectedCallback();
    return view.textContent;
  };
  const offered = await open("thing.lookup");
  assert.match(offered, /Asked/);
  assert.doesNotMatch(offered, /Other/);
  assert.match(await open("thing.send"), /No source lists a plugin offering thing\.send/);
});

test("a store whose own files can't be read says so with a Retry, and never stays blank", async () => {
  let away = true;
  let retry;
  const view = new View();
  view.render = () => view.replaceChildren(new FakeElement("div", { text: "The listings" }));
  view.palantarr = {
    el: (tag, attrs, children = []) => new FakeElement(tag, attrs, children),
    module: async () => { if (away) throw new Error("offline"); return import("../ui/install.js"); },
    call: async () => ({ listings: [] }),
    failed: (what, e, again) => { retry = again; return new FakeElement("div", { text: `${what}: ${e.message}` }); },
  };
  const opening = view.connectedCallback();
  assert.match(view.textContent, /Reading the registries/);
  await opening;
  assert.match(view.textContent, /Couldn't read the registries: offline/);
  away = false;
  await retry();
  assert.match(view.textContent, /The listings/);
});
