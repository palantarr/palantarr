// What a test waits for that's meant to come has a minute: a busy machine is
// slow, not wrong. A short limit fails there and shows nothing.
//
// In Rust's tests (a file's own, `tests` folders, the test kits), none of
// these under a minute:
//   - `timeout`, `recv_timeout`, a request's `.timeout` or
//     `eventually_within`, its limit written there or named in the file;
//   - `elapsed() < ..`, or a name for it;
//   - a constant named for how long it's waited for (`.._WITHIN`);
//   - a loop that asks, sleeps and asks again, so many times, or until an
//     `Instant` that far on.
// `palantarr_sdk::testing`'s `comes`, `eventually` and `COMES_IN` have the
// minute; its `Hung` folder needs no clock.
//
// What isn't meant to come is waited for as short as it likes: `is_err()`,
// `unwrap_err()`, a `!` before it, `while let Ok(..)`.
//
// One that's right to be short says why where it is, or on the line above:
//   // short: under the launcher's own five seconds
//
//   node .github/scripts/short-limits.mjs
//
// Run from the repository root (CI does).
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { closes, code, pieces } from './lib/source.mjs';

const MINUTE = 60_000;
const REASON = /\bshort: \S/;
const UNITS = { from_secs: 1000, from_millis: 1, from_micros: 1e-3, from_nanos: 1e-6, from_mins: MINUTE };
// What's asserted of something that isn't to come.
const NOT_COMING = /\bis_err(_and)?\(|\b(unwrap|expect)_err\(|\.err\(\)|\bis_none\(/;

/** What `text`, a length of time, comes to in milliseconds: null when it
 *  isn't known here. `names` are those the file gives lengths. */
function length(text, names) {
  const one = /^\s*(?:[\w:]*::)?(?:Duration::(from_\w+)\(\s*([\d_]+)\s*\)|([A-Za-z_]\w*))\s*(?:([*/])\s*([\d_]+))?\s*$/.exec(text);
  if (!one) return null;
  const number = (n) => Number(n.replaceAll('_', ''));
  const base = one[1] ? UNITS[one[1]] * number(one[2]) : names.get(one[3]);
  if (base === undefined || Number.isNaN(base)) return null;
  if (!one[4]) return base;
  return one[4] === '*' ? base * number(one[5]) : base / number(one[5]);
}

/** Where the statement around `at` begins and ends. */
function statement(c, at) {
  let from = at;
  for (let depth = 0; from > 0; from--) {
    const b = c[from - 1];
    if (')]}'.includes(b)) depth++;
    else if ('([{'.includes(b)) depth = b === '{' && depth <= 0 ? -1 : Math.max(0, depth - 1);
    if (depth === -1 || (depth === 0 && b === ';')) break;
  }
  let to = at;
  while (to < c.length && c[to] !== ';' && c[to] !== '}') to = '([{'.includes(c[to]) ? closes(c, to) : to + 1;
  return [from, to];
}

/** Every short limit on what's meant to come in `text`, all of it tests. */
export function inTests(text) {
  const src = code(text, 'rs');
  const c = src.text;
  const names = new Map();
  for (const m of c.matchAll(/\b(?:const|static|let)\s+(\w+)(?:\s*:\s*[\w:]*Duration)?\s*=\s*([^;]+);/g)) {
    const long = length(m[2], names);
    if (long !== null) names.set(m[1], long);
  }
  const found = [];
  const add = (at, from, to, said) => {
    const first = src.line(from + /^\s*/.exec(c.slice(from))[0].length);
    for (let l = first - 1; l <= src.line(to); l++) if (REASON.test(src.comments[l] ?? '')) return;
    found.push({ line: src.line(at), said, text: src.raw.slice(from, to).replace(/\s+/g, ' ').trim().slice(0, 160) });
  };
  const short = (written) => {
    const long = length(written, names);
    return long !== null && long < MINUTE;
  };
  for (const m of c.matchAll(/(?<!fn\s)\b(timeout|recv_timeout|eventually_within)\(/g)) {
    const open = m.index + m[0].length - 1;
    const [first] = pieces(c.slice(open + 1, closes(c, open) - 1));
    if (!first || !short(c.slice(open + 1 + first[0], open + 1 + first[1]))) continue;
    const [from, to] = statement(c, m.index);
    const all = c.slice(from, to);
    // Bound to a name, it's what's then said of the name that tells.
    const named = /^\s*let\s+(?:mut\s+)?(\w+)\b/.exec(all)?.[1];
    const after = named ? c.slice(to, to + 600).split(new RegExp(`(?=\\b${named}\\b)`)).slice(1).map((s) => /^\w+(?:\.\w+\(\)|\.await)*/.exec(s)[0]).join(' ') : '';
    if (NOT_COMING.test(all) || NOT_COMING.test(after) || /\b(while|if)\s+let\s+Ok\(/.test(all) || /!\s*[\w:.]*$/.test(c.slice(from, m.index).replace(/assert!\(/g, ''))) continue;
    add(m.index, from, to, 'a short limit on what is meant to come');
  }
  for (const m of c.matchAll(/\bconst\s+\w*WITHIN\w*\s*:[^=;]*=\s*([^;]+);/g)) {
    if (short(m[1])) add(m.index, m.index, m.index + m[0].length, 'a short limit on what is meant to come');
  }
  const spans = new Set([...c.matchAll(/\blet\s+(\w+)\s*=\s*\w+\.elapsed\(\)\s*;/g)].map((m) => m[1]));
  for (const m of c.matchAll(/(\.elapsed\(\)|\b\w+)\s*<=?\s*((?:[\w:]*::)?Duration::from_\w+\([\d_]+\)|[A-Za-z_]\w*)(\s*[*/]\s*[\d_]+)?/g)) {
    if ((m[1] !== '.elapsed()' && !spans.has(m[1])) || !short(m[2] + (m[3] ?? ''))) continue;
    const [from, to] = statement(c, m.index);
    if (/\bassert\w*!/.test(c.slice(from, m.index))) add(m.index, from, to, 'a time taken held under a short one');
  }
  for (const m of c.matchAll(/\bfor\s+\w+\s+in\s+0\.\.=?([\d_]+)\s*\{/g)) {
    const end = closes(c, m.index + m[0].length - 1);
    const body = c.slice(m.index, end);
    const nap = /\bsleep\(([^;]*?)\)(?:\.await)?\s*;/.exec(body);
    const each = nap && length(nap[1], names);
    if (!each || !/\b(break|return)\b/.test(body) || each * Number(m[1].replaceAll('_', '')) >= MINUTE) continue;
    add(m.index, m.index, m.index + m[0].length, 'a loop that asks for a short while');
  }
  for (const m of c.matchAll(/\bInstant::now\(\)\s*\+\s*((?:[\w:]*::)?Duration::from_\w+\([\d_]+\)|[A-Za-z_]\w*)(\s*[*/]\s*[\d_]+)?/g)) {
    if (!short(m[1] + (m[2] ?? ''))) continue;
    const [from, to] = statement(c, m.index);
    const named = /^\s*let\s+(\w+)\b/.exec(c.slice(from, to))?.[1];
    // Asked again until then: what's done while it's still before it.
    if (named && /\bsleep\(/.test(c.slice(to, to + 900)) && new RegExp(`now\\(\\)\\s*[<>]=?\\s*${named}\\b`).test(c.slice(to, to + 900))) add(m.index, from, to, 'a loop that asks for a short while');
  }
  return found.sort((a, b) => a.line - b.line);
}

/** What [`inTests`] finds in the tests of the file at `path`: all of a test's
 *  own, and what a source file compiles for its tests. */
export function testsOf(path, text) {
  if (!path.endsWith('.rs')) return [];
  if (/(^|\/)tests\/|\/testing(\.rs$|\/)|\/tests\.rs$/.test(path)) return inTests(text);
  const c = code(text, 'rs').text;
  let kept = text.replace(/[^\n]/g, ' ');
  for (const m of c.matchAll(/#\[cfg\((?:test|all\(test[^\]]*)\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([a-z]+\))?\s+)?(?:async\s+)?(?:mod|fn|impl)\b[^{;]*\{/g)) {
    const end = closes(c, m.index + m[0].length - 1);
    kept = kept.slice(0, m.index) + text.slice(m.index, end) + kept.slice(end);
  }
  return kept.trim() ? inTests(kept) : [];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '*.rs'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\n').filter((f) => existsSync(f));
  const found = files.flatMap((path) => testsOf(path, readFileSync(path, 'utf8').replace(/\r/g, '')).map((f) => ({ path, ...f })));
  for (const f of found) console.error(`FAIL ${f.path}:${f.line}: ${f.said} (use testing::comes, eventually or COMES_IN, or say why: // short: ..): ${f.text}`);
  if (found.length) process.exit(1);
  console.log('ok   no test gives what is meant to come less than a minute');
}
