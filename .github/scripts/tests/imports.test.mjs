// Every module in the repository imports files that are there, and names they
// export: a scenario nobody has run since a file moved would fail only then.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO = fileURLToPath(new URL('../../../', import.meta.url));
const FROM = /^(?:import|export)\s+(?:([\w*\s{},$]+?)\s+from\s+)?['"](\.{1,2}\/[^'"]+)['"]/gm;

const names = (clause) => (clause?.match(/\{([^}]*)\}/)?.[1] ?? '').split(',').map((n) => n.trim().split(/\s+as\s+/)[0]).filter(Boolean);
const exported = (source, name) => /^export \*(?! as )/m.test(source)
  || new RegExp(`^export\\s+(?:default\\s+)?(?:async\\s+)?(?:const|let|var|function\\*?|class)\\s+${name.replace('$', '\\$')}\\b`, 'm').test(source)
  || [...source.matchAll(/^export\s+(?:const|let|var)\s+([^;]*)/gm)].some(([, list]) => new RegExp(`(?:^|[,{:]\\s*)${name.replace('$', '\\$')}\\s*(?:[=,}]|$)`).test(list))
  || [...source.matchAll(/^export\s*\{([^}]*)\}/gm)].some(([, list]) => list.split(',').some((n) => n.trim().split(/\s+as\s+/).pop() === name));

test('a module imports only files that are there, and what they export', () => {
  const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '*.mjs', '*.js'], { cwd: REPO, encoding: 'utf8' })
    .split(/\r?\n/).filter((f) => f && !/\.min\.|\/vendor\//.test(f) && existsSync(resolve(REPO, f)));
  assert.ok(files.length > 100, `${files.length} modules`);
  const wrong = [];
  for (const file of files) {
    for (const [, clause, to] of readFileSync(resolve(REPO, file), 'utf8').matchAll(FROM)) {
      const at = resolve(REPO, dirname(file), to.split('?')[0]);
      if (!existsSync(at) || !statSync(at).isFile()) { wrong.push(`${file}: no ${to}`); continue; }
      if (!/\.m?js$/.test(at)) continue;
      const source = readFileSync(at, 'utf8');
      for (const name of names(clause)) if (name !== 'default' && !exported(source, name)) wrong.push(`${file}: ${to} has no ${name}`);
    }
  }
  assert.deepEqual(wrong, []);
});
