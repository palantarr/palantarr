// What the Home html widget keeps of a widget's HTML: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('https://palantarr.example/');
const { allowedTag, cleanAttribute } = await import('../lib/sanitize.js');

test('only known-safe tags are kept', () => {
  for (const tag of ['p', 'a', 'img', 'strong', 'ul', 'li', 'table', 'td', 'h2', 'br']) assert.ok(allowedTag(tag), tag);
  for (const tag of ['script', 'iframe', 'svg', 'math', 'style', 'object', 'form', 'template', 'noscript', 'x-thing']) {
    assert.ok(!allowedTag(tag), tag);
  }
});

test('a script URL is refused however it is spelled', () => {
  // As the parser hands them over: entities already decoded.
  for (const href of ['javascript:alert(1)', 'java\tscript:alert(1)', 'java\nscript:alert(1)', ' JaVaScRiPt:alert(1)',
    'vbscript:x', 'data:text/html,<script>alert(1)</script>', 'blob:https://x/1']) {
    assert.equal(cleanAttribute('a', 'href', href), null, JSON.stringify(href));
  }
  assert.equal(cleanAttribute('img', 'src', 'java\tscript:alert(1)'), null);
});

test('web, mail and in-app links are kept', () => {
  assert.equal(cleanAttribute('a', 'href', 'https://example.org/x'), 'https://example.org/x');
  assert.equal(cleanAttribute('a', 'href', 'mailto:a@example.org'), 'mailto:a@example.org');
  assert.equal(cleanAttribute('a', 'href', '#library'), '#library');
  assert.equal(cleanAttribute('img', 'src', 'https://example.org/a.png'), 'https://example.org/a.png');
  assert.equal(cleanAttribute('img', 'src', 'mailto:a@example.org'), null);
});

test('handlers, styles and unknown attributes are dropped', () => {
  for (const name of ['onclick', 'onerror', 'style', 'srcdoc', 'formaction', 'class', 'id', 'data-x']) {
    assert.equal(cleanAttribute('img', name, 'x'), null, name);
  }
  assert.equal(cleanAttribute('img', 'alt', 'a cover'), 'a cover');
  assert.equal(cleanAttribute('td', 'colspan', '2'), '2');
});

// A URL without a scheme is the app's own: one the browser reads as another
// host's (`//evil.example`, or a backslash spelling of it) would open there
// in the app's own tab.
test("a link to another host is refused unless it says its scheme", () => {
  for (const href of ['//evil.example', ' //evil.example/x', '\\\\evil.example', '/\\evil.example', '\\/evil.example', '/\t/evil.example']) {
    assert.equal(cleanAttribute('a', 'href', href), null, JSON.stringify(href));
  }
  for (const href of ['/library', 'x.md', '../x.md', '?q=1']) assert.equal(cleanAttribute('a', 'href', href), href);
});

// An image loads with the login on the app's origin: none from the app's own
// routes but a plugin's image proxy (`/oauth2/sign_out` signs the user out).
test("an image loads from another site, or a plugin's image proxy: nothing else of the app's", () => {
  for (const src of ['/oauth2/sign_out', 'oauth2/sign_out', '../x.png', 'https://palantarr.example/oauth2/sign_out', '//art.example/a.png']) {
    assert.equal(cleanAttribute('img', 'src', src), null, src);
  }
  for (const src of ['https://art.example/a.png', '/api/v1/plugins/shelf/images/a.png']) assert.equal(cleanAttribute('img', 'src', src), src);
});

test("a doc's relative images are kept for the docs viewer to place, but none from the app's root", () => {
  assert.equal(cleanAttribute('img', 'src', 'shots/a.png', { relativeImages: true }), 'shots/a.png');
  for (const src of ['/oauth2/sign_out', '\\\\evil.example/a.png', '//evil.example/a.png']) {
    assert.equal(cleanAttribute('img', 'src', src, { relativeImages: true }), null, src);
  }
});
