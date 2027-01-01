// Reading YAML with helm: Node has no YAML of its own.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Each of `texts`' documents as helm reads them (`{ Error }` for one it
 *  can't), by way of a chart made in the folder `scratch`. */
export function readYaml(texts, scratch) {
  const chart = mkdtempSync(join(scratch, "yaml-"));
  mkdirSync(join(chart, "templates"));
  mkdirSync(join(chart, "files"));
  writeFileSync(join(chart, "Chart.yaml"), "apiVersion: v2\nname: read\nversion: 0.0.0\n");
  writeFileSync(join(chart, "templates", "read.yaml"), '{{ range $path, $_ := .Files.Glob "files/*" }}\n---\nkind: Read\nat: {{ $path | quote }}\nsaid: {{ $.Files.Get $path | fromYaml | toJson | quote }}\n{{ end }}');
  texts.forEach((docs, i) => docs.split(/^---$/m).forEach((d, j) => writeFileSync(join(chart, "files", `${i}.${j}`), d)));
  const r = spawnSync("helm", ["template", "read", chart], { encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status !== 0) throw new Error(r.error?.message ?? r.stderr.trim());
  const out = texts.map(() => []);
  for (const [, i, j, said] of r.stdout.matchAll(/^at: "files\/(\d+)\.(\d+)"\nsaid: (".*")$/gm)) out[i][j] = JSON.parse(JSON.parse(said));
  return out;
}
