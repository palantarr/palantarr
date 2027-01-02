// A tag publishes main's build only when main's run proved it: tested in
// full, and published.
import { test } from "node:test";
import assert from "node:assert/strict";
import { PROOF, settled } from "../built-on-main.mjs";

const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const other = (n) => ({ name: `images (${n})`, status: "completed", conclusion: "success" });
const proof = (status, conclusion = null) => ({ name: PROOF, status, conclusion });

/** An API whose run of the commit goes through `states`, one per asking. */
function api(states) {
  let n = -1;
  return async (path) => {
    if (path.includes("/runs?")) {
      assert.match(path, new RegExp(`branch=main&event=push&head_sha=${COMMIT}`));
      n = Math.min(n + 1, states.length - 1);
      return { workflow_runs: states[n] ? [{ id: 7, ...states[n].run }] : [] };
    }
    const { jobs } = states[n];
    const page = Number(/&page=(\d+)/.exec(path)[1]);
    const size = Number(/per_page=(\d+)/.exec(path)[1]);
    assert.ok(size <= 30, "a page GitHub answers in time: of a hundred of a run's jobs, it gave up");
    return { total_count: jobs.length, jobs: jobs.slice((page - 1) * size, page * size) };
  };
}
const ask = (...states) => settled(COMMIT, api(states), { pause: 0, say: () => {} });
const running = { status: "in_progress", conclusion: null };
const ended = (conclusion) => ({ status: "completed", conclusion });

test("a commit main tested in full and published is promoted, its job on any page", async () => {
  assert.equal(await ask({ run: ended("success"), jobs: [proof("completed", "success")] }), true);
  const many = Array.from({ length: 130 }, (_, i) => other(i));
  assert.equal(await ask({ run: ended("success"), jobs: [...many, proof("completed", "success")] }), true);
  assert.equal(await ask({ run: running, jobs: [proof("completed", "success")] }), true, "what's left isn't what it's for");
});

test("a run that failed, was cancelled, or was narrowed isn't proof", async () => {
  for (const conclusion of ["failure", "skipped", "cancelled"]) {
    assert.equal(await ask({ run: ended("success"), jobs: [other(1), proof("completed", conclusion)] }), false, conclusion);
  }
  assert.equal(await ask({ run: ended("cancelled"), jobs: [other(1)] }), false);
});

test("main's run is waited for, and a commit it never ran isn't for ever", async () => {
  const states = [null, { run: running, jobs: [other(1)] }, { run: running, jobs: [proof("queued")] }];
  assert.equal(await ask(...states, { run: running, jobs: [proof("completed", "success")] }), true);
  assert.equal(await ask(...states, { run: ended("failure"), jobs: [proof("completed", "skipped")] }), false);
  assert.equal(await ask(null), false);
});
