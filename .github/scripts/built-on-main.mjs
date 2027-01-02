// Whether main's CI built a tag's commit and tested it in full, so the
// release publishes that build: `promote=true` or `promote=false`, for
// $GITHUB_OUTPUT. A build still running is waited for. False (never built
// there, or a check of it failed or was skipped): the tag's own run tests
// and builds it.
//   GH_TOKEN=... node .github/scripts/built-on-main.mjs <owner/repo> <commit>
import { pathToFileURL } from "node:url";

/** ci.yml's job that succeeds only when a commit was tested in full and its
 *  images published. */
export const PROOF = "tested-in-full";
const PAUSE = 60_000;
/** A tag pushed with its commit may be seen before main's run is. */
const UNSEEN = 3;

/** `true` or `false` once main's run for `commit` says, null while it can't
 *  yet; `ask(path)` giving the API's answer. */
export async function built(commit, ask) {
  const { workflow_runs: runs } = await ask(`actions/workflows/ci.yml/runs?branch=main&event=push&head_sha=${commit}&per_page=1`);
  const [run] = runs;
  if (!run) return { promote: null, why: "main has no run of it" };
  let job;
  for (let page = 1, seen = 0; !job; page++) {
    const { jobs, total_count: total } = await ask(`actions/runs/${run.id}/jobs?filter=latest&per_page=100&page=${page}`);
    job = jobs.find((j) => j.name === PROOF);
    seen += jobs.length;
    if (!jobs.length || seen >= total) break;
  }
  if (job?.status === "completed") return { promote: job.conclusion === "success", why: `main's ${PROOF}: ${job.conclusion}` };
  if (run.status === "completed") return { promote: false, why: `main's run ended (${run.conclusion}) without ${PROOF}` };
  return { promote: null, running: true, why: "main's run isn't done" };
}

/** `built`'s answer, waited for while main's run goes on. */
export async function settled(commit, ask, { pause = PAUSE, say = console.error } = {}) {
  for (let unseen = 0; ; ) {
    const { promote, running, why } = await built(commit, ask);
    say(`${commit}: ${why}`);
    if (promote !== null) return promote;
    if (!running && ++unseen === UNSEEN) return false;
    await new Promise((r) => setTimeout(r, pause));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [repo, commit] = process.argv.slice(2);
  const api = async (path) => {
    for (let n = 1; ; n++) {
      const answer = await fetch(`https://api.github.com/repos/${repo}/${path}`, {
        headers: { Authorization: `Bearer ${process.env.GH_TOKEN}`, Accept: "application/vnd.github+json" },
        signal: AbortSignal.timeout(60_000),
      }).catch((e) => ({ ok: false, status: e.message }));
      if (answer.ok) return answer.json();
      if (n === 5) throw new Error(`GitHub's ${path}: ${answer.status}`);
      await new Promise((r) => setTimeout(r, 10_000));
    }
  };
  console.log(`promote=${await settled(commit, api)}`);
}
