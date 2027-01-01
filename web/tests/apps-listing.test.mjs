// The listing of a server's app files the web image writes as it starts
// (apps.sh). Run with `node --test web/tests/*.test.mjs`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { listed } from '../get/apps.js';

const script = fileURLToPath(new URL('../apps.sh', import.meta.url)).replaceAll('\\', '/');

/** What it lists of a folder holding `files` (name to contents), or of none,
 *  once it's done: its output stays open until then. */
function listing(files) {
  const dir = mkdtempSync(path.join(tmpdir(), 'palantarr-apps-'));
  try {
    mkdirSync(path.join(dir, 'apps'));
    for (const [name, text] of Object.entries(files || {})) writeFileSync(path.join(dir, 'apps', name), text);
    execFileSync('sh', [script, files ? 'apps' : 'nowhere', 'files.json'], { cwd: dir, stdio: 'pipe' });
    return JSON.parse(readFileSync(path.join(dir, 'files.json'), 'utf8'));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('each app file is listed with what its name says, its size and checksum', () => {
  const { files } = listing({
    'palantarr_1.2.0_arm64.apk': 'phone',
    'palantarr_1.2.0_amd64.AppImage': 'deck',
    'palantarr_1.2.0_x64-setup.exe': 'pc',
    'palantarr_1.2.0_aarch64.dmg': 'mac',
    'palantarr.msi': 'plain',
  });
  const by = Object.fromEntries(files.map((f) => [f.file, f]));
  assert.deepEqual(by['palantarr_1.2.0_arm64.apk'], {
    file: 'palantarr_1.2.0_arm64.apk', platform: 'android', arch: 'arm64', version: '1.2.0', size: 5,
    sha256: createHash('sha256').update('phone').digest('hex'),
  });
  assert.deepEqual(files.map((f) => [f.platform, f.arch, f.version]).sort(), [
    ['android', 'arm64', '1.2.0'], ['linux', 'x86_64', '1.2.0'], ['macos', 'arm64', '1.2.0'],
    ['windows', '', ''], ['windows', 'x86_64', '1.2.0'],
  ]);
  assert.equal(listed({ files }).length, 5, 'the page takes every one');
});

test('nothing else in the folder is listed, and no folder is no files', () => {
  assert.deepEqual(listing({ 'notes.txt': 'x', '.hidden.apk': 'x', 'a b.apk': 'x', 'empty.apk': '' }), { files: [] });
  assert.deepEqual(listing(null), { files: [] });
});

/** Runs it with a `sha256sum` of `lines`, on one file; `use` gets how to read
 *  the listing, a promise of the script's own end, one of its work's, and
 *  the folder. */
async function withChecksum(lines, use) {
  const dir = mkdtempSync(path.join(tmpdir(), 'palantarr-apps-'));
  try {
    for (const d of ['apps', 'bin']) mkdirSync(path.join(dir, d));
    writeFileSync(path.join(dir, 'apps', 'palantarr_1.2.0_arm64.apk'), 'phone');
    writeFileSync(path.join(dir, 'bin', 'sha256sum'), ['#!/bin/sh', ...lines, ''].join('\n'), { mode: 0o755 });
    // One listed before, by a container started again.
    writeFileSync(path.join(dir, 'files.json'), '{"files":[{"file":"old.apk"}]}');
    const run = spawn('sh', ['-c', 'PATH="$PWD/bin:$PATH" exec sh "$0" apps files.json', script], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'] });
    run.stdout.resume();
    run.stderr.resume();
    const [ended, done] = [once(run, 'exit'), once(run, 'close')];
    await use({ read: () => JSON.parse(readFileSync(path.join(dir, 'files.json'), 'utf8')), ended, done, dir });
    await done;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('the web app starts without waiting: until every file is checked the listing says so, then is there whole', async () => {
  const sum = 'a'.repeat(64);
  await withChecksum(['touch asked', 'n=0; while [ ! -e go ] && [ $n -lt 300 ]; do n=$((n + 1)); sleep 0.1; done', `echo "${sum}  -"`], async ({ read, ended, done, dir }) => {
    const [code] = await ended;
    assert.equal(code, 0);
    assert.equal(existsSync(path.join(dir, 'go')), false, 'it ended with a file still being checked');
    assert.deepEqual(read(), { files: [], checking: true }, "never an earlier start's, nor none");
    writeFileSync(path.join(dir, 'go'), '');
    await done;
    assert.deepEqual(read().files.map((f) => [f.file, f.sha256]), [['palantarr_1.2.0_arm64.apk', sum]]);
    assert.equal('checking' in read(), false);
  });
});

test("a file that can't be checked is said to have failed, not to be checked for good", async () => {
  await withChecksum(['exit 1'], async ({ read, done }) => {
    await done;
    assert.deepEqual(read(), { files: [], failed: true });
    assert.throws(() => listed(read()), /couldn't check/);
  });
});
