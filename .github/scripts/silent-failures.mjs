// A failure is shown or logged, never swallowed (CLAUDE.md, principle 12).
//
// In the web app and every plugin's screens, none of these:
//   - a catch (a block's, or a promise's) that neither tells anyone nor
//     passes the error on: empty, or answering a default;
//   - a fetch whose answer's status isn't looked at;
//   - "Loading…" put up where nothing says what to show when that fails.
// A web address or a percent-encoded name that isn't one is an answer, not a
// failure.
//
// In Rust, a failed file, network or store call dropped with nothing said:
// `let _ =`, `.ok()`, `.unwrap_or_default()`, `.unwrap_or(..)`,
// `.unwrap_or_else(|_| ..)`, an `if let Ok(..)` with no `else`. Clippy has
// lints for the first two alone, which also take each channel whose other
// end is gone.
//
// A file of our own that nobody knows of (temporary, half written, left from
// before) goes by `palantarr_sdk::disk::discard`, or `discard_folder`: it logs
// one that stays. Not a file whose staying loses or tells anyone anything.
//
// One that's right to pass over says why where it does, or on the line above:
//   // told: a body that isn't JSON says its status below
//
// Those there were when this began are in .github/silent-failures.json, which
// only shrinks: one not in it fails, and so does one of its that's gone.
//
//   node .github/scripts/silent-failures.mjs [--list | --update]
//
// `--list` says where the baseline's are; `--update` writes it, for what was
// fixed, never to take a new one in. Run from the repository root (CI does).
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { around, closes, code, opens, pieces } from './lib/source.mjs';

export const BASELINE = '.github/silent-failures.json';

const REASON = /\btold: \S/;

/** The finding at `from`..`to` unless a comment there, or on the line above,
 *  says why it's passed over. */
function unless(src, from, to, said) {
  const [first, last] = [src.line(from), src.line(to)];
  for (let l = first - 1; l <= last; l++) if (REASON.test(src.comments[l] ?? '')) return [];
  return [{ line: first, said, text: src.raw.slice(from, to).replace(/\s+/g, ' ').trim() }];
}

// --- The web app and the screens ---

// What tells: the console, a toast or notice, or an element saying it.
const TELLS = /\bthrow\b|\bconsole\.(error|warn)\(|\b(toast|failed|failure|notify|notice|readFailed|partFailed|reject|fail)\w*\(/i;
// Naming the error only to tell which it is passes nothing on.
const ONLY_ASKED = (e) => new RegExp(`\\b${e}\\??\\.(name|status|code)\\b|\\b${e}\\s+instanceof\\s+\\w+|\\b${e}\\s*[!=]==?`, 'g');

// A try of nothing but these asks whether a text is one.
const PARSES = /\bnew URL\(|\bdecodeURI(Component)?\b/;

function tells(params, body) {
  if (TELLS.test(body)) return true;
  const names = params.match(/[A-Za-z_$][\w$]*/g) ?? [];
  return names.some((e) => new RegExp(`(?<![\\w$.])${e.replace(/\$/g, '\\$')}(?![\\w$])`).test(body.replace(ONLY_ASKED(e), '')));
}

/** A function written at `from`..`to` of `text`: its parameters and body, or
 *  null when it's a name. */
function written(text, from, to) {
  const own = text.slice(from, to);
  const arrow = /^\s*(?:async\s+)?(\((?:[^()]|\([^()]*\))*\)|[\w$]+)\s*=>/.exec(own);
  const fn = arrow ?? /^\s*(?:async\s+)?function\b[^(]*(\([^)]*\))/.exec(own);
  return fn && { params: fn[1], body: own.slice(fn[0].length) };
}

/** The function around `at`: its whole text, from its body's brace; the
 *  file's when there's none. */
function functionAround(text, at) {
  for (let open = around(text, at); open >= 0; open = around(text, open)) {
    const before = text.slice(Math.max(0, open - 200), open);
    const block = /\b(if|for|while|switch|catch|with)\s*$/.test(before.replace(/\s+$/, '').endsWith(')') ? text.slice(0, opens(text, text.lastIndexOf(')', open))) : '');
    if (!block && /(\)|=>)\s*$/.test(before)) return text.slice(open, closes(text, open));
  }
  return text;
}

/** What `text`, a script's, does with a failure nobody then hears of. */
export function inScript(text) {
  const src = code(text, 'js');
  const c = src.text;
  const found = [];
  const add = (from, to, said) => found.push(...unless(src, from, to, said));
  for (const m of c.matchAll(/(?<![.\w$])catch\s*(\([^)]*\))?\s*\{/g)) {
    const open = m.index + m[0].length - 1;
    const end = closes(c, open);
    const tried = c.slice(opens(c, c.lastIndexOf('}', m.index)), m.index);
    if (PARSES.test(tried) && !/\bawait\b/.test(tried)) continue;
    if (!tells(m[1] ?? '', c.slice(open, end))) add(m.index, end - 1, 'a catch that neither shows nor logs the failure');
  }
  for (const m of c.matchAll(/\.(catch|then)\s*\(/g)) {
    const open = m.index + m[0].length - 1;
    const end = closes(c, open);
    const args = pieces(c.slice(open + 1, end - 1)).map(([a, b]) => [open + 1 + a, open + 1 + b]);
    const handler = m[1] === 'catch' ? args[0] : args[1];
    const fn = handler && written(c, ...handler);
    if (fn && !tells(fn.params, fn.body)) add(m.index, end - 1, `a .${m[1]}() that neither shows nor logs the failure`);
  }
  for (const m of c.matchAll(/(?<![.\w$])(?:(?:window|globalThis|self)\.)?fetch\(/g)) {
    if (/\b(function|async)\s*$/.test(c.slice(0, m.index)) || /^\s*\{/.test(c.slice(closes(c, m.index + m[0].length - 1)))) continue;
    if (!/\.(ok|status)\b/.test(functionAround(c, m.index))) add(m.index, closes(c, m.index + m[0].length - 1), "a fetch whose answer's status isn't looked at");
  }
  // Within a string, so looked for in the text and placed by the code.
  for (const m of text.matchAll(/(['"`>])Loading(?:…|\.\.\.)/g)) {
    if (src.comments[src.line(m.index)]?.includes('Loading')) continue;
    if (!/\bcatch\b|\b(readAll|readOr|failed|readFailed|partFailed)\(|\berror\b/.test(functionAround(c, m.index))) add(m.index, m.index + m[0].length, '"Loading…" with nothing to show when it fails');
  }
  return found.sort((a, b) => a.line - b.line);
}

// --- Rust ---

// A call that goes to a disk, a network, the store or another process.
const REACHES = /\.await\b|\bfs::|\bFile::|\bOpenOptions\b|\bCommand::|\bsqlx::|\bread_to_(string|end)\(|\bread_dir\(|\bmetadata\(|\bsync_all\(|\.store\(\)/;
// It's said (a plugin's store writes by the SDK), or its other end is gone (a channel's, a task's), or how long
// it took is all that's asked.
const SAID = /\binspect_err\(|\btracing::|\b(warn|error|info|debug)!|\.report\(|\bExpect::/;
const CHANNEL = /\.(send|try_send|blocking_send|wait_for|changed|acquire_owned|acquire|join)\([^;]*$|^\s*\w+\.await\s*$/;
// Work on a thread of its own fails only by panicking, which is logged.
const OWN_THREAD = /^\s*(\w+::)*(spawn_blocking|blocking|off_runtime)\(/;

// Waiting for a lock never fails: only what's then done with it may.
const LOCKED = /\.lock\(\)\s*\.await\b/g;

/** Where the expression a method at `at` (its dot) is called on begins. */
function begins(text, at) {
  let i = at - 1;
  for (; i >= 0; i--) {
    if (text[i] in { ')': 1, ']': 1, '}': 1 }) i = opens(text, i);
    else if (/[;,{(=[|]/.test(text[i]) || (/\s/.test(text[i]) && /\b(return|match|if|in|else|move|let)$/.test(text.slice(Math.max(0, i - 8), i)))) return i + 1;
  }
  return 0;
}

/** What `text`, a Rust file's, drops of a failed call with nothing said, its
 *  tests aside: each with its own text, which is what the baseline knows it by. */
export function inRust(text) {
  const src = code(text, 'rs');
  let c = src.text;
  for (const m of [...c.matchAll(/#\[cfg\((?:test|all\(test[^\]]*)\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([a-z]+\))?\s+)?(?:async\s+)?(?:mod|fn|impl)\b[^{;]*\{/g)]) {
    const end = closes(c, m.index + m[0].length - 1);
    c = c.slice(0, m.index) + c.slice(m.index, end).replace(/[^\n]/g, ' ') + c.slice(end);
  }
  const found = [];
  const add = (from, to, said) => {
    const at = from + /^\s*/.exec(c.slice(from))[0].length;
    found.push(...unless(src, at, to, said));
  };
  const dropped = (what) => REACHES.test(what.replace(LOCKED, '.lock()')) && !SAID.test(what) && !CHANNEL.test(what) && !OWN_THREAD.test(what);
  for (const m of c.matchAll(/\blet _ = /g)) {
    let end = m.index + m[0].length;
    while (end < c.length && c[end] !== ';') end = c[end] in { '(': 1, '[': 1, '{': 1 } ? closes(c, end) : end + 1;
    const what = c.slice(m.index + m[0].length, end);
    if (!/\?\s*$/.test(what) && dropped(what)) add(m.index, end, 'a failed call dropped by `let _ =`');
  }
  for (const m of c.matchAll(/\.(ok\(\)|unwrap_or_default\(\)|unwrap_or\(|unwrap_or_else\(\|_\w*\|)/g)) {
    const from = begins(c, m.index);
    const before = c.slice(from, m.index);
    // An answer already taken apart (`?`, an earlier `.ok()`) has no error left.
    const last = Math.max(before.lastIndexOf('.await'), before.search(/\bfs::|\bFile::/));
    if (!dropped(before) || /\?|\.ok\(\)|\.unwrap_or/.test(before.slice(Math.max(last, 0)))) continue;
    if (/\blet _ = $/.test(c.slice(0, from + /^\s*/.exec(c.slice(from))[0].length))) continue;
    // One turned into an error of another kind is passed on.
    if (/\($|\|$/.test(m[1]) && /\bErr\(|\berror\b|[Ff]ail/.test(c.slice(m.index, closes(c, c.indexOf('(', m.index))))) continue;
    add(from, m.index + m[0].length, `a failed call dropped by .${m[1].replace(/\($|\(\|.*$/, '')}`);
  }
  for (const m of c.matchAll(/\b(if|while) let Ok\(/g)) {
    const pattern = closes(c, m.index + m[0].length - 1);
    let open = pattern;
    while (open < c.length && c[open] !== '{') open = c[open] === '(' || c[open] === '[' ? closes(c, open) : open + 1;
    const what = c.slice(pattern, open);
    if (m[1] === 'if' && !/\?\s*$/.test(what) && dropped(what) && !/^\s*else\b/.test(c.slice(closes(c, open)))) add(m.index, open, 'a failed call dropped by an `if let Ok` with no else');
  }
  return found.sort((a, b) => a.line - b.line);
}

/** What `now` has that `baseline` hasn't, and what of it is gone: each by its
 *  file and its text, as many times as it's there. */
export function compare(baseline, now) {
  const key = (f) => `${f.path}\n${f.text}`;
  const left = (from, take) => {
    const counts = new Map();
    for (const f of take) counts.set(key(f), (counts.get(key(f)) ?? 0) + 1);
    return from.filter((f) => {
      const n = counts.get(key(f)) ?? 0;
      if (n) counts.set(key(f), n - 1);
      return !n;
    });
  };
  return { added: left(now, baseline), gone: left(baseline, now) };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\n').filter((f) => existsSync(f));
  const all = (which, read) => files.filter(which).flatMap((path) => read(readFileSync(path, 'utf8').replace(/\r/g, '')).map((f) => ({ path, ...f })));
  const scripts = (f) => /^(web|(plugins|crates)\/[^/]+\/ui)\/.*\.m?js$/.test(f) && !/\/(vendor|tests|assets)\//.test(f);
  const rust = (f) => /^((crates|plugins)\/[^/]+|desktop)\/src\/.*\.rs$/.test(f) && !/\/testing(\.rs$|\/)|\/tests?(\.rs$|\/)/.test(f);
  const now = [...all(scripts, inScript), ...all(rust, inRust)];
  const [arg] = process.argv.slice(2);
  if (arg === '--update') {
    writeFileSync(BASELINE, `${JSON.stringify(now.map(({ path, text }) => ({ path, text })), null, 2)}\n`);
    console.log(`${BASELINE}: ${now.length}`);
  } else if (arg === '--list') {
    for (const f of now) console.log(`${f.path}:${f.line}: ${f.text}`);
  } else {
    const { added, gone } = compare(JSON.parse(readFileSync(BASELINE, 'utf8')), now);
    for (const f of added) console.error(`FAIL ${f.path}:${f.line}: ${f.said} (show or log it, disk::discard a temporary file, or say why not: // told: ..): ${f.text}`);
    for (const f of gone) console.error(`FAIL gone, so take it out of ${BASELINE} (--update): ${f.path}: ${f.text}`);
    if (added.length || gone.length) process.exit(1);
    console.log(`ok   no failure is swallowed but the ${now.length} in ${BASELINE}`);
  }
}
