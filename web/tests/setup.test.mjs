// The app's setup: finding a server by what someone typed, pasted or
// scanned (lib/setup-find.js), its steps (lib/setup-flow.js), the camera's
// refusals (lib/setup-scan.js), and large controls (lib/large.js).
// Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { largeChoice, chooseLarge, isLarge } from '../lib/large.js';
import { PROBLEMS, findServer, isPrivate, readAddress } from '../lib/setup-find.js';
import { changed, trustFor, withAuthority, withExactly } from '../lib/certificate.js';
import { afterServer, before, choice, first, keep, left, start } from '../lib/setup-flow.js';
import { cameraProblem } from '../lib/setup-scan.js';

/** A network where only `there` answers, recording what was asked. */
function network(there, { online = true } = {}) {
  const asked = [];
  return { asked, online: () => online, probe: async (url) => { asked.push(url); return { answer: there[url] || 'nothing' }; } };
}

test('setup_takes_an_address_without_a_scheme', async () => {
  const net = network({ 'https://palantarr.example.com': 'palantarr' });
  for (const typed of [
    'palantarr.example.com', ' palantarr.example.com/ ', 'https://palantarr.example.com/app.html#home', 'HTTPS://Palantarr.Example.com//',
    'palantarr. example .com', '<https://palantarr.example.com/>', 'It is at https://palantarr.example.com/ see you there',
    'http://palantarr.example.com',
  ]) {
    assert.deepEqual(await findServer(typed, net),
      { server: 'https://palantarr.example.com', profile: null, sure: true, plain: false }, typed);
  }
  assert.ok(net.asked.every((url) => url.startsWith('https://')), 'https answered: http is never asked');
  assert.equal((await findServer('palantarr.example.com:8443', network({ 'https://palantarr.example.com:8443': 'palantarr' }))).server,
    'https://palantarr.example.com:8443');
});

test('http is only for a private network, or after a yes', async () => {
  const at = { 'http://192.168.1.20:8080': 'palantarr', 'http://palantarr.example.com': 'palantarr' };
  const home = network(at);
  assert.deepEqual(await findServer('192.168.1.20:8080', home), { server: 'http://192.168.1.20:8080', profile: null, sure: true, plain: true });
  assert.deepEqual(home.asked, ['https://192.168.1.20:8080', 'http://192.168.1.20:8080'], 'https first');

  const away = network(at);
  assert.equal((await findServer('palantarr.example.com', away)).problem, 'maybe-plain');
  assert.equal((await findServer('http://palantarr.example.com', away)).problem, 'plain');
  assert.ok(away.asked.every((url) => url.startsWith('https://')), 'not asked over http without a yes');
  assert.equal((await findServer('palantarr.example.com', { ...away, plain: true })).server, 'http://palantarr.example.com');

  for (const host of ['10.0.0.4', '172.16.0.1', '172.31.9.9', '192.168.0.2', '127.0.0.1', '169.254.1.1', '[::1]', '[fd00::1]', '[fe80::1]', 'nas', 'nas.local', 'tv.lan', 'localhost', 'box.home.arpa']) {
    assert.ok(isPrivate(host), host);
  }
  for (const host of ['172.32.0.1', '11.0.0.1', '192.169.0.1', '[2001:db8::1]', 'example.com', 'local.example.com', '10.example.com']) {
    assert.ok(!isPrivate(host), host);
  }
});

test('a_wrong_address_says_what_to_do', async () => {
  const kind = async (typed, answer, options) => (await findServer(typed, { ...network({ 'https://pal.example.com': answer }), ...options })).problem;
  for (const nonsense of ['', '   ', 'ftp://pal.example.com', 'https://', 'http://:80', 'https://me:pass@pal.example.com', 'my palantarr server']) {
    assert.equal(await kind(nonsense), 'not-an-address', nonsense);
  }
  assert.equal(await kind('pal.example.com', 'other'), 'other');
  assert.equal(await kind('pal.example.com', 'certificate'), 'certificate');
  assert.equal(await kind('pal.example.com', 'unknown-name'), 'unknown-name');
  assert.equal(await kind('pal.example.com', 'no-tls'), 'plain');
  assert.equal(await kind('pal.example.com', 'nothing', { online: () => false }), 'offline');
  assert.equal(await kind('pal.example.com', 'something new'), 'nothing', 'an answer not known is still said');
  // On a private network http was asked too: what it said counts.
  assert.equal((await findServer('nas:8080', network({ 'http://nas:8080': 'other' }))).problem, 'other');
  assert.equal((await findServer('nas', network({ 'https://nas': 'certificate' }))).problem, 'certificate');
  assert.equal((await findServer('nas', network({}))).problem, 'nothing');

  for (const [name, p] of Object.entries(PROBLEMS)) {
    assert.ok(p.title && p.what('pal.example.com') && p.todo, `${name} says what it is and what to do`);
    assert.ok(!/undefined|TLS|SSL|HTTP|DNS|CORS/.test(p.title + p.what('pal.example.com') + p.todo), `${name} in plain words`);
  }
});

const ONE = { host: 'nas', name: 'nas', issuer: 'Home', expires: '2030-01-02T00:00:00Z', sha256: 'ab'.repeat(32) };

test('a certificate refused is shown, and a server whose own was trusted is never asked in the open instead', async () => {
  const asked = [];
  const probe = async (url, trust) => {
    asked.push([url, trust]);
    return url.startsWith('https') ? { answer: 'certificate', shown: ONE } : { answer: 'palantarr' };
  };
  const trust = withExactly({}, { ...ONE, sha256: 'cd'.repeat(32) });
  assert.deepEqual(await findServer('nas', { probe, online: () => true, trust }), { problem: 'certificate', host: 'nas', shown: ONE });
  assert.deepEqual(asked, [['https://nas', trust]]);
});

test('a certificate refused at home is said before going on without encryption, never passed over', async () => {
  const probe = async (url) => (url.startsWith('https') ? { answer: 'certificate', shown: ONE } : { answer: 'palantarr' });
  const net = { probe, online: () => true };
  assert.deepEqual(await findServer('nas', net), { problem: 'certificate', host: 'nas', shown: ONE, open: true });
  assert.equal((await findServer('nas', { ...net, plain: true })).server, 'http://nas', 'after a yes');
  assert.ok(!(await findServer('nas.example.com', net)).open, 'nor is it asked away from home');
});

test('what is trusted is kept by who showed it, and only for its server', () => {
  const login = { ...ONE, host: 'login.lan', sha256: 'ef'.repeat(32) };
  const both = withExactly(withExactly({}, ONE), login);
  assert.ok(!changed(both, ONE) && !changed({}, ONE));
  assert.ok(changed(both, { ...ONE, sha256: '12'.repeat(32) }), 'another than before');
  assert.ok(!changed(withExactly({}, ONE), login), 'its sign-in page is another, not a change');
  const renewed = withExactly(both, { ...ONE, sha256: '12'.repeat(32) });
  assert.deepEqual(Object.values(renewed.certificates), ['12'.repeat(32), login.sha256], 'the one before is trusted no more');
  assert.ok(!('unchecked' in withAuthority({ unchecked: true }, 'PEM')), 'checked again once there is something to check by');

  const device = { server: 'https://nas', trust: both };
  const state = { address: 'pal.example.com', trust: { unchecked: true } };
  assert.equal(trustFor('https://nas/invite/reading', state, device), both);
  assert.deepEqual(trustFor('pal.example.com', state, device), { unchecked: true });
  assert.deepEqual(trustFor('other.example.com', state, device), {});
  assert.deepEqual(trustFor('', { address: '' }, {}), {});
  assert.deepEqual(choice({ server: 'https://nas', trust: both }).trust, both);
  assert.ok(!('trust' in choice({ server: 'https://nas', trust: {} })));
});

test('a server that wants a login first is said to be unsure', async () => {
  const found = await findServer('pal.example.com', network({ 'https://pal.example.com': 'login' }));
  assert.deepEqual([found.server, found.sure], ['https://pal.example.com', false]);
});

test('a_scanned_invite_fills_in_the_server', async () => {
  const net = network({ 'https://pal.example.com': 'palantarr' });
  assert.deepEqual(await findServer('https://pal.example.com/invite/reading', net),
    { server: 'https://pal.example.com', profile: 'reading', sure: true, plain: false });
  for (const link of ['pal.example.com/invite/reading/', 'https://pal.example.com/#f/reading', 'https://pal.example.com/f/reading/', 'Join me: https://pal.example.com/invite/reading.']) {
    assert.equal((await findServer(link, net)).profile, 'reading', link);
  }
  for (const link of ['https://pal.example.com/invite/', 'https://pal.example.com/invite/no%20such', 'https://pal.example.com/other/reading']) {
    assert.equal(readAddress(link).profile, null, link);
  }
  assert.equal(readAddress(' https://pal.example.com /invite/reading ').profile, 'reading', 'pasted with a space in it');
  assert.equal(readAddress('WIFI:S:home;T:WPA;P:secret;;'), null, 'another kind of code');
});

const storage = () => {
  const kept = new Map();
  return { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v), removeItem: (k) => kept.delete(k) };
};
const everything = { offers: ['server', 'client', 'keep_copy'] };
const phone = { offers: ['client'] };

test('Back goes to the question before, and setup starts where there is one', () => {
  assert.equal(first(everything), 'welcome');
  assert.equal(first(phone), 'address', 'it can only connect: nothing to ask first');
  assert.equal(before('address', everything), 'welcome');
  assert.equal(before('address', phone), null);
  assert.equal(before('certificate', everything), 'address', 'from Advanced');
  assert.equal(before('certificate', everything, { problem: 'certificate' }), 'problem', 'from the one refused');
  assert.deepEqual(['scan', 'problem', 'server', 'sign-in', 'own-page', 'copy', 'serve'].map((s) => before(s, everything)),
    ['address', 'address', 'address', 'server', 'server', 'server', 'welcome']);
  assert.equal(afterServer(everything), 'sign-in');
  assert.equal(afterServer(phone), 'saving', 'no copy, no signing in here');
});

test('setup closed midway is taken up where it was', () => {
  const kept = storage();
  assert.equal(left(kept), null);
  const at = { ...start(), step: 'copy', server: 'https://pal.example.com', profile: 'reading' };
  keep(at, kept);
  assert.deepEqual(left(kept), at);
  keep({ ...at, step: 'saving' }, kept);
  assert.equal(left(kept).step, 'server', 'not saved unasked: agreed to again');
  keep({ ...at, serve: true, step: 'saving' }, kept);
  assert.equal(left(kept).step, 'serve');
  keep({ ...start(), step: 'scan' }, kept);
  assert.equal(left(kept).step, 'address', 'the camera is not turned on unasked');
  keep({ ...at, step: 'own-page' }, kept);
  assert.equal(left(kept).step, 'sign-in', 'asked again: it may take the app by now');
  keep({ ...start(), step: 'copy' }, kept);
  assert.equal(left(kept).step, 'address', 'no server yet to copy');
  keep(null, kept);
  assert.equal(left(kept), null);
  kept.setItem('palantarr.setup', 'not json');
  assert.equal(left(kept), null);
});

test('what is saved is what was answered', () => {
  assert.deepEqual(choice({ serve: true, server: 'https://pal.example.com' }), { mode: 'server' });
  assert.deepEqual(choice({ server: 'https://pal.example.com', copy: true, profile: 'reading' }),
    { mode: 'client', server: 'https://pal.example.com', keep_copy: true, profile: 'reading' });
  assert.deepEqual(choice({ server: 'https://pal.example.com' }), { mode: 'client', server: 'https://pal.example.com', keep_copy: false });
});

test('a camera that cannot be used says so, and to type instead', () => {
  const said = (name) => cameraProblem(Object.assign(new Error('why'), { name }));
  assert.match(said('NotAllowedError'), /isn't allowed.*settings.*type the address/);
  assert.match(said('NotFoundError'), /no camera.*Type the address/);
  assert.match(said('NotReadableError'), /Another app/);
  assert.match(said('SomethingElse'), /why.*Type the address/);
});

test('large controls are the user\'s choice, over what is suggested', () => {
  globalThis.localStorage = storage();
  globalThis.document = {
    documentElement: { classList: { toggle: () => {} } },
    defaultView: { getComputedStyle: () => ({ getPropertyValue: () => '1' }) },
  };
  assert.deepEqual([largeChoice(), isLarge(true), isLarge(false)], [null, true, false]);
  chooseLarge(false);
  assert.deepEqual([largeChoice(), isLarge(true)], ['off', false], 'a frontend in large type, too');
  chooseLarge(true);
  assert.equal(isLarge(false), true);
});

test("kept off the home network, it's said once, and not asked again over http", async () => {
  const asked = [];
  const probe = async (url) => { asked.push(url); return { answer: 'not-allowed' }; };
  const found = await findServer('http://192.168.1.20:8080', { probe, online: () => true });
  assert.deepEqual(found, { problem: 'not-allowed', host: '192.168.1.20:8080' });
  assert.deepEqual(asked, ['https://192.168.1.20:8080']);
});
