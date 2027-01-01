// A release's first start, as the Compose stack check reads it: each of
// its default plugins installed from its pinned index, signature-checked
// by a signer the deployment trusts, and registered, and the Doctor's
// default-plugins check passing.
//   node .github/scripts/default-plugins.mjs library,calendar,search \
//     plugins.json host.json doctor.ndjson
// (GET /api/v1/plugins, /api/v1/host and /api/v1/doctor's answers.)
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** Why the defaults (`library,calendar,search`: ids, or `id@version`)
 *  aren't all installed verified: one line each, none when they are.
 *  `plugins` and `host` are the API's answers as JSON, `doctor` its NDJSON. */
export function defaultsProblems(defaults, plugins, host, doctor) {
  const ids = defaults
    .split(/[,\n]/)
    .map((s) => s.trim().split("@")[0])
    .filter(Boolean);
  if (!ids.length) return ["the stack has no default plugins"];
  const problems = [];
  const check = doctor
    .split("\n")
    .filter((l) => l.trim())
    .map((l) => JSON.parse(l))
    .find((c) => c.id === "default-plugins");
  if (!check) problems.push("the Doctor has no default-plugins check");
  else if (!check.ok) problems.push(`the Doctor's default plugins: ${check.message}`);
  for (const id of ids) {
    const plugin = plugins.find((p) => p.id === id);
    const hosted = (host.plugins ?? []).find((p) => p.id === id);
    const pinned = hosted && /@sha256:[0-9a-f]{64}$/.test(hosted.source);
    if (!hosted) problems.push(`${id}: not installed`);
    else if (!pinned) problems.push(`${id}: not from a pinned index (${hosted.source})`);
    if (!plugin) {
      problems.push(`${id}: not registered`);
      continue;
    }
    const trust = plugin.trust;
    if (!trust?.signed) problems.push(`${id}: its signature wasn't verified`);
    else if (!trust.trusted_signer) problems.push(`${id}: signed by ${trust.identity}, not a trusted signer`);
    else if (pinned && !hosted.source.endsWith(`@${trust.digest}`)) {
      problems.push(`${id}: verified ${trust.digest}, not the index's ${hosted.source}`);
    }
  }
  return problems;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [defaults, plugins, host, doctor] = process.argv.slice(2);
  const json = (f) => JSON.parse(readFileSync(f, "utf8"));
  const problems = defaultsProblems(defaults, json(plugins), json(host), readFileSync(doctor, "utf8"));
  for (const p of problems) console.log(`  ${p}`);
  process.exitCode = problems.length ? 1 : 0;
}
