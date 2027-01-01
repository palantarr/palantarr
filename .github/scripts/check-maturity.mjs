// A plugin's grade in registry/index.yaml is what the live suite (the
// `tests/*-live` packages, on tests/e2e-integration) runs: a plugin it runs is graded tested against
// its upstream (or in use), and one graded so is one it runs. And
// docs/PROJECT_STATUS.md's maturity table is the index's statuses
// (registry-index.mjs writes it).
// Run from the repository root (CI does).
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { maturity, statuses } from "./registry-index.mjs";

const UPSTREAM = "tested-upstream";

/** The plugin folders the live suite's `sources` (Rust files) run: each
 *  `mount("<folder>"`, and each name in a `const PLUGINS` list. */
export function liveSuitePlugins(sources) {
  const found = new Set();
  for (const source of sources) {
    for (const [, name] of source.matchAll(/\.mount\(\s*"([a-z0-9-]+)"/g)) found.add(name);
    for (const [, list] of source.matchAll(/const PLUGINS: \[&str; \d+\] = \[([^\]]*)\]/g)) {
      for (const [, name] of list.matchAll(/"([a-z0-9-]+)"/g)) found.add(name);
    }
  }
  return found;
}

/** Problems with `index`'s grades, given the plugins the live suite runs. */
export function gradeProblems(index, live) {
  const graded = statuses(index);
  const problems = [];
  for (const id of [...live].sort()) {
    const status = graded.get(id);
    if (!status) problems.push(`${id}: the live suite runs it, not in registry/index.yaml`);
    else if (status !== UPSTREAM && status !== "in-use") problems.push(`${id}: the live suite runs it, graded ${status}, not ${UPSTREAM}`);
  }
  for (const [id, status] of graded) {
    if (status === UPSTREAM && !live.has(id)) problems.push(`${id}: graded ${UPSTREAM}, but the live suite doesn't run it`);
  }
  return problems;
}

function suiteSources() {
  const suites = readdirSync("tests").filter((t) => t === "e2e-integration" || t.endsWith("-live"));
  return suites.flatMap((t) =>
    readdirSync(join("tests", t), { recursive: true })
      .filter((f) => f.endsWith(".rs"))
      .map((f) => readFileSync(join("tests", t, f), "utf8")),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const index = readFileSync("registry/index.yaml", "utf8").replace(/\r/g, "");
  const status = readFileSync("docs/PROJECT_STATUS.md", "utf8").replace(/\r/g, "");
  const problems = gradeProblems(index, liveSuitePlugins(suiteSources()));
  if (maturity(status, index) !== status) {
    problems.push("docs/PROJECT_STATUS.md's maturity table isn't registry/index.yaml's statuses: node .github/scripts/registry-index.mjs");
  }
  for (const p of problems) console.error(p);
  if (problems.length) process.exit(1);
  console.log("ok   each plugin's grade is what the live suite runs, and the project status says the same");
}
