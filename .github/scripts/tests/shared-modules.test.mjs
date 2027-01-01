// A module a package takes from another's folder (`#[path]`) compiles with
// that package's own dependencies: each crate it uses has to be among them.
// A test for Linux alone says so only there, late in the checks.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, posix } from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO = fileURLToPath(new URL('../../../', import.meta.url));
const git = (...args) => execFileSync('git', args, { cwd: REPO, encoding: 'utf8' }).split(/\r?\n/).filter(Boolean);
const read = (file) => readFileSync(REPO + file, 'utf8').replace(/\r/g, '');
const packageOf = (file) => { let at = dirname(file); while (!existsSync(`${REPO}${at}/Cargo.toml`)) at = dirname(at); return at; };
const declared = (toml, section) => toml.split(/^\[/m).filter((s) => section.test(s))
  .flatMap((s) => [...s.matchAll(/^([\w-]+)(?:\.| *=)/gm)].map(([, n]) => n));

test('a module shared with another package uses only what that package declares', () => {
  const known = declared(read('Cargo.toml'), /^workspace\.dependencies\]/);
  assert.ok(known.includes('palantarr-sdk') && known.includes('tokio'), 'the workspace names its dependencies');
  const wrong = [];
  let shared = 0;
  for (const file of git('ls-files', '*.rs')) {
    if (!existsSync(REPO + file)) continue;
    for (const [, to] of read(file).matchAll(/^#\[path = "(\.\.\/[^"]+\.rs)"\]/gm)) {
      const at = posix.join(posix.dirname(file), to);
      const user = packageOf(file);
      if (packageOf(at) === user) continue;
      shared += 1;
      const has = declared(read(`${user}/Cargo.toml`), /^(?:target\..*\.)?(?:dev-)?dependencies\]/);
      const modules = at.endsWith('/mod.rs') ? git('ls-files', `${posix.dirname(at)}/*.rs`) : [at];
      for (const module of modules) {
        // Without comments, and without what's imported from within a crate.
        const code = read(module).replace(/^\s*\/\/.*$/gm, '').replace(/^(\s*(?:pub )?use \w[\w:]*::)\{[^;]*;/gm, '$1_;');
        for (const crate of known) {
          if (has.includes(crate)) continue;
          if (new RegExp(`(?<![\\w:])${crate.replaceAll('-', '_')}::`).test(code)) wrong.push(`${file}: ${module} uses ${crate}, which ${user} doesn't declare`);
        }
      }
    }
  }
  assert.ok(shared, 'no module is shared');
  assert.deepEqual([...new Set(wrong)], []);
});
