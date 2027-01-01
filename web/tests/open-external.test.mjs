// Links opened outside the app: web links only, whoever gave them. Run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { openExternal, webLink } from '../lib/api.js';

test('a web link is one, as the browser reads it', () => {
  assert.equal(webLink('https://example.com/a?b=1'), 'https://example.com/a?b=1');
  assert.equal(webLink(' HTTP://example.com '), 'HTTP://example.com');
  for (const bad of ['javascript:alert(1)', 'java\tscript:alert(1)', ' JAVASCRIPT:alert(1)', 'data:text/html,x',
    'file:///etc/passwd', '//example.com', '#home', 'not a url', '', null, undefined, 42]) {
    assert.equal(webLink(bad), null, String(bad));
  }
});

test('openExternal opens a web link, and nothing else', () => {
  const opened = [];
  globalThis.window = { open: (url, target, features) => opened.push([url, target, features]) };
  openExternal('javascript:alert(1)');
  openExternal('data:text/html,<script>alert(1)</script>');
  openExternal('https://example.com/');
  assert.deepEqual(opened, [['https://example.com/', '_blank', 'noopener']]);
});
