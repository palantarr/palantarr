// The plans cite only open work: the Backlog's Order lists open items, and
// the Roadmap's Now and Later cite open items in brackets. An item is done
// when its one **Done** note names no part of it ("the … bullet", "in
// part"), or a note says "every bullet" (an item done bullet by bullet has
// a note per bullet); an Order entry for the rest of one says "the rest".
// An Order entry citing an item's findings (`202's ND1`, `ND1-ND4`, a
// group `GD`) names an item that has them.
// An item in the Order says what it extends, so what's already here isn't
// built again: "Builds on:" and a path in backticks that exists (items from
// 236 on).
// Run from the repository root (CI does).
import { existsSync, readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const CODE = String.raw`[A-Z]+\d+(?:-[A-Z]+\d+)?|[A-Z]{2,}`;
const CITED = new RegExp(String.raw`\b(\d+)'s ((?:${CODE})(?:(?:, | and | with )(?:${CODE}))*)\b|\b(\d+)'s\b`, 'g');

/** The first item held to "Builds on:". */
const BUILDS_ON_FROM = 236;

/** What item `n` fails to say of the code it builds on. */
function buildsOnProblems(n, lines, exists) {
  if (Number(n) < BUILDS_ON_FROM) return [];
  const said = lines.join(' ').replace(/\s+/g, ' ').match(/Builds on: (.*?)(?: - |$)/)?.[1] ?? '';
  const paths = [...said.matchAll(/`([\w.-]+(?:\/[\w.*-]+)+)\/?`/g)].map((m) => m[1]);
  if (!paths.length) return [`Backlog item ${n} doesn't say what it builds on: look, then add "Builds on:" with its paths`];
  return paths.filter((p) => !exists(p)).map((p) => `Backlog item ${n} builds on ${p}, which isn't there`);
}

// Each numbered item's lines, by its number.
function itemLines(backlog) {
  const items = new Map();
  let current = null;
  for (const line of backlog.split('\n')) {
    const m = line.match(/^(\d+)\. \*\*/);
    if (m) items.set((current = m[1]), []);
    else if (/^#{1,3} /.test(line)) current = null;
    if (current) items.get(current).push(line);
  }
  return items;
}

/** Whether an item is done: its bullets all settled, or, without bullets,
 *  its one Done note for the whole of it. */
function isDone(lines) {
  const notes = lines.filter((l) => /\*\*Done\*\*/.test(l));
  const bulleted = lines.slice(1).some((l) => /^ {5}- /.test(l));
  return (
    notes.some((l) => /every bullet/.test(l)) ||
    (!bulleted && notes.length === 1 && !/in part|first part/.test(notes[0])) ||
    everyBulletSettled(lines)
  );
}

/** Whether an item has bullets and each is Deferred or has a Done note
 *  for the whole of it: its own, or a bullet after it that opens with one. */
function everyBulletSettled(lines) {
  const bullets = [];
  for (const line of lines.slice(1)) {
    if (/^ {5}- \*\*Done\*\*/.test(line) && bullets.length) bullets.at(-1).push(line);
    else if (/^ {5}- /.test(line)) bullets.push([line]);
    else if (bullets.length) bullets.at(-1).push(line);
  }
  const settled = (b) =>
    /\*\*Deferred\*\*/.test(b.join(' ')) ||
    b.some((l) => /\*\*Done\*\*/.test(l) && !/\*\*Done\*\* (in part|first part)/.test(l));
  return bullets.length > 0 && bullets.every(settled);
}

function section(text, heading) {
  const start = text.indexOf(`\n## ${heading}\n`);
  return start < 0 ? '' : text.slice(start, text.indexOf('\n## ', start + 1));
}

// The Order's numbered entries, each with its indented continuation lines.
function orderEntries(backlog) {
  const entries = [];
  let open = false;
  for (const line of section(backlog, 'Order').split('\n')) {
    if (/^\d+\. /.test(line)) entries.push(line);
    else if (open && /^\s+\S/.test(line)) entries[entries.length - 1] += `\n${line}`;
    open = /^\d+\. /.test(line) || (open && /^\s+\S/.test(line));
  }
  return entries;
}

// The codes a citation names: a range is each code in it.
function expand(code) {
  const range = code.match(/^([A-Z]+)(\d+)-\1(\d+)$/);
  if (!range) return [code];
  const out = [];
  for (let n = Number(range[2]); n <= Number(range[3]); n++) out.push(`${range[1]}${n}`);
  return out;
}

function citationProblems(entry, items) {
  const where = entry.split('\n')[0].trim();
  const found = [];
  for (const m of entry.replace(/\n\s*/g, ' ').matchAll(CITED)) {
    const n = m[1] ?? m[3];
    const lines = items.get(n);
    if (!lines) {
      found.push(`Backlog Order cites ${n}'s, which isn't an item: ${where}`);
      continue;
    }
    const findings = [...lines.join('\n').matchAll(/\*\*([A-Z]+\d+)\*\*/g)].map((f) => f[1]);
    const codes = (m[2] ?? '').split(/, | and | with /).filter(Boolean).flatMap(expand);
    for (const code of codes) {
      // A group (`GD`) is named by any finding of its letters.
      const named = findings.some((f) => f === code || f.replace(/\d+$/, '') === code);
      if (!named) found.push(`Backlog Order cites ${n}'s ${code}, not a finding of ${n}: ${where}`);
    }
  }
  return found;
}

export function problems(backlog, roadmap, exists = existsSync) {
  const items = itemLines(backlog.replace(/\r/g, ''));
  const done = (n) => isDone(items.get(n) ?? []);
  const found = [];
  for (const entry of orderEntries(backlog.replace(/\r/g, ''))) {
    const line = entry.split('\n')[0];
    const m = line.match(/^\d+\. ((?:\d+(?:, (?:then )?| and )?)+)[:, ]/);
    for (const n of m?.[1].split(/, (?:then )?| and /).filter(Boolean) ?? []) {
      if (items.has(n) && !done(n)) found.push(...buildsOnProblems(n, items.get(n), exists));
    }
    if (m && !/the rest/.test(line)) {
      for (const n of m[1].split(/, (?:then )?| and /).filter(Boolean)) if (done(n)) found.push(`Backlog Order lists ${n}, which is done: ${line.trim()}`);
    }
    found.push(...citationProblems(entry, items));
  }
  for (const heading of ['Now', 'Later']) {
    for (const [, list] of section(roadmap.replace(/\r/g, ''), heading).matchAll(/\((\d+(?:, \d+)*)\)/g)) {
      for (const n of list.split(', ')) if (done(n)) found.push(`Roadmap ${heading} cites ${n}, which is done`);
    }
  }
  return found;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const found = problems(readFileSync('docs/BACKLOG.md', 'utf8'), readFileSync('docs/ROADMAP.md', 'utf8'));
  for (const f of found) console.error(f);
  if (found.length) process.exit(1);
  console.log("ok   the plans cite only open work, and the findings an item has");
}
