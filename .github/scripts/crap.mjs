// CRAP per function: complexity² × (1 − coverage)³ + complexity.
//
// Joins two tools' output, both run by crap.sh:
//   cargo llvm-cov --json        region coverage per function
//   rust-code-analysis-cli -O json   cyclomatic complexity per function
//
// node crap.mjs <cov-dir> <rca-dir> [--top N] [--json] [--check | --update]
//
// <cov-dir> has a cov-*.json for each share of the tests (crap.sh): a region any
// of them ran is covered. Scores are of the crates whose every test ran
// (PALANTARR_CRATES, lib/affected.mjs). --check holds the scores to the baseline (BACKLOG 163); --update writes it.

import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { here, whollyTested } from "./lib/affected.mjs";
import { checked, metadata } from "./lib/members.mjs";

const CODE_REGION = 0;
/** The checked-in scores: every function at or over LIMIT. */
export const BASELINE = ".github/crap.json";
/** A function not in the baseline stays under this. */
export const LIMIT = 30;
/** Coverage moves a little between runs; a change smaller than this is none. */
const NOISE = 1;

if (import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv.slice(2));

function main(argv) {
  const [covDir, rcaDir, ...rest] = argv;
  if (!covDir || !rcaDir) {
    console.error("usage: node crap.mjs <cov-dir> <rca-dir> [--top N] [--json] [--check | --update]");
    process.exit(2);
  }
  const covs = readdirSync(covDir).filter((f) => /^cov-.*\.json$/.test(f)).map((f) => JSON.parse(readFileSync(join(covDir, f), "utf8")));
  const of = scored();
  const rows = scores(covs, rcaDir).filter((r) => of(r.path));
  if (rows.length === 0 && !checked("all")) {
    console.log("ok   no crate's every test ran: no score to hold");
    return;
  }
  if (rows.length === 0) {
    console.error("no functions joined: check the coverage report and the complexity directory");
    process.exit(1);
  }
  if (rest.includes("--update")) {
    const scored = rows.filter((r) => r.crap >= LIMIT).map(({ path, name, crap }) => ({ path, name, crap: Math.round(crap) }));
    const others = JSON.parse(readFileSync(BASELINE, "utf8")).filter((b) => !of(b.path));
    const kept = [...scored, ...others].sort((a, b) => b.crap - a.crap);
    writeFileSync(BASELINE, `${JSON.stringify(kept, null, 2)}
`);
    console.log(`${BASELINE}: ${kept.length} functions at CRAP ${LIMIT} or more`);
  } else if (rest.includes("--check")) {
    const problems = ratchet(JSON.parse(readFileSync(BASELINE, "utf8")).filter((b) => of(b.path)), rows);
    for (const p of problems) console.log(`FAIL ${p}`);
    if (problems.length) process.exit(1);
    console.log(`ok   ${rows.length} functions, no CRAP score risen`);
  } else if (rest.includes("--json")) {
    console.log(JSON.stringify(rows, null, 2));
  } else {
    const i = rest.indexOf("--top");
    table(rows, Number(i === -1 ? 40 : rest[i + 1]));
  }
}

/** Whether a file's functions are scored: everything's with every crate
 *  tested, else those of the crates whose every test ran. */
function scored() {
  if (checked("all")) return () => true;
  const said = metadata();
  const crates = here(said);
  const tested = said.packages.filter((p) => checked(p.name)).map((p) => p.name);
  const folders = whollyTested(crates, tested).map((name) => `${crates.get(name).folder}/`);
  return (path) => folders.some((f) => path.startsWith(f));
}

function table(rows, top) {
  console.log("| CRAP | complexity | coverage | function |");
  console.log("|---:|---:|---:|---|");
  for (const r of rows.slice(0, top)) {
    const cov = `${Math.round(r.coverage * 100)}%`;
    console.log(`| ${r.crap.toFixed(0)} | ${r.complexity} | ${cov} | \`${r.path}:${r.line}\` ${r.name} |`);
  }
  const over = (n) => rows.filter((r) => r.crap > n).length;
  console.log(`
${rows.length} functions; CRAP > 30: ${over(30)}; > 100: ${over(100)}`);
}

/** Every function's score, riskiest first. */
function scores(covs, rcaDir) {
  const covered = regionsByFile(covs);
  const rows = [];
  for (const file of jsonFiles(rcaDir)) {
    const path = relative(rcaDir, file).split(sep).join("/").replace(/\.json$/, "");
    if (isTestPath(path)) continue;
    const regions = lookup(covered, path);
    for (const fn of functions(JSON.parse(readFileSync(file, "utf8")))) {
      const coverage = coverageOf(regions, fn.start, fn.end);
      if (coverage === null) continue; // not compiled for this target
      const crap = fn.complexity ** 2 * (1 - coverage) ** 3 + fn.complexity;
      rows.push({ path, line: fn.start, name: fn.name, complexity: fn.complexity, coverage, crap });
    }
  }
  return rows.sort((a, b) => b.crap - a.crap);
}

// --- Ratchet ---

/**
 * What breaks the ratchet: a score risen, a new function at LIMIT or over,
 * and a baseline score fallen or gone (so the baseline is updated to hold
 * the gain). Functions are matched by crate and name, highest to highest,
 * so one moved within its crate keeps its score.
 */
export function ratchet(baseline, rows) {
  const group = (list) => {
    const by = new Map();
    for (const r of list) {
      const key = `${r.path.split("/").slice(0, 2).join("/")} ${r.name}`;
      by.set(key, [...(by.get(key) ?? []), r]);
    }
    for (const l of by.values()) l.sort((a, b) => b.crap - a.crap);
    return by;
  };
  const was = group(baseline);
  const problems = [];
  for (const [key, now] of group(rows)) {
    const before = was.get(key) ?? [];
    now.forEach((r, i) => {
      const b = before[i];
      const at = `${r.path}:${r.line} ${r.name}`;
      if (!b) {
        if (r.crap >= LIMIT) problems.push(`${at}: CRAP ${r.crap.toFixed(0)}, over ${LIMIT} (a test, or a simpler function)`);
      } else if (r.crap > b.crap + NOISE) {
        problems.push(`${at}: CRAP ${r.crap.toFixed(0)}, was ${b.crap}`);
      } else if (r.crap < b.crap - NOISE && b.crap >= LIMIT) {
        problems.push(`${at}: CRAP ${r.crap.toFixed(0)}, was ${b.crap}: hold the gain with --update`);
      }
    });
    before.slice(now.length).forEach((b) => problems.push(`${b.path} ${b.name}: gone, so remove it with --update`));
    was.delete(key);
  }
  for (const gone of was.values()) for (const b of gone) problems.push(`${b.path} ${b.name}: gone, so remove it with --update`);
  return problems;
}

// --- Coverage ---

// file → regions [{start, end, hit}], deduplicated across generic instantiations.
export function regionsByFile(covs) {
  const byFile = new Map();
  for (const fn of covs.flatMap((cov) => cov.data[0].functions)) {
    for (const [ls, cs, le, ce, count, fileId, , kind] of fn.regions) {
      if (kind !== CODE_REGION) continue;
      const file = fn.filenames[fileId].split("\\").join("/");
      const key = `${ls}:${cs}:${le}:${ce}`;
      const regions = byFile.get(file) ?? new Map();
      const seen = regions.get(key);
      regions.set(key, { start: ls, end: le, hit: (seen?.hit ?? false) || count > 0 });
      byFile.set(file, regions);
    }
  }
  return new Map([...byFile].map(([f, r]) => [f, [...r.values()]]));
}

function lookup(covered, path) {
  for (const [file, regions] of covered) if (file.endsWith(`/${path}`)) return regions;
  return [];
}

function coverageOf(regions, start, end) {
  const inside = regions.filter((r) => r.start >= start && r.end <= end);
  if (inside.length === 0) return null;
  return inside.filter((r) => r.hit).length / inside.length;
}

// --- Complexity ---

// Named functions with their own complexity: closures count their branches
// toward the enclosing function, not the 1 each one starts at.
function functions(space, out = []) {
  for (const child of space.spaces) {
    if (child.kind === "function" && child.name !== "<anonymous>") {
      const closures = countClosures(child);
      out.push({
        name: child.name,
        start: child.start_line,
        end: child.end_line,
        complexity: child.metrics.cyclomatic.sum - closures,
      });
    } else {
      functions(child, out);
    }
  }
  return out;
}

function countClosures(space) {
  return space.spaces.reduce((n, c) => n + (c.name === "<anonymous>" ? 1 : 0) + countClosures(c), 0);
}

// --- Files ---

function jsonFiles(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? jsonFiles(p) : p.endsWith(".json") ? [p] : [];
  });
}

function isTestPath(path) {
  return /(^|\/)tests\//.test(path) || path.endsWith("/tests.rs");
}

