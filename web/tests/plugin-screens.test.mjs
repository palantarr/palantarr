// The plugins' screens (plugins/*/ui, crates/*/ui; vendored code aside)
// take what the app offers through the host API rather than keeping their
// own: its helpers.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, existsSync } from 'node:fs';

const repo = new URL('../../', import.meta.url);

/** Every plugin screen's source, as [path, text]. */
function screens() {
  return ['plugins', 'crates'].flatMap((top) => readdirSync(new URL(top + '/', repo))
    .map((name) => `${top}/${name}/ui/`)
    .filter((dir) => existsSync(new URL(dir, repo)))
    .flatMap((dir) => readdirSync(new URL(dir, repo)).filter((f) => f.endsWith('.js')).map((f) => dir + f)))
    .map((path) => [path, readFileSync(new URL(path, repo), 'utf8')]);
}

/** Each line of every screen matching `pattern`, as path:line. */
function matching(pattern) {
  return screens().flatMap(([path, text]) => text.split('\n')
    .map((line, i) => [`${path}:${i + 1}`, line])
    .filter(([, line]) => pattern.test(line))
    .map(([at]) => at));
}

test('no screen keeps its own copy of a host helper', () => {
  // typeColour, localDay, svgEl, permissionLabel and installLabel.
  assert.deepEqual(matching(/hsl\(\$\{|getTimezoneOffset|createElementNS|acts-with\\?\.|INSTALL_LABELS/), []);
});

test("no screen keeps its own copy of the viewer kit", () => {
  // viewerLoading, failed and readWithProgress.
  assert.deepEqual(matching(/class: ['"][^'"]*viewer-(loading|error)\b|\.getReader\(/), []);
});

test("a screen gives its progress as numbers, which the bar shows, not only in words", () => {
  assert.deepEqual(matching(/\.update\(`[^`]*\bbytes\(/), []);
});

// A screen running a vendored script that reads the window's storage, even
// told not to, may give it an in-memory stand-in (a frame's opaque origin
// makes reading the real one throw), on a line saying so. It keeps no state
// there: what's kept goes through the host API.
test("a screen keeps its state per user, through the host API's storage", () => {
  assert.deepEqual(matching({ test: (line) => /localStorage|sessionStorage/.test(line) && !line.includes('// stand-in, not storage') }), []);
});

test('a screen names classes, an inline style kept only for a computed value', () => {
  const constant = [
    /style: ['"`][^'"`$]*['"`]\s*[,})]/, // style: 'gap:8px'
    /style:\s*$/, // style:\n 'gap:8px'
    /style: [^'"`,]*\? ['"`]/, // style: wide ? 'text-align:right' : null
    /\.style\.\w+ = [^;]*['"][^'"$]+['"]/, // node.style.width = '80px'
  ];
  assert.deepEqual(matching({ test: (line) => constant.some((p) => p.test(line)) }), []);
});

test("a screen doesn't submit forms: a frame's sandbox blocks them, silently", () => {
  assert.deepEqual(matching(/onsubmit|type: 'submit'|\.submit\(|requestSubmit/), []);
});

const CLOSING = { '(': ')', '[': ']', '{': '}' };

/** Where the quote, template or bracket opening at `at` in `text` ends:
 *  the index just past it. */
function past(text, at) {
  const open = text[at];
  if (open === '"' || open === "'" || open === '`') {
    let i = at + 1;
    while (i < text.length && text[i] !== open) {
      if (text[i] === '\\') i += 2;
      else if (open === '`' && text.startsWith('${', i)) i = past(text, i + 1);
      else i += 1;
    }
    return i + 1;
  }
  let i = at + 1;
  while (i < text.length && text[i] !== CLOSING[open]) {
    i = '"\'`([{'.includes(text[i]) ? past(text, i) : i + 1;
  }
  return i + 1;
}

/** `text` in parts: each quote, template or bracketed run whole (`nested`
 *  true), and the plain text between them. */
function parts(text) {
  const out = [];
  let i = 0;
  while (i < text.length) {
    if ('"\'`([{'.includes(text[i])) {
      const end = past(text, i);
      out.push({ text: text.slice(i, end), nested: true });
      i = end;
    } else {
      const next = text.slice(i).search(/["'`([{]/);
      const end = next < 0 ? text.length : i + next;
      out.push({ text: text.slice(i, end), nested: false });
      i = end;
    }
  }
  return out;
}

/** `text` cut at its top-level commas, each piece trimmed. */
function commaSeparated(text) {
  const pieces = [''];
  for (const p of parts(text)) {
    if (p.nested) pieces[pieces.length - 1] += p.text;
    else {
      const [first, ...rest] = p.text.split(',');
      pieces[pieces.length - 1] += first;
      pieces.push(...rest);
    }
  }
  return pieces.map((s) => s.trim()).filter(Boolean);
}

/** What's wrong with one `host.call(method, path, options)`'s arguments:
 *  a query written into the path, or options other than `{ query, body }`
 *  (an object literal, or a choice between two). */
function callProblems([, path = '', options]) {
  const problems = [];
  const literals = parts(path).filter((p) => /^["'`]/.test(p.text)).map((p) => p.text.replace(/\$\{[^}]*\}/g, ''));
  if (literals.some((s) => s.includes('?'))) problems.push('a query in the path, not in { query }');
  if (options === undefined) return problems;
  const pieces = parts(options);
  const shape = pieces.map((p) => (p.text.startsWith('{') ? 'O' : p.text)).join('').replace(/\s+/g, ' ').trim();
  if (!/^(O|[^{}]* \? O : O)$/.test(shape)) problems.push(`options not an object literal: ${options}`);
  for (const o of pieces.filter((p) => p.text.startsWith('{'))) {
    for (const entry of commaSeparated(o.text.slice(1, -1))) {
      const key = entry.match(/^["']?([\w$]+)["']?\s*(?::|$)/);
      if (!key || !['query', 'body'].includes(key[1])) problems.push(`option ${entry.split(':')[0]}, not query or body`);
    }
  }
  return problems;
}

test('a screen calls its backend as host.call(method, path, { query, body })', () => {
  const found = screens().flatMap(([path, text]) => [...text.matchAll(/\bhost\.call\(/g)].flatMap((m) => {
    const open = m.index + m[0].length - 1;
    const line = text.slice(0, open).split('\n').length;
    const args = commaSeparated(text.slice(open + 1, past(text, open) - 1));
    return callProblems(args).map((p) => `${path}:${line}: ${p}`);
  }));
  assert.deepEqual(found, []);
});

test("a screen asks and downloads through the host: a frame's sandbox has no dialogs or downloads", () => {
  // confirm(, prompt(, alert( (bare or window.'s), and a download link.
  assert.deepEqual(matching(/(^|[^\w.$])(confirm|prompt|alert)\s*\(|\bwindow\.(confirm|prompt|alert)\b|\bdownload:|\.download\s*=/), []);
});

test("a screen says it couldn't load through the host's failed(), or a toast for a background action", () => {
  // The library's readFailed() wraps it, for its notices beside the page.
  assert.deepEqual(matching({ test: (line) => /Couldn't load|Could not load/.test(line) && !/\b(failed|readFailed|toast)\(/.test(line) }), []);
});

// --- Screens driven against a fake host and document ---

/** An element as far as el() and a screen use one. */
class FakeNode {
  constructor(tag) {
    Object.assign(this, { tag, attributes: {}, listeners: {}, children: [], className: '', dataset: {}, text: '' });
  }
  get textContent() { return this.text + this.children.map((c) => (typeof c === 'string' ? c : c.textContent)).join(''); }
  set textContent(v) { this.text = String(v); this.children = []; }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  removeAttribute(k) { delete this.attributes[k]; }
  addEventListener(k, f) { this.listeners[k] = f; }
  append(...c) { this.children.push(...c); }
  prepend(...c) { this.children.unshift(...c); }
  replaceChildren(...c) { this.children = c; }
  /** Every element under this one, this one first. */
  all() { return [this, ...this.children.filter((c) => typeof c !== 'string').flatMap((c) => c.all())]; }
}

const defined = new Map();
globalThis.document = { createElement: (tag) => new FakeNode(tag), head: { append() {}, querySelector: () => null } };
globalThis.HTMLElement = FakeNode;
globalThis.customElements = { define: (name, cls) => defined.set(name, cls), get: (name) => defined.get(name) };
const { HOST_HELPERS } = await import('../lib/el.js');

const settle = () => new Promise((r) => setTimeout(r, 0));

for (const [file, name] of [
  ['plugins/inbox/ui/inbox.js', 'palantarr-inbox'],
  ['plugins/notifications/ui/notifications.js', 'palantarr-notifications'],
  ['plugins/notifications/ui/preferences.js', 'palantarr-notification-preferences'],
]) {
  test(`${name}: a load that fails is logged and offers a Retry that loads again`, async (t) => {
    const logged = [];
    t.mock.method(console, 'error', (...a) => logged.push(a));
    await import(new URL(file, repo));
    let calls = 0;
    const view = new (defined.get(name))();
    view.palantarr = { ...HOST_HELPERS, call: async () => { calls += 1; throw new Error('HTTP 503'); }, toast() {} };
    await view.connectedCallback();
    await settle();
    assert.equal(calls, 1);
    assert.match(view.textContent, /Couldn't load .*: HTTP 503/);
    assert.equal(logged.length, 1);

    view.all().find((n) => n.tag === 'button' && n.textContent === 'Retry').listeners.click();
    await settle();
    assert.equal(calls, 2);
    assert.match(view.textContent, /Retry/);
  });
}
