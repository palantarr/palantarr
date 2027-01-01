// The assistant plugin's Ask view: describe what you're after, in your own
// words; a language model suggests titles, and each is looked up in
// palantarr's own search, so what's shown is real, filtered by your
// policies, and carries the same row actions as Search (e.g. Request).
// Plugins suggest starter prompts in their manifests.
//
// Its route: #view?plugin=llm&id=ask.

// The host API's element helper (palantarr.el), set as a screen connects.
let el;

const STYLE = `
palantarr-ask .ask-form { display: flex; gap: 8px; margin-bottom: 10px; }
palantarr-ask .ask-form textarea { flex: 1; min-height: 44px; resize: vertical; font: inherit; }
palantarr-ask .ask-prompts { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 16px; }
palantarr-ask .ask-why { font-size: 12px; color: var(--fg-muted); margin: 2px 0 6px; }
palantarr-ask .ask-by { font-size: 11px; color: var(--fg-muted); margin-top: 14px; }
`;

// A model on the device, which Ask can run on instead of a server
// connection; its answer is grounded by the server like any other. Each is
// { label, ask(system, prompt, status) } -> the reply's text.

// The browser's own model (the Prompt API), where it has one.
async function builtInModel() {
  const LM = globalThis.LanguageModel;
  if (!LM || typeof LM.availability !== 'function') return null;
  try {
    if (await LM.availability() === 'unavailable') return null;
  } catch (e) {
    console.warn("This browser's own model can't be used:", e);
    return null;
  }
  return {
    label: "this browser's model",
    title: "Ask with this browser's own model: nothing leaves the device but the titles it suggests",
    async ask(system, prompt) {
      const session = await LM.create({ initialPrompts: [{ role: 'system', content: system }] });
      try { return await session.prompt(prompt); } finally { if (session.destroy) session.destroy(); }
    },
  };
}

// Otherwise the model the admin chose, downloaded once and run on the GPU
// (WebLLM, on WebGPU). In the app only: a framed screen can't keep it.
const engines = new Map(); // model -> Promise<engine>
async function downloadedModel(host) {
  if (typeof host.module !== 'function' || !navigator.gpu) return null;
  let model;
  try {
    if (!await navigator.gpu.requestAdapter()) return null;
    model = (await host.call('GET', 'device')).model;
  } catch (e) {
    console.warn("Whether a model can run in this browser can't be read:", e);
    return null;
  }
  if (!model) return null;
  return {
    label: model,
    title: `Ask with ${model}, run in this browser: it downloads once (it can be a gigabyte or more), then nothing leaves the device but the titles it suggests`,
    async ask(system, prompt, status) {
      if (!engines.has(model)) {
        engines.set(model, host.module('vendor/web-llm.js')
          .then((webllm) => webllm.CreateMLCEngine(model, { initProgressCallback: (p) => status(p.text) }))
          .catch((e) => { engines.delete(model); throw e; }));
      }
      const engine = await engines.get(model);
      status('Thinking…');
      const reply = await engine.chat.completions.create({
        messages: [{ role: 'system', content: system }, { role: 'user', content: prompt }],
        temperature: 0,
      });
      return reply.choices[0].message.content;
    },
  };
}

/** The first JSON object in a model's reply, or null. */
function firstJson(text) {
  const s = String(text || '');
  const start = s.indexOf('{');
  const end = s.lastIndexOf('}');
  if (start < 0 || end <= start) return null;
  try { return JSON.parse(s.slice(start, end + 1)); } catch { return null; } // told: by the server, which finds no titles in it
}

class AskView extends HTMLElement {
  async connectedCallback() {
    el = this.palantarr.el;
    const host = this.palantarr;
    this.host = host;
    const [{ values, notice }, device] = await Promise.all([
      host.readAll({ 'media types': [host.mediaTypes(), []], prompts: [host.call('GET', 'prompts'), []] }, () => this.connectedCallback()),
      builtInModel().then((m) => m || downloadedModel(host)),
    ]);
    const { 'media types': types, prompts } = values;
    this.device = device;
    this.onDevice = device ? el('input', { type: 'checkbox', 'aria-label': 'On this device' }) : null;
    this.types = types;
    this.typeOf = (id) => types.find((t) => t.id === id) || { id, name: id };

    this.input = el('textarea', { class: 'field-input', placeholder: 'A film where … · a cosy sci-fi novel under 300 pages · something like …', 'aria-label': 'What are you after?',
      onkeydown: (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); this.ask(); } } });
    this.only = el('select', { class: 'view-select', 'aria-label': 'Media type' }, [
      el('option', { value: '', text: 'Anything' }),
      ...types.map((t) => el('option', { value: t.id, text: t.name })),
    ]);
    const chips = (Array.isArray(prompts) ? prompts : []).map((p) => el('button', {
      class: 'chip', type: 'button', text: p.label,
      onclick: () => {
        this.input.value = p.prompt;
        if (p.media_type) this.only.value = p.media_type;
        this.input.focus();
        this.input.setSelectionRange(p.prompt.length, p.prompt.length);
      },
    }));
    this.out = el('div', {});
    this.replaceChildren(
      el('style', { text: STYLE }),
      ...[notice].filter(Boolean),
      el('div', { class: 'ask-form' }, [this.input, this.only,
        el('button', { class: 'btn btn-primary', type: 'button', text: 'Ask', onclick: () => { this.ask(); } }),
        el('button', { class: 'btn', type: 'button', text: 'Recommend', title: 'Ideas from what the library has (the box, if filled, says what you are in the mood for)', onclick: () => { this.ask(true); } }),
        this.onDevice ? el('label', { class: 'muted', title: device.title }, [this.onDevice, el('span', { text: ' On this device' })]) : null]),
      chips.length ? el('div', { class: 'ask-prompts' }, chips) : null,
      this.out,
    );
    this.input.focus();
  }

  // Ask (a description), or Recommend (from the library; the box is an
  // optional note on what they're in the mood for).
  async ask(recommend) {
    const question = this.input.value.trim();
    if (!question && !recommend) return;
    const status = el('div', { class: 'muted', text: 'Thinking…' });
    this.out.replaceChildren(status);
    // Asked again meanwhile: only the latest's answer is shown.
    const latest = () => this.out.contains(status);
    let found;
    try {
      const mediaType = this.only.value || undefined;
      if (recommend) {
        found = await this.host.call('POST', 'recommend', { body: { note: question || undefined, media_type: mediaType } });
      } else if (this.onDevice && this.onDevice.checked) {
        // The server's own prompt, on the device's model; the titles it
        // suggests are all that go back, to be found by palantarr's search.
        const p = await this.host.call('POST', 'search/prompt', { body: { question, media_type: mediaType } });
        const text = await this.device.ask(p.system, p.prompt, (s) => { status.textContent = s; });
        found = await this.host.call('POST', 'resolve', { body: { answer: firstJson(text), media_type: mediaType } });
        found.model = this.device.label;
      } else {
        found = await this.host.call('POST', 'ask', { body: { question, media_type: mediaType } });
      }
    } catch (e) {
      if (!latest()) return;
      this.out.replaceChildren(this.host.failed("Couldn't ask", e, () => this.ask(recommend)));
      return;
    }
    if (!latest()) return;
    const parts = [];
    const failed = this.host.unanswered(found.failures);
    if (failed) parts.push(failed);
    const suggestions = found.suggestions || [];
    if (!suggestions.length) parts.push(el('div', { class: 'empty-state' }, [el('h3', { text: 'No ideas' }), el('div', { text: 'Try describing it another way.' })]));
    for (const s of suggestions) {
      const rows = (s.results || []).map((r) => this.row(r));
      parts.push(el('div', { class: 'group-head' }, [el('span', { text: s.title }), el('span', { text: String(rows.length) })]));
      if (s.why) parts.push(el('div', { class: 'ask-why', text: s.why }));
      parts.push(rows.length ? el('div', { class: 'rows' }, rows) : el('div', { class: 'muted text-sm mb-10', text: 'Not found by any plugin here.' }));
    }
    parts.push(el('div', { class: 'ask-by', text: `Suggested by ${found.connection} (${found.model}); results from palantarr's search.` }));
    this.out.replaceChildren(...parts);
  }

  row(r) {
    const t = this.typeOf(r.media_type);
    const context = { plugin: r.plugin, media_type: r.media_type, item_id: r.id, title: r.title, image: r.image || undefined, in_library: !!r.in_library, external_ids: r.external_ids };
    return this.host.itemRow(r, {
      icon: t.icon,
      meta: t.name,
      open: (item) => this.host.showItem(item),
      action: this.host.slot ? this.host.slot('item.row_action', context) : null,
    });
  }
}

customElements.define('palantarr-ask', AskView);
