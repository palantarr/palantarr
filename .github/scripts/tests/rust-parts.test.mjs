// The Rust checks run side by side in CI, each part on a machine of its own:
// what one part needs of another's is never built there, and a part no job
// runs is a check nobody makes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const ci = readFileSync('.github/scripts/ci.sh', 'utf8');
const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');

test("CI's jobs run every part `check rust` does, and no other", () => {
  const whole = ci.match(/^rust\(\) \{([\s\S]*?)^\}/m)[1].match(/rust_\w+/g);
  const parts = workflow.match(/^  rust:\n[\s\S]*?part: \[([^\]]+)\]/m)?.[1].split(',').map((p) => p.trim());
  assert.ok(parts.length > 1);
  assert.deepEqual(parts.map((p) => p.replace('-', '_')).sort(), whole.sort());
  for (const p of parts) assert.match(ci, new RegExp(`^    ${p}\\) ${p.replace('-', '_')} ;;`, 'm'));
});
