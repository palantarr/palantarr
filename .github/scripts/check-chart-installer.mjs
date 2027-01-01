// A plugin installed from the store (the server's Kubernetes installer) gets
// the pod it has when the chart runs it: every plugin in the chart's
// files/plugin-pods.yaml, whichever they are, and those an admin gives in
// plugins.pods. Any other gets the plain pod, and the installer's admission
// policy knows of the same ones. What the policy admits is checked live, by
// verify.
//
//   node .github/scripts/check-chart-installer.mjs [app chart]
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { readYaml } from "./lib/yaml.mjs";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const chart = process.argv[2] ?? join(repo, "deploy", "helm", "palantarr");
const scratch = mkdtempSync(join(tmpdir(), "chart-installer-"));

function helm(values) {
  const file = join(scratch, "values.json");
  writeFileSync(file, JSON.stringify(values));
  return spawnSync("helm", ["template", "p", chart, "-f", file], { encoding: "utf8", maxBuffer: 1 << 26 });
}

/** A file of the chart's, a folder or packaged. */
function shipped(file) {
  if (statSync(chart).isDirectory()) return readFileSync(join(chart, file), "utf8");
  // Read from stdin: some tars take `C:` in a path for a host.
  const r = spawnSync("tar", ["-xzOf", "-", `palantarr/${file}`], { input: readFileSync(chart), encoding: "utf8", maxBuffer: 1 << 26 });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout;
}

/** The chart's objects with `values`. */
function rendered(values) {
  const r = helm(values);
  assert.equal(r.status, 0, r.stderr);
  return readYaml([r.stdout], scratch)[0].filter((o) => o?.kind);
}

/** What the installer is given with `values`, and its policy's variables. */
function installer(values = {}) {
  const objects = rendered({ ...values, server: { ...values.server, kubernetesInstaller: { enabled: true } } });
  const pods = JSON.parse(objects.find((o) => o.kind === "ConfigMap" && o.data["pod.json"]).data["pod.json"]);
  const policy = objects.find((o) => o.kind === "ValidatingAdmissionPolicy");
  return { ...pods, variables: Object.fromEntries(policy.spec.variables.map((v) => [v.name, v.expression])) };
}

/** A Deployment's pod, but for what each plugin has of its own: its image
 *  and environment. */
function pod(deployment) {
  const { containers, ...spec } = deployment.spec.template.spec;
  return { ...spec, containers: containers.map(({ image: _, env: __, ...container }) => container) };
}
const deployment = (objects) => objects.find((o) => o.kind === "Deployment");

/** The pods the chart runs `ids` as itself, by id. */
function asDefaults(ids, plugins = {}) {
  const objects = rendered({ server: { defaultPlugins: ids }, plugins });
  return Object.fromEntries(ids.map((id) => [id, pod(objects.find((o) => o.kind === "Deployment" && o.metadata.name === `p-palantarr-plugin-${id}`))]));
}

try {
  const [[known]] = readYaml([shipped("files/plugin-pods.yaml")], scratch);
  const ids = Object.keys(known).sort();
  assert.ok(ids.length, "plugin-pods.yaml names no plugin");

  const given = installer();
  assert.deepEqual(Object.keys(given.by_id).sort(), ids, "the installer is given other plugins' pods than the chart knows");
  const defaults = asDefaults([...ids, "calendar"]);
  for (const id of ids) {
    assert.deepEqual(pod(deployment(given.by_id[id])), defaults[id], `${id}: installed, its pod isn't what the chart runs it as`);
    assert.notDeepEqual(defaults[id], defaults.calendar, `${id}: named for needing more, and has no more`);
    // All else is the plain pod's: whose it is, its token, its network policy.
    const same = (objects) => objects.map((o) => (o.kind === "Deployment" ? { ...o, spec: { ...o.spec, template: null } } : o));
    assert.deepEqual(same(given.by_id[id]), same(given.any), `${id}: more than its pod differs`);
    assert.ok(given.variables.plugins.includes(`"${id}": dyn(`), `${id}: the policy doesn't know its pod`);
  }
  assert.deepEqual(pod(deployment(given.any)), defaults.calendar, "any other plugin's pod isn't the plain one");

  // What an admin gives: a plugin of their own, and over what one asks for.
  const [first] = ids;
  const own = {
    "own-plugin": { runs: { sharedMemory: "64Mi", writable: [{ path: "/work", sizeLimit: "1Gi" }] } },
    [first]: { resources: { limits: { memory: "3Gi" } } },
  };
  const with_own = installer({ plugins: { pods: own } });
  const [asked] = [asDefaults(["own-plugin", first], { pods: own })];
  assert.deepEqual(Object.keys(with_own.by_id).sort(), [...ids, "own-plugin"].sort());
  for (const id of ["own-plugin", first]) assert.deepEqual(pod(deployment(with_own.by_id[id])), asked[id], `${id}: not as plugins.pods has it`);
  const [container] = asked["own-plugin"].containers;
  assert.deepEqual(container.volumeMounts.map((m) => m.mountPath), ["/dev/shm", "/work"]);
  assert.equal(asked[first].containers[0].resources.limits.memory, "3Gi");
  assert.deepEqual(with_own.any, given.any, "plugins.pods changes every plugin's pod");
  assert.deepEqual(with_own.needs, [...ids, "own-plugin"].sort(), "the store isn't told whose needs are met");

  // The media volume and environment an admin gives a plugin, whoever runs it.
  const shared = {
    media: { plugins: ["own-plugin", first], existingClaim: "media", runAsUser: 1000, runAsGroup: 1000 },
    env: { "own-plugin": { PALANTARR_OWN_PLUGIN_DEPTH: "2" }, "set-only": { PALANTARR_SET_ONLY_NAME: "a" } },
  };
  const with_shared = installer({ plugins: shared });
  const as_run = asDefaults(["own-plugin", first, "set-only"], shared);
  for (const id of Object.keys(as_run)) assert.deepEqual(pod(deployment(with_shared.by_id[id])), as_run[id], `${id}: installed, not given what plugins.media and plugins.env have for it`);
  assert.ok(as_run["own-plugin"].volumes.some((v) => v.persistentVolumeClaim?.claimName === "media"));
  const set = (id) => Object.fromEntries((deployment(with_shared.by_id[id] ?? with_shared.any).spec.template.spec.containers[0].env).map((e) => [e.name, e.value]));
  assert.equal(set("own-plugin").PALANTARR_OWN_PLUGIN_DEPTH, "2");
  assert.equal(set("set-only").PALANTARR_SET_ONLY_NAME, "a");
  assert.deepEqual(with_shared.any, given.any, "one plugin's media or environment is every plugin's");
  // Neither is what its values file asks for: the store still refuses it without.
  assert.deepEqual(with_shared.needs, ids, "a plugin given media counts as given the folders and memory it needs");
  const wrong = helm({ plugins: { pods: { "own-plugin": { volumes: [] } } } });
  assert.match(wrong.stderr, /plugins\.pods\.own-plugin\.volumes/, "plugins.pods takes what it doesn't use");

  console.log(`ok   the installer's pods: ${ids.length} plugins', installed, are what the chart runs them as; any other's is plain`);
} catch (e) {
  console.error(`FAIL ${e.message}`);
  process.exitCode = 1;
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
