// The builds CI waits for stay quick on its few cores: what runs for every
// binary, or compiles every module a test hosts, is held here.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const toml = readFileSync(new URL('../../../Cargo.toml', import.meta.url), 'utf8').replace(/\r/g, '');
const lock = readFileSync(new URL('../../../Cargo.lock', import.meta.url), 'utf8');
const section = (name) => toml.split(/^(?=\[)/m).find((s) => s.startsWith(`[${name}]`));

test('the many binaries are linked without optimizing each across crates', () => {
  assert.match(section('profile.release'), /^lto = false$/m);
});

test("the compiler of hosted plugins' modules is optimized in test builds", () => {
  for (const name of ['cranelift-codegen', 'cranelift-frontend', 'regalloc2', 'wasmparser', 'wasmtime-environ', 'wasmtime-internal-cranelift']) {
    assert.match(lock, new RegExp(`^name = "${name}"$`, 'm'), `${name} is still one of its crates`);
    assert.match(section(`profile.dev.package.${name}`) ?? '', /^opt-level = [23]$/m, name);
  }
});
