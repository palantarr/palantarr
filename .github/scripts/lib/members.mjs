// The workspace's members a plain build leaves out (Cargo.toml's
// default-members), as cargo's -p arguments: what else CI's checks compile
// (ci.sh, crap.sh). Read from cargo, so one added is compiled with them. One
// that can't be is named below with where it is, and said on each run.
//
//   node .github/scripts/lib/members.mjs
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const said = execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  console.log(others(JSON.parse(said)).map((name) => `-p ${name}`).join(' '));
  for (const [name, why] of Object.entries(ELSEWHERE)) console.error(`   not compiled here: ${name}, which ${why}`);
}
