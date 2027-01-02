// "Get the app" (get/): the page offering a server's own app files, open
// without signing in. Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { arranged, fetched, unasked, fileUrl, listed, platformOf, sizeOf } from '../get/apps.js';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const app = (file, platform, arch) => ({ file, platform, arch, version: '1.2.0', size: 1000, sha256: 'a'.repeat(64) });
const APPS = [
  app('palantarr_1.2.0_x64.msi', 'windows', 'x86_64'),
  app('palantarr_1.2.0_x86_64.apk', 'android', 'x86_64'),
  app('palantarr_1.2.0_arm64.apk', 'android', 'arm64'),
  app('palantarr_1.2.0_x86_64.AppImage', 'linux', 'x86_64'),
];

const AGENTS = {
  android: ['Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36', 5],
  ios: ['Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 Safari/604.1', 5],
  linux: ['Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36', 0],
  windows: ['Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0', 10],
  macos: ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15', 0],
};

test('a device is told by its browser', () => {
  for (const [platform, [userAgent, maxTouchPoints]] of Object.entries(AGENTS)) {
    assert.equal(platformOf({ userAgent, maxTouchPoints }), platform);
  }
  assert.equal(platformOf({ userAgent: AGENTS.macos[0], maxTouchPoints: 5 }), 'ios', 'an iPad says it is a Mac');
  assert.equal(platformOf({ userAgent: 'Mozilla/5.0 (X11; CrOS x86_64 16000.0.0) Chrome/140.0' }), null);
  assert.equal(platformOf({}), null);
});

test('the_file_for_this_device_comes_first', () => {
  const [first, ...rest] = arranged(APPS, 'android');
  assert.deepEqual([first.platform, first.here], ['android', true]);
  assert.deepEqual(first.files.map((f) => f.arch), ['arm64', 'x86_64'], "a phone's before an emulator's");
  assert.deepEqual(rest.map((p) => [p.platform, p.here]), [['linux', false], ['windows', false], ['macos', false]]);
  assert.equal(arranged(APPS, null).some((p) => p.here), false, 'a device not known has no first');
  assert.deepEqual([arranged(APPS, 'ios')[0].platform, arranged(APPS, 'windows').length], ['ios', 4], 'iOS is said only on iOS');
});

test('a_platform_without_a_file_has_no_link', () => {
  const mac = arranged(APPS, 'macos')[0];
  assert.deepEqual([mac.files, mac.steps], [[], []]);
  assert.match(mac.missing.text, /no .*Mac.* here/i);
  assert.match(mac.missing.admin, /PALANTARR_CLIENT_MACOS_ENABLED=true.*clients\.macos/, 'whoever runs it is told what to set');
  for (const p of arranged([], 'linux')) {
    assert.deepEqual(p.files, []);
    assert.ok(p.missing, p.platform);
  }
  assert.ok(arranged(APPS, 'linux')[0].steps.length > 1);
  assert.equal(arranged(APPS, 'linux')[0].missing, null);
});

const kept = { file: 'palantarr_1.2.0_arm64.apk', arch: 'arm64', version: '1.2.0', size: 1000, sha256: 'b'.repeat(64) };
const phone = (client, files = []) => arranged(files, 'android', 'media.example.com', 'https:', fetched({ clients: [{ client: 'android', ...client }] }))[0];

test('an app the server fetched is offered as one put there is, which comes first', () => {
  const p = phone({ now: 'ready', kept });
  assert.deepEqual([p.files.map((f) => [fileUrl(f), f.sha256]), p.said, p.missing], [[['clients/android', kept.sha256]], null, null]);
  assert.ok(p.steps.length > 1);
  const own = phone({ now: 'failed', why: 'x', kept }, APPS);
  assert.deepEqual([own.files.map((f) => f.arch), own.said], [['arm64', 'x86_64'], null]);
  assert.ok(own.files.every((f) => !f.url));
});

test("while it's fetched the page says how far, and if it can't be, why", () => {
  const going = phone({ now: 'fetching', got: 12e6, of: 46e6, kept: null });
  assert.deepEqual([going.files, going.steps, going.missing], [[], [], null]);
  assert.match(going.said, /fetching it: 12 MB of 46 MB/);
  assert.match(phone({ now: 'failed', why: 'its source answered 404', kept: null }).said, /404.*Doctor/);
  assert.match(phone({ now: 'unreleased', kept: null }).said, /not a release/);
  const old = phone({ now: 'starting', kept });
  assert.ok(old.files.length === 1 && /1\.2\.0 is here meanwhile/.test(old.said));
  assert.deepEqual(Object.keys(fetched({ clients: [{ client: 'android', now: 'starting', kept }, { client: 'toaster', now: 'ready' }] })), ['android']);
  for (const bad of [null, {}, { clients: 'x' }, { clients: [{ client: 'android', now: 'dancing' }] }]) assert.throws(() => fetched(bad), /server/);
});

test('a listing can name only a file in its folder', () => {
  const bad = ['../secret.apk', 'a/b.apk', '/etc/passwd', '..apk', '.hidden.apk', 'https://evil.example/x.apk', 'x.html', 'x y.apk', '%2e%2e%2fx.apk', 'x.apk?y', ''];
  assert.deepEqual(listed({ files: bad.map((f) => app(f, 'android', 'arm64')) }), []);
  assert.deepEqual(listed({ files: [app('ok.apk', 'toaster', '')] }), [], 'nor a platform there is none of');
  assert.deepEqual(listed({ files: [{ ...app('ok.apk', 'android', ''), sha256: 'no' }] }), [], 'nor one with no checksum');
  assert.equal(listed({ files: APPS }).length, 4);
  for (const none of [null, {}, { files: 'x' }]) assert.throws(() => listed(none), /listing/);
  assert.equal(fileUrl({ file: 'palantarr_1.2.0_arm64.apk' }), 'files/palantarr_1.2.0_arm64.apk');
});

test('Chrome\'s two questions about a file over plain http are said, and why, only there', () => {
  const steps = (over) => arranged(APPS, 'android', 'media.example.com', over)[0].steps.join(' ');
  assert.match(steps('http:'), /Chrome asks twice.*isn't encrypted.*\bKeep\b.*\bDownload anyway\b/);
  assert.doesNotMatch(steps('https:'), /Keep|Download anyway|encrypted/);
  for (const p of arranged(APPS, 'android', 'media.example.com', 'http:').slice(1)) assert.doesNotMatch(p.steps.join(' '), /Chrome/, p.platform);
});

test('a size is as people say one', () => {
  assert.deepEqual([163518968, 38100000, 900, 5_000_000_000].map(sizeOf), ['164 MB', '38 MB', '1 kB', '5.0 GB']);
});

test('the page needs nothing from behind the login, and asks only for the listing', () => {
  const asked = [...read('get/index.html').matchAll(/(?:src|href)="([^"]+)"/g)].map((m) => m[1]);
  assert.ok(asked.length >= 2 && asked.every((u) => /^(\.\.\/invite\/|[a-z]+\.(js|css)$)/.test(u)), asked.join(' '));
  for (const name of ['get/get.js', 'get/apps.js']) {
    const imports = [...read(name).matchAll(/from '([^']+)'/g)].map((m) => m[1]);
    assert.ok(imports.every((u) => u === './apps.js' || u.startsWith('../invite/')), imports.join(' '));
    assert.doesNotMatch(read(name), /\/api\/|document\.cookie|localStorage/, name);
  }
  assert.deepEqual([...read('get/get.js').matchAll(/fetch\(([^,)]+)/g)].map((m) => m[1]), ['url']);
  assert.deepEqual([...read('get/get.js').matchAll(/told\(([A-Z]+)/g)].map((m) => m[1]), ['LISTING', 'FETCHED']);
});

test("the demo's files are said to be a sample, and are all it lists", () => {
  const files = listed(JSON.parse(read('get/demo.json')));
  assert.ok(files.some((f) => f.platform === 'android') && files.some((f) => f.platform === 'linux'));
  assert.ok(!files.some((f) => f.platform === 'macos'), 'one platform has none, to show how it looks');
});

test('where people are told to get the app, there is a way to it', () => {
  assert.match(read('invite/index.html'), /<a [^>]*href="\/get\/"/);
  assert.match(read('index.html'), /<a [^>]*href="get\/"/);
  assert.match(read('lib/menu.js'), /isDesktop\(\)/, 'the app itself has no link to get it');
});

test('a server that could not be asked is not one without the apps', () => {
  const shown = arranged(APPS, 'android', 'media.example.com', 'https:', unasked());
  assert.equal(shown[0].files.length, 2, 'a file put there is still offered');
  for (const p of shown.filter((p) => !p.files.length && p.platform !== 'ios')) assert.deepEqual([p.missing, /not known/.test(p.said)], [null, true], p.platform);
});
