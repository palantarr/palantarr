// The Rust checks run side by side in CI, each part on a machine of its own:
// what one part needs of another's is never built there, and a part no job
// runs is a check nobody makes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { metadata, parts, SHARES } from '../lib/members.mjs';

const ci = readFileSync('.github/scripts/ci.sh', 'utf8');
const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');

const job = (name) => workflow.match(new RegExp(`^  ${name}:\\n[\\s\\S]*?(?=^  [\\w-]+:\\n|^  # )`, 'm'))[0];

test("CI's jobs run every part `check rust` does, and no other", () => {
  const whole = ci.match(/^rust\(\) \{([\s\S]*?)^\}/m)[1].match(/rust_\w+/g);
  const all = parts(metadata(), 'all');
  assert.deepEqual([...new Set(all.map((p) => p.replace(/-\d+$/, '').replace('-', '_')))].sort(), whole.sort());
  for (const p of all) {
    const [, name, share] = p.match(/^(.*?)(?:-(\d+))?$/);
    const run = `${name.replace('-', '_')}${share ? ' "\\$\\{job##\\*-\\}"' : ''}`;
    assert.match(ci, new RegExp(`^    ${name}${share ? '-\\[1-9\\]' : ''}\\) ${run} ;;`, 'm'), p);
  }
  assert.match(job('rust-parts'), /part: \$\{\{ fromJSON\(needs\.changes\.outputs\.parts\) \}\}/);
});

test('a part that failed fails what waits for them all, and the shares are scored together', () => {
  const rust = job('rust');
  assert.match(rust, /needs: \[.*\brust-parts\]\n    if: \$\{\{ !cancelled\(\) && /);
  assert.match(rust, /\[ "\$PARTS" = success \] \|\| \{ .*exit 1; \}/);
  assert.match(rust, /ci\.sh rust-scores/);
});

test("Windows' tests are shared between as many machines as there are shares", () => {
  const shares = JSON.parse(job('rust-windows').match(/share: (\[[^\]]+\])/)[1]);
  assert.deepEqual(shares, Array.from({ length: SHARES }, (_, i) => i + 1));
});
