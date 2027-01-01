// The local LGTM pod's Tempo stays within the pod: what it keeps and builds
// in memory is bounded by its own settings, on minikube and Compose alike.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const read = (path) => readFileSync(join(repo, path), "utf8");
const MIB = 1024 * 1024;
const mib = (text, pattern) => {
  const [, n, unit] = text.match(pattern) ?? assert.fail(`nothing says ${pattern}`);
  return Number(n) * (unit === "Gi" ? 1024 : 1);
};

test("each program in the pod is told to stay below half of what the pod may take", () => {
  const pod = read("deploy/observability/lgtm.yaml");
  const limit = mib(pod, /limits: \{[^}]*memory: (\d+)(Mi|Gi)/);
  assert.ok(mib(pod, /name: GOMEMLIMIT, value: "?(\d+)(Mi|Gi)B/) <= limit / 2);
  assert.match(read("compose.dev.yaml"), /GOMEMLIMIT: \d+MiB/);
});

test("Tempo keeps a day at most, in blocks it can build and merge in little memory", () => {
  const tempo = read("deploy/observability/tempo.yaml");
  const number = (key) => Number(tempo.match(new RegExp(`^ +${key}: (\\d+)`, "m"))?.[1] ?? assert.fail(`no ${key}`));
  assert.ok(number("block_retention") <= 24);
  assert.ok(number("parquet_row_group_size_bytes") <= 16 * MIB);
  for (const [, bytes] of tempo.matchAll(/max_block_bytes: (\d+)/g)) assert.ok(Number(bytes) <= 64 * MIB);
  assert.equal([...tempo.matchAll(/max_block_bytes:/g)].length, 2, "the ingester's and the compactor's");
  assert.doesNotMatch(tempo, /local-blocks/, "no second copy of every trace");
});

test("both stacks run Tempo by those settings", () => {
  const at = "/otel-lgtm/tempo-config.yaml";
  assert.match(read("deploy/observability/lgtm.yaml"), new RegExp(`mountPath: ${at}\\n +subPath: tempo.yaml`));
  assert.match(read("palantarr.sh"), /--from-file=tempo\.yaml="\$HERE\/deploy\/observability\/tempo\.yaml"/);
  assert.match(read("compose.dev.yaml"), new RegExp(`\\./deploy/observability/tempo.yaml:${at}:ro`));
});
