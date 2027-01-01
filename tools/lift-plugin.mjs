#!/usr/bin/env node
// Lifts plugins out of this repository into one of their own: a group of
// tools/lift-groups.json, or one plugin.
//
//   node tools/lift-plugin.mjs <group|plugin>         what would move, and why
//   node tools/lift-plugin.mjs <group|plugin> <dir>   move it there
//     --commit <sha>       depend on palantarr's crates at this commit (HEAD)
//     --published          depend on their published versions instead
//     --palantarr <url>    where git fetches them (palantarr's repository)
//     --repository <url>   where the new one will be (<palantarr>-<name>)
//     --lock               and its Cargo.lock, palantarr read from here (needs cargo)
//
// Nothing here changes: the plugins' folders are copied as they are, to the
// same paths, with the crates only they use. docs/developing/plugins/rust.md
// says how the new repository builds, checks itself and is worked on.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { parseArgs } from "node:util";

import { members, packages, plan, read, repo, testsOf } from "./lift/groups.mjs";
import { lock, write } from "./lift/write.mjs";

const git = (...args) => execFileSync("git", ["-C", repo, ...args], { encoding: "utf8" }).trim();

const fail = (why, code = 1) => {
  console.error(why);
  process.exit(code);
};

/** The plan, as lines to print. */
function told(name, { plugins, tests, moves, shared, behind }) {
  const list = (by) => (by.length > 6 ? `${by.slice(0, 6).join(", ")} and ${by.length - 6} more` : by.join(", "));
  return [
    `${name}: ${plugins.length} plugin${plugins.length === 1 ? "" : "s"}`,
    ...tests.map((t) => `  moves     ${t.folder}: its tests`),
    ...moves.map((c) => `  moves     ${c.folder}: only ${list(c.by)}`),
    ...shared.map((c) => `  depended  ${c.folder}: also ${list(c.by)}`),
    ...behind.map((p) => `  behind    ${p.folder} names ${p.names.length} of them: ${list(p.names.map((n) => n.replace(/^palantarr-(plugin-)?/, "")))}`),
  ];
}

/** Says where the copy and the commit it depends on could disagree. */
function warnings(lifted, commit) {
  const paths = [...lifted.plugins, ...lifted.tests, ...lifted.moves, ...lifted.shared].map((p) => p.folder);
  const changed = git("diff", "--name-only", commit, "--", ...paths).split("\n").filter(Boolean);
  if (changed.length) console.error(`warning: ${changed.length} files aren't as ${commit} has them: ${changed.slice(0, 3).join(", ")}…`);
  if (!git("branch", "-r", "--contains", commit)) console.error(`warning: ${commit} isn't pushed: the new repository can't fetch it`);
}

const { values: flags, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    commit: { type: "string" },
    published: { type: "boolean", default: false },
    palantarr: { type: "string" },
    repository: { type: "string" },
    lock: { type: "boolean", default: false },
  },
});
const [name, out] = positionals;
if (!name || positionals.length > 2 || (flags.published && flags.commit)) {
  fail("usage: node tools/lift-plugin.mjs <group|plugin> [<dir>] [--commit <sha> | --published] [--palantarr <url>] [--repository <url>] [--lock]", 2);
}
const { groups } = JSON.parse(read("tools/lift-groups.json"));
const all = packages();
const plugins = members(groups, name, all);
if (!plugins.length) fail(`no group or plugin ${name}`);
const lifted = plan(all, plugins, testsOf(groups, name));
console.log(told(name, lifted).join("\n"));
if (out) {
  if (existsSync(out)) fail(`${out} exists`);
  const home = /^repository = "([^"]+)"$/m.exec(read("Cargo.toml"))[1];
  const commit = flags.published ? null : git("rev-parse", "--verify", `${flags.commit ?? "HEAD"}^{commit}`);
  if (commit) warnings(lifted, commit);
  const palantarr = flags.palantarr ?? home;
  try {
    const copied = write({ ...lifted, name, out, home, palantarr, commit, repository: flags.repository ?? `${home}-${name}` });
    if (flags.lock) lock(out, palantarr);
    console.log(`lifted to ${out}: ${copied} files`);
  } catch (e) {
    fail(`not lifted, and ${out} isn't whole: ${e.message}`);
  }
  console.log(`next: ${flags.lock ? "" : "cargo metadata --format-version 1 >/dev/null (its Cargo.lock), then "}bash check.sh rust web`);
}
