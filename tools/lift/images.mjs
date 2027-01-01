// The lifted repository's image build: this repository's docker-bake.hcl and
// bases, less the server's and the web app's, for its own plugins.
import { basename } from "node:path";

import { read } from "./groups.mjs";

const SECRET = "--mount=type=secret,id=git,target=/root/.gitconfig";
const BUILD = "deploy/docker/workspace-build.Dockerfile";

/** `text` with `from` replaced: it must be there, or what it's made from has changed. */
export function swap(text, from, to) {
  const next = text.replace(from, to);
  if (next === text) throw new Error(`nothing matches ${from}`);
  return next;
}

/** `hcl` without the block `kind "name"`, and the comment over it. */
function without(hcl, kind, name) {
  return swap(hcl, new RegExp(`(?:^#.*\\n)*^${kind} "${name}" \\{\\n[^]*?^\\}\\n\\n?`, "m"), "");
}

const quoted = (list) => list.map((p) => `"${p}"`).join(", ");

/** docker-bake.hcl for the plugin folders `plugins`. */
export function bake(plugins) {
  let hcl = read("docker-bake.hcl");
  const devices = [...hcl.match(/^variable "DEVICE_PLUGINS" \{\n {2}default = \[(.*)\]$/m)[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  const own = devices.filter((d) => plugins.includes(d));
  for (const target of ["server", "server-wasm", "web", "binary-server", "binary-server-wasm", "workspace-build-plugin-host"]) hcl = without(hcl, "target", target);
  const images = new Set([...hcl.match(/^variable "PLUGINS" \{[^]*?^\}/m)[0].matchAll(/^ {4}"([^"]+)"/gm)].map((m) => m[1]));
  hcl = swap(hcl, /(^variable "PLUGINS" \{\n {2}default = \[\n)[^]*?(^ {2}\]$)/m, (_, open, close) => `${open}${plugins.filter((p) => images.has(p)).map((p) => `    "${p}",\n`).join("")}${close}`);
  hcl = swap(hcl, /(^variable "DEVICE_PLUGINS" \{\n {2}default = ).*$/m, `$1[${quoted(own)}]`);
  hcl = swap(hcl, /targets = \["server", .*\]/, 'targets = ["plugins"]');
  hcl = swap(hcl, /^#.*bake server web.*\n/m, "");
  hcl = swap(hcl, "run ./palantarr.sh build, or set it from rust-toolchain.toml", "run bash check.sh images");
  hcl = swap(hcl, '"binary-server", "binary-server-wasm", "workspace-build-modules"', own.length ? '"workspace-build-modules"' : "");
  const files = hcl.match(/^ {2}dockerfile = "plugins\/([^/"]+)\/Dockerfile"\n {2}target {5}= "module-files"$/m);
  if (!own.length) hcl = without(without(hcl, "target", "module-files"), "target", "workspace-build-modules");
  else if (!plugins.includes(files[1])) hcl = swap(hcl, files[0], '  dockerfile-inline = "FROM scratch"');
  hcl = swap(hcl, new RegExp(`^  dockerfile = "${BUILD}"$`, "gm"), `$&\n  secret     = PALANTARR_GITCONFIG != "" ? ["type=file,id=git,src=\${PALANTARR_GITCONFIG}"] : []`);
  return swap(
    hcl,
    /^group "default"/m,
    `# A git configuration that can read palantarr's repository while it's private
# (its login in a header). A secret mount: in no layer, log or Cargo.lock.
variable "PALANTARR_GITCONFIG" { default = "" }

$&`,
  );
}

/** The workspace build's Dockerfile for the repository named `name`: its
 *  stages less the server's, a cache of its own, and git's login mounted
 *  where cargo fetches. */
export function workspaceBuild(name) {
  let text = read(BUILD);
  text = swap(text, /^(RUN cargo chef cook .*) \\\n && cargo chef cook .* -p palantarr-server .*$/m, "$1");
  text = swap(text, /^(# dependencies need GTK\/WebKit, which this image doesn't have\)\.).*\n(?:#.*\n)*/m, "$1\n");
  text = swap(text, /(?:^#.*\n)+^FROM compile AS compile-plugin-host\n[^]*?\n\n/m, "");
  text = swap(text, /^FROM scratch AS plugin-host\n.*\n\n/m, "");
  text = swap(text, /id=palantarr-/g, `id=${basename(name)}-`);
  text = swap(text, /^RUN cargo chef cook/m, `RUN ${SECRET} cargo chef cook`);
  return swap(text, /^RUN --mount=type=cache/gm, `RUN ${SECRET} --mount=type=cache`);
}

/** What the workspace build leaves out, and what a lifted checkout has
 *  besides; `tests` are the test packages it takes. */
export function dockerignore(tests) {
  const kept = (line) => {
    const named = /^!(tests\/[^/]+)\/tests$/.exec(line)?.[1];
    return !named || tests.some((t) => new RegExp(`^${named.replace("*", "[^/]*")}$`).test(t));
  };
  const lines = read(`${BUILD}.dockerignore`).trimEnd().split("\n");
  return `${lines.filter(kept).join("\n")}\n.palantarr\n.cargo/local.toml\nnode_modules\nresults\n`;
}
