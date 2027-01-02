// A release's version is in more files than Cargo.toml: one left behind is
// found here in a second, not by what builds every plugin.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import '../lib/own-git.mjs';

const read = (path) => readFileSync(path, 'utf8');
const version = read('Cargo.toml').match(/^version = "(.+)"$/m)[1];

test("everything that carries palantarr's version has the one it has", () => {
  const held = {};
  for (const chart of ['palantarr', 'palantarr-plugin']) held[`deploy/helm/${chart}`] = read(`deploy/helm/${chart}/Chart.yaml`).match(/^version: (\S+)/m)[1];
  for (const plugin of JSON.parse(read('web/assets/demo/plugins.json'))) held[`the demo's ${plugin.id}`] = plugin.version;
  for (const path of execFileSync('git', ['ls-files', '*Cargo.toml'], { encoding: 'utf8' }).trim().split('\n')) {
    for (const [, name, at] of read(path).matchAll(/^(palantarr-[\w-]+) = \{ path = "[^"]+", version = "([^"]+)"/gm)) held[`${path}'s ${name}`] = at;
  }
  assert.ok(Object.keys(held).length > 50);
  assert.deepEqual(Object.entries(held).filter(([, at]) => at !== version), []);
});

test("the changelog's newest release is it, or what comes after", () => {
  const [newest] = read('CHANGELOG.md').match(/^## \d+\.\d+\.\d+/m);
  assert.equal(newest, `## ${version}`);
});
