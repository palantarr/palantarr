// What the docs renderer makes of a doc's links and images: run with
// `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

globalThis.location = new URL('https://palantarr.example/');
const { renderMarkdown } = await import('../lib/markdown.js');

test('a script link is no link, however it is spelled', () => {
  for (const url of ['javascript:alert(1)', 'java\tscript:alert(1)', ' JaVaScRiPt:alert(1)',
    'vbscript:x', 'data:text/html,x']) {
    const html = renderMarkdown(`[click](${url})`);
    assert.ok(!html.includes('href'), `${JSON.stringify(url)}: ${html}`);
    assert.ok(html.includes('click'), html);
    assert.ok(!renderMarkdown(`![pic](${url})`).includes('src='), JSON.stringify(url));
  }
});

test('web, mail, in-page and relative links are kept', () => {
  for (const url of ['https://example.org/x', 'mailto:a@example.org', '#setup', 'plugins.md#a', '../admin/x.md']) {
    assert.ok(renderMarkdown(`[x](${url})`).includes(`href="${url}"`), url);
  }
  assert.ok(renderMarkdown('![p](shot.png)').includes('src="shot.png"'));
});

test("a doc's image never loads from the app's root, nor its link goes to another host unsaid", () => {
  for (const url of ['/oauth2/sign_out', '//evil.example/a.png']) assert.ok(!renderMarkdown(`![p](${url})`).includes('src='), url);
  assert.ok(!renderMarkdown('[x](//evil.example)').includes('href='));
});

test("a link inside an image's URL adds no attribute to it", () => {
  for (const md of [
    '![a](https://x/[b](https://y/ onerror=alert(1) z)',
    '[![a](https://x/ "t)](https://y/ style=color:red)',
    '[x](https://y/`" onclick=alert(1)`)',
  ]) {
    const html = renderMarkdown(md);
    // Every attribute is one the renderer wrote: src, alt or href, quoted.
    const tags = [...html.matchAll(/<(img|a)\s([^>]*)>/g)];
    for (const [, , attrs] of tags) {
      const rest = attrs.replace(/(src|alt|href)="[^"<>]*"/g, '').trim();
      assert.equal(rest, '', `${JSON.stringify(md)}: ${html}`);
    }
    assert.ok(!/onerror|onclick|style=/.test(html.replace(/="[^"]*"/g, '')), `${JSON.stringify(md)}: ${html}`);
  }
});

test('an image in a link is still a linked image', () => {
  assert.equal(renderMarkdown('[![logo](logo.svg)](https://example.org)'),
    '<p><a href="https://example.org"><img src="logo.svg" alt="logo"></a></p>');
});

test('every block the docs use, as the viewer draws it', () => {
  const md = [
    '# Title `x`', '', 'A *para*', 'goes **on**.', '', '---', '',
    '| A | B |', '|---|:-:|', '| 1 | `2` |', '',
    '> quoted', '> more', '',
    '- one', '  continued', '- two', '1. first', '2. second', '',
    '```js', '# not a heading', '```', '',
    '```sh unchecked: why not', 'run', '```', '',
    '<!-- tabs -->', '### Linux', 'run it', '#### Deeper', '```', '### in code', '```', '### Windows', 'or this', '<!-- /tabs -->',
    '<!-- tabs -->', 'unclosed',
  ].join('\n');
  assert.equal(renderMarkdown(md), [
    '<h1 id="title-x">Title <code>x</code></h1>',
    '<p>A <em>para</em> goes <strong>on</strong>.</p>',
    '<hr>',
    '<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td><code>2</code></td></tr></tbody></table>',
    '<blockquote>quoted more</blockquote>',
    '<ul><li>one continued</li><li>two</li></ul>',
    '<ol><li>first</li><li>second</li></ol>',
    '<pre><code class="lang-js"># not a heading</code></pre>',
    '<pre><code class="lang-sh">run</code></pre>',
    '<div class="docs-tabs"><div class="docs-tabs-bar" role="tablist">'
      + '<button type="button" class="docs-tab active" role="tab" aria-selected="true" data-tab="0">Linux</button>'
      + '<button type="button" class="docs-tab" role="tab" aria-selected="false" data-tab="1">Windows</button></div>'
      + '<div class="docs-tab-panel" role="tabpanel" data-tab="0"><p>run it</p>\n<h3 id="deeper">Deeper</h3>\n<pre><code>### in code</code></pre></div>'
      + '<div class="docs-tab-panel" role="tabpanel" data-tab="1" hidden><p>or this</p></div></div>',
    '<p>unclosed</p>',
  ].join('\n'));
});
