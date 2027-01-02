// The workspace's members as cargo's -p arguments, for what CI's checks
// compile (step.sh): those a plain build has (Cargo.toml's default-members),
// or a share of them, and those it leaves out. Read from cargo, so one added
// is compiled with them. One that can't be is named below with where it is,
// and said on each run. Only those of PALANTARR_CRATES (names, `all` or
// `none`) when it's set.
//
//   node .github/scripts/lib/members.mjs others | usual [<share>] | parts
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

/** Members the checks' machines can't compile, and what does. */
export const ELSEWHERE = {
  'palantarr-desktop': 'needs a webview toolkit: `ci.sh desktop` lints and tests it on this machine\'s system, and tests it on Linux in its build image',
  'palantarr-android': 'is Tauri\'s, built with the app: `./palantarr.sh android`',
};

/** The names of `metadata`'s (cargo metadata's) members that aren't default
 *  ones nor `elsewhere`. Throws on a name there that is no such member. */
export function others(metadata, elsewhere = ELSEWHERE) {
  const usual = new Set(metadata.workspace_default_members);
  const left = metadata.packages
    .filter((p) => metadata.workspace_members.includes(p.id) && !usual.has(p.id))
    .map((p) => p.name).sort();
  const gone = Object.keys(elsewhere).filter((name) => !left.includes(name));
  if (gone.length) throw new Error(`members.mjs names ${gone.join(', ')}, which a plain build has or the workspace hasn't`);
  return left.filter((name) => !(name in elsewhere));
}

/** How many machines the tests are shared between at most: the same number in
 *  ci.yml's Windows job. */
export const SHARES = 4;
// A file under tests/ is a program of its own to link, and starts servers.
const weight = (p) => 1 + p.targets.reduce((n, t) => n + (t.kind.includes('test') ? 2 : 1), 0);
const total = (packages) => packages.reduce((n, p) => n + weight(p), 0);

/** `packages`, shared out by weight between as few machines as keep each to
 *  its part of `all`. */
export function shares(packages, all = packages) {
  const count = Math.min(SHARES, packages.length, Math.ceil((total(packages) * SHARES) / total(all)));
  const out = Array.from({ length: count }, () => []);
  for (const p of [...packages].sort((a, b) => weight(b) - weight(a) || (a.name < b.name ? -1 : 1))) {
    out.reduce((least, s) => (total(s) < total(least) ? s : least)).push(p);
  }
  return out.map((s) => s.map((p) => p.name).sort());
}

/** The members a plain build has. */
export const usual = (said) => said.packages.filter((p) => said.workspace_default_members.includes(p.id));

/** Whether `name` is being checked, `chosen` as PALANTARR_CRATES has it. */
export const checked = (name, chosen = process.env.PALANTARR_CRATES || 'all') => chosen === 'all' || chosen.split(/\s+/).includes(name);

/** ci.sh's Rust jobs for the crates being checked. What compares files across
 *  the repository is always one. */
export function parts(said, chosen) {
  const mine = said.packages.filter((p) => said.workspace_members.includes(p.id) && !(p.name in ELSEWHERE) && checked(p.name, chosen));
  const hosted = mine.some((p) => p.targets.some((t) => t.kind.includes('cdylib')) || 'plugin-host' in p.features);
  const tests = shares(usual(said).filter((p) => checked(p.name, chosen)), usual(said));
  return [...(mine.length ? ['rust-lints'] : []), ...(hosted ? ['rust-hosted'] : []), ...tests.map((_, i) => `rust-tests-${i + 1}`), 'rust-plugins'];
}

export const metadata = () => JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { encoding: 'utf8', maxBuffer: 1 << 28 }));

function main(what, share) {
  const args = (names) => console.log(names.map((name) => `-p ${name}`).join(' '));
  const said = metadata();
  if (what === 'parts') console.log(JSON.stringify(parts(said)));
  else if (what === 'usual') {
    const mine = usual(said).filter((p) => checked(p.name));
    args(share ? shares(mine, usual(said))[share - 1] ?? [] : mine.map((p) => p.name).sort());
  } else if (what === 'others') {
    args(others(said).filter((name) => checked(name)));
    for (const [name, why] of Object.entries(ELSEWHERE)) console.error(`   not compiled here: ${name}, which ${why}`);
  } else throw new Error(`members.mjs: others, usual or parts, not ${what}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main(...process.argv.slice(2));
