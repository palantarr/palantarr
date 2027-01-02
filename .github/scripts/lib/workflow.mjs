// A workflow's jobs, read from its text.

/** Each job of a workflow: its `needs`, the rights it's granted to write,
 *  and its own text. */
export function jobs(yaml) {
  const body = yaml.slice(yaml.search(/^jobs:\s*$/m));
  const out = {};
  for (const block of body.split(/^(?=  [A-Za-z0-9_-]+:\s*$)/m).slice(1)) {
    const name = block.match(/^  ([A-Za-z0-9_-]+):/)[1];
    const needs = (block.match(/^    needs:\s*\[([^\]]*)\]/m) || [, ""])[1]
      .split(",").map((n) => n.trim()).filter(Boolean);
    const perms = block.match(/^    permissions:\s*\n((?:      .*\n)+)/m);
    const writes = perms ? [...perms[1].matchAll(/^      ([a-z-]+):\s*write/gm)].map((m) => m[1]) : [];
    out[name] = { needs, writes, text: block };
  }
  return out;
}
