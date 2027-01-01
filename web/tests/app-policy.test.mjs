// The app's own content security policy, as nginx and the desktop shell
// send it: run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

/** A policy of nginx's as it is with no address of its own for media. */
const unset = (policy) => policy.replaceAll(/\$media_(from|connect)/g, '');

const policies = () => {
  const nginx = readFileSync(new URL('../nginx.conf.template', import.meta.url), 'utf8');
  const found = [...nginx.matchAll(/add_header Content-Security-Policy "([^"]+)"/g)].map((m) => unset(m[1]));
  const tauri = JSON.parse(readFileSync(new URL('../../desktop/tauri.conf.json', import.meta.url), 'utf8'));
  return [...found, tauri.app.security.csp];
};

test('every page of the app runs only its own scripts and plugin modules', () => {
  const all = policies();
  assert.ok(all.length >= 3, all.join('\n'));
  for (const p of all) assert.ok(p.split(';').map((d) => d.trim()).some((d) => d === "script-src 'self' blob:" || d === "script-src 'self' blob: 'wasm-unsafe-eval'" || d.startsWith("script-src 'self' blob: 'sha256-") || d.startsWith("script-src 'self' blob: 'wasm-unsafe-eval' 'sha256-")), p);
});

// A framed screen's document has an opaque origin, so whatever it fetches
// goes without the login cookie (a cross-site request) and, behind a login,
// comes back as the login page: it fetches nothing, and runs its one inline
// script by that script's hash.
test("a framed screen's document fetches nothing and runs only its own script", async () => {
  const { createHash } = await import('node:crypto');
  const html = readFileSync(new URL('../frame.html', import.meta.url), 'utf8');
  assert.doesNotMatch(html, /\s(src|href)=/, 'frame.html loads nothing');
  const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
  assert.equal(scripts.length, 1, 'one inline script');
  const hash = `'sha256-${createHash('sha256').update(scripts[0]).digest('base64')}'`;
  const nginx = readFileSync(new URL('../nginx.conf.template', import.meta.url), 'utf8');
  const frame = nginx.slice(nginx.indexOf('/frame(-threads)?'));
  const csp = frame.match(/add_header Content-Security-Policy "([^"]+)"/)[1];
  const src = csp.split(';').map((d) => d.trim()).find((d) => d.startsWith('script-src '));
  assert.equal(src, `script-src 'self' blob: 'wasm-unsafe-eval' ${hash}`, csp);
});

// A framed screen can't take what it read elsewhere by sending its own frame
// there: frames show only the app's own documents.
test('every page of the app frames only its own documents', () => {
  for (const p of policies()) assert.ok(p.split(';').map((d) => d.trim()).includes("frame-src 'self'"), p);
});

// Everything else is the app's own by default: styles its own and inline (a
// plugin's sheet from a blob:), fonts its own, and images also from where
// an item's artwork is.
test('every page of the app loads nothing by default but its own', () => {
  for (const p of policies()) {
    const d = p.split(';').map((x) => x.trim());
    assert.ok(d.includes("default-src 'self'"), p);
    assert.ok(d.includes("style-src 'self' 'unsafe-inline' blob:"), p);
    assert.ok(d.includes("font-src 'self' data:"), p);
  }
});

// A web page reaches only https beyond its own origin (artwork, and the
// origins signed plugins declare): plain http is mixed content behind TLS.
// The desktop's own pages also reach its embedded server, and any server
// its user names, over plain http.
test("the web app's pages reach nothing over plain http", () => {
  const nginx = policies().slice(0, -1);
  assert.ok(nginx.length >= 2);
  for (const p of nginx) {
    const d = p.split(';').map((x) => x.trim());
    assert.ok(d.includes("img-src 'self' data: blob: https:"), p);
    assert.ok(!d.some((x) => /(^|\s)http:(\s|$)/.test(x)), p);
  }
});

// The app reaches its own origin and https; a framed screen's document also
// blob: and data: (a viewer's frame policy narrows that further).
const directive = (p, name) => p.split(';').map((x) => x.trim()).find((x) => x.startsWith(name + ' '));
test("the app's connect-src, and the frame document's", () => {
  const nginx = readFileSync(new URL('../nginx.conf.template', import.meta.url), 'utf8');
  const at = nginx.indexOf('/frame(-threads)?');
  const policy = (text) => unset(text.match(/add_header Content-Security-Policy "([^"]+)"/)[1]);
  assert.equal(directive(policy(nginx.slice(0, at)), 'connect-src'), "connect-src 'self' https:");
  assert.equal(directive(policy(nginx.slice(at)), 'connect-src'), "connect-src 'self' https: blob: data:");
});

// A viewer's subtitles and a converted film's picture are blob: addresses it
// makes: in a frame, or in the page.
test('a viewer plays what it makes, on every page and in the app', () => {
  for (const p of policies()) assert.match(directive(p, 'media-src') || '', /^media-src 'self' blob:/, p);
});

// A framed screen has no network, but a browser resolves the hosts its links
// and dns-prefetch hints name, so a hostname could carry data out: the
// frame's document turns that off before anything of the screen's is in it.
test("a framed screen's document resolves no hosts ahead", () => {
  const html = readFileSync(new URL('../frame.html', import.meta.url), 'utf8');
  const meta = html.indexOf('<meta http-equiv="x-dns-prefetch-control" content="off">');
  assert.ok(meta > 0 && meta < html.indexOf('<script>'), 'turned off in the head, before its script');
});

test("the app's window applies the inline styles its policy allows", () => {
  const { security } = JSON.parse(readFileSync(new URL('../../desktop/tauri.conf.json', import.meta.url), 'utf8')).app;
  assert.match(security.csp, /style-src [^;]*'unsafe-inline'/);
  // Tauri adds a nonce to each directive of a page it serves unless told
  // not to, and beside a nonce 'unsafe-inline' is ignored: a framed
  // screen's styles, written in from the shell, would all be refused.
  // Scripts' hashes stay Tauri's.
  assert.deepEqual(security.dangerousDisableAssetCspModification, ['style-src']);
});

// Threads are a header and nothing else: the frame's document is one, sent
// by one block, with the same policy at both its addresses.
test('a frame with threads differs from any other by one header', () => {
  const nginx = readFileSync(new URL('../nginx.conf.template', import.meta.url), 'utf8');
  assert.equal(nginx.match(/try_files \/frame\.html/g).length, 1, 'one block sends it');
  assert.match(nginx, /map \$request_uri \$frame_isolation \{\s+~\^\[\^\?\]\*\/frame-threads\\\.html\(\\\?\|\$\) "isolate-and-require-corp";\s+default "";\s+\}/);
  assert.equal(nginx.match(/\$frame_isolation/g).length, 2, 'set once, used once');
  assert.equal(nginx.match(/Document-Isolation-Policy/g).length, 1);
});

// Large media may come by an address of its own: each page of the app, and
// the framed viewers, may load it from there, and from nowhere else more.
test('every page may load media from the media address, as the deployment set it', () => {
  const nginx = readFileSync(new URL('../nginx.conf.template', import.meta.url), 'utf8');
  const found = [...nginx.matchAll(/add_header Content-Security-Policy "([^"]+)"/g)].map((m) => m[1]);
  for (const p of found) {
    assert.match(directive(p, 'media-src'), /^media-src 'self' blob:\$media_from$/, p);
    assert.match(directive(p, 'connect-src'), /\$media_connect$/, p);
    assert.equal(p.match(/\$/g).length, 2, 'nothing else is');
  }
});
