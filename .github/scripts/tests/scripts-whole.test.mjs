// Bash reads a script as it runs it, so one that's edited or committed over
// during a run goes on from the middle of another text. Every script here is
// read whole before it does anything: all of it is within `{ … }`, whose end
// is never read past, as an `exit` (or an `exec`) comes before it. One that's
// only sourced has no `#!`, and is read whole anyway.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

/** What's wrong with a script's text, or null. */
function readOn(text) {
  const lines = text.split("\n").filter((l) => l.trim() && !/^\s*#/.test(l));
  if (lines[0] !== "{") return "its first line isn't `{`";
  if (lines.pop() !== "}") return "its last line isn't `}`";
  const last = lines.findLast((l) => /^\S/.test(l));
  return /^(exit|exec)\b/.test(last) ? null : "nothing exits before its last `}`";
}

test("a script that could be read on is told from one that can't", () => {
  assert.equal(readOn("#!/bin/sh\n# What it does.\n{\necho hi\nexit\n}\n"), null);
  assert.equal(readOn("#!/bin/sh\n{\nexec docker run \\\n  image\n}\n"), null);
  assert.match(readOn("#!/bin/sh\necho hi\nexit\n"), /first line/);
  assert.match(readOn("#!/bin/sh\n{\necho hi\nexit\n}\necho on\n"), /last line/);
  assert.match(readOn("#!/bin/sh\n{\necho hi\n}\n"), /nothing exits/);
});

test("every script is read whole before it does anything", () => {
  const files = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: REPO, encoding: "utf8", maxBuffer: 1 << 26 });
  const scripts = files.split("\0").filter((f) => (/\.sh$/.test(f) || f.startsWith(".githooks/")) && existsSync(join(REPO, f)))
    .map((f) => [f, readFileSync(join(REPO, f), "utf8")])
    .filter(([, text]) => /^#!.*\b(ba)?sh\b/.test(text));
  assert.ok(scripts.length > 30, `only ${scripts.length} scripts found`);
  assert.deepEqual(scripts.flatMap(([f, text]) => (readOn(text) ? [`${f}: ${readOn(text)}`] : [])), []);
});
