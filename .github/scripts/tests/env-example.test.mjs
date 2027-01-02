// .env.example: every setting Compose takes, each commented out unless it
// can't start without it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

const read = (path) => readFileSync(path, 'utf8').replace(/\r/g, '');
const example = read('.env.example');
const files = readdirSync('.').filter((f) => /^compose.*\.yaml$/.test(f));
const taken = (file, as) => [...read(file).replace(/^\s*#.*$/gm, '').matchAll(as)].map((m) => m[1]);

test('.env.example has every setting Compose takes', () => {
  const named = new Set([...example.matchAll(/^(?:# )?([A-Z][A-Z0-9_]*)=/gm)].map((m) => m[1]));
  const left = files.flatMap((f) => taken(f, /\$\{([A-Z][A-Z0-9_]*)/g).filter((name) => !named.has(name)).map((name) => `${name} (${f})`));
  assert.ok(files.length > 3 && named.size > 200);
  assert.deepEqual([...new Set(left)], []);
});

test('only what compose.yaml needs is set in it', () => {
  const set = [...example.matchAll(/^([A-Z][A-Z0-9_]*)=/gm)].map((m) => m[1]);
  assert.deepEqual(set, [...new Set(taken('compose.yaml', /\$\{([A-Z][A-Z0-9_]*):?\?/g))]);
});
