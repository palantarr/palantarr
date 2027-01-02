// Writes a lifted repository: the plugins and crates that move, as they are,
// and around them what this repository builds and checks them with, made from
// this repository's own files.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

import { repositories } from "../../.github/scripts/lib/repositories.mjs";
import { files, lsFiles, packages, read, repo } from "./groups.mjs";
import { bake, dockerignore, swap, workspaceBuild } from "./images.mjs";

/** Copied unchanged. */
const COPIED = [
  ".cargo/audit.toml",
  "LICENSE-APACHE",
  "LICENSE-MIT",
  "clippy.toml",
  "deploy/docker/binary.Dockerfile",
  "deploy/docker/runtime.Dockerfile",
  "deploy/docker/rust-builder.Dockerfile",
  "deploy/docker/sources.sh",
  "rust-toolchain.toml",
  "rustfmt.toml",
];
const IGNORED = ["/target", "/.palantarr", "/.cargo/local.toml", "/node_modules", "/results"];

/** A top-level table of `toml`, its heading included, up to the next. */
function table(toml, name) {
  const start = toml.indexOf(`\n[${name}]\n`) + 1;
  if (!start) throw new Error(`no [${name}]`);
  const end = toml.indexOf("\n[", start);
  return `${toml.slice(start, end === -1 ? undefined : end).trimEnd()}\n`;
}

/** The names a manifest takes from its workspace. */
const inherited = (manifest) => [...manifest.matchAll(/^([A-Za-z0-9_-]+)(?:\.workspace *= *true| *= *\{.*\bworkspace *= *true)/gm)].map((m) => m[1]);

/** The workspace's dependencies its `manifests` use, each under its comment;
 *  palantarr's by path when it moves, else as `shared` writes it. */
export function dependencyTable(root, manifests, moved, shared) {
  const used = new Set(manifests.flatMap(inherited));
  const out = [];
  let comments = [];
  for (const line of table(root, "workspace.dependencies").split("\n").slice(1)) {
    const name = /^([A-Za-z0-9_-]+) *=/.exec(line)?.[1];
    if (!name) comments.push(line);
    else {
      const version = /version = "([^"]+)"/.exec(line)?.[1];
      if (used.has(name)) out.push(...comments, name.startsWith("palantarr-") && !moved.has(name) ? shared(name, version) : line);
      comments = [];
    }
  }
  return `[workspace.dependencies]\n${out.join("\n")}\n`;
}

/** The names `manifests` take that no registry has: by git, always. */
const byGit = (manifests, own) => {
  const all = packages();
  return new Set(manifests.flatMap(inherited).filter((n) => all[n]?.published === false && !own.has(n)));
};

function cargoToml({ plugins, tests, moves, repository, palantarr, commit }, manifests, members, version) {
  const root = read("Cargo.toml");
  const own = new Set([...plugins, ...tests, ...moves].map((p) => p.name));
  const unpublished = byGit(manifests, own);
  const at = commit ? `rev = "${commit}"` : `tag = "v${version}"`;
  const shared = (name, v) =>
    commit || unpublished.has(name) ? `${name} = { git = "${palantarr}", ${at}, version = "${v}" }` : `${name} = "${v}"`;
  const defaults = tests.map((t) => t.folder).filter((t) => root.match(/^default-members = \[(.*)\]$/m)[1].includes(`"${t}"`));
  const kinds = members.filter((m) => m !== "tests").map((m) => `${m}/*`);
  const quoted = (l) => l.map((m) => `"${m}"`).join(", ");
  const profiles = root.slice(root.lastIndexOf("\n\n", root.indexOf("\n[profile.")) + 2);
  return [
    `[workspace]\nresolver = "3"\nmembers = [${quoted(members.map((m) => `${m}/*`))}]\n${tests.length ? `# The live tests need Docker: by name.\ndefault-members = [${quoted([...kinds, ...defaults])}]\n` : ""}`,
    swap(table(root, "workspace.package"), /^repository = .*$/m, `repository = "${repository}"`),
    table(root, "workspace.lints.clippy"),
    `# palantarr's own crates${commit ? ", each at the one commit check.sh and ci.yml name too" : ""}.\n${dependencyTable(root, manifests, own, shared)}`,
    profiles,
  ].join("\n");
}

/** The registry's index with `ids` alone, their sources in `repository`. */
export function index(text, ids, home, repository) {
  const [head, ...entries] = text.split(/^(?= {2}- id: )/m);
  const kept = entries.filter((e) => ids.includes(/id: (\S+)/.exec(e)[1]));
  const raw = (url) => url.replace("https://github.com/", "https://raw.githubusercontent.com/");
  const moved = (s) => s.replaceAll(`${home}/tree/`, `${repository}/tree/`).replaceAll(`${home}/blob/`, `${repository}/blob/`).replaceAll(`${raw(home)}/`, `${raw(repository)}/`);
  return `${swap(head, `source_repository: ${home}\n`, `source_repository: ${repository}\n`)}${kept.map(moved).join("").trimEnd()}\n`;
}

/** `text` with the images and components of the plugins `ids` where
 *  `folder`'s are published, not palantarr's own. */
export const publishedIn = (folder, ids, text) =>
  text.replace(/ghcr\.io\/palantarr\/images\/palantarr-plugin-([a-z0-9-]+)/g, (whole, name) =>
    ids.includes(name) || ids.includes(name.replace(/-wasm$/, "")) ? whole.replace("/images/", `/${folder}/`) : whole);

/** A plugin repository's index signed as its builds are: by palantarr's
 *  workflow at a commit (`@*` is no ref), for the repository itself. */
const signedByCommit = (index) =>
  swap(index, /^( {2}identity: \S+\/images\.yml)@\S+$/m, "$1@*");

/** What runs the plugins' browser specs: the kit's config, and the packages
 *  they import, palantarr's at the pinned commit (or its published ones). */
function browserSpecs({ plugins, moves, commit }, listed) {
  const specs = listed.filter((f) => /^plugins\/[^/]+\/e2e\/.*\.mjs$/.test(f));
  const with_ = plugins.map((p) => p.folder).filter((f) => specs.some((s) => s.startsWith(`${f}/`)));
  if (!with_.length) return null;
  const kits = new Map(files().filter((f) => /^crates\/[^/]+\/e2e\/package\.json$/.test(f)).map((f) => [JSON.parse(read(f)).name, dirname(f)]));
  const imported = new Set(["@palantarr/e2e", ...specs.flatMap((f) => [...read(f).matchAll(/^import [^'"]*['"](@palantarr\/[^'"/]+)/gm)].map((m) => m[1]))]);
  const at = (name) => {
    const folder = kits.get(name);
    if (moves.some((m) => folder.startsWith(`${m.folder}/`))) return `file:${folder}`;
    return commit ? `file:.palantarr/${folder}` : JSON.parse(read(`${folder}/package.json`)).version;
  };
  const runner = JSON.parse(read("tests/e2e/package.json")).devDependencies["@playwright/test"];
  const devDependencies = Object.fromEntries([...[...imported].sort().map((n) => [n, at(n)]), ["@playwright/test", runner]]);
  const projects = with_.map((f) => `    { name: '${basename(f)}', testDir: '${f}/e2e' },\n`).join("");
  return {
    "package.json": `${JSON.stringify({ private: true, type: "module", devDependencies }, null, 2)}\n`,
    "playwright.config.mjs": `// The plugins' browser specs, against the stack at E2E_BASE_URL.
import { stackConfig } from '@palantarr/e2e/config';

export default stackConfig({
  projects: [
${projects}  ],
});
`,
  };
}

/** A file of tools/lift/ with its `@NAME@`s filled in. */
const template = (file, values) =>
  read(`tools/lift/${file}`).replace(/@([A-Z]+)@/g, (_, name) => {
    if (!(name in values)) throw new Error(`${file}: no ${name}`);
    return values[name];
  });

/** The files that aren't the plugins' or crates' own, by path. */
function around(lifted, listed, manifests) {
  const { plugins, tests, moves, name, home, palantarr, repository, commit } = lifted;
  const folders = plugins.map((p) => basename(p.folder));
  const members = [...(moves.length ? ["crates"] : []), "plugins", ...(tests.length ? ["tests"] : [])];
  // One images.yml signs for publishes its own; any other only checks.
  const folder = commit && repositories()[new URL(repository).pathname.slice(1)];
  const placed = (text) => (folder ? publishedIn(folder, folders, text) : text);
  const ours = index(read("registry/index.yaml"), folders, home, repository);
  const registry = folder ? signedByCommit(placed(ours)) : ours;
  const version = /^version = "([^"]+)"$/m.exec(table(read("Cargo.toml"), "workspace.package"))[1];
  const values = { NAME: name, HOME: home, PALANTARR: palantarr, WORKFLOWS: home.replace(/^https?:\/\/[^/]+\//, ""), COMMIT: commit ?? `v${version}` };
  const attributes = read(".gitattributes").split("\n").filter((l) => !l.startsWith("plugins/") || folders.includes(l.split("/")[1]));
  const text = {
    ".cargo/config.toml": `# Local, uncommitted settings: \`bash check.sh local <palantarr's folder>\`.\ninclude = [{ path = "local.toml", optional = true }]\n\n# palantarr's crates are fetched as git is set up to: a login is git's, never Cargo.lock's.\n[net]\ngit-fetch-with-cli = true\n\n${read(".cargo/config.toml")}`,
    ".dockerignore": `${read(".dockerignore").trimEnd()}\n.palantarr\nnode_modules\n`,
    ".gitattributes": attributes.join("\n"),
    ".github/workflows/ci.yml": `${template("ci.yml", values)}${folder ? template("publish.yml", values) : ""}`,
    ".gitignore": `${IGNORED.join("\n")}\n`,
    "Cargo.lock": read("Cargo.lock"),
    "Cargo.toml": cargoToml(lifted, manifests, members, version),
    "README.md": template("README.txt", values),
    "check.sh": template("check.sh", values),
    "deny.toml": commit || byGit(manifests, new Set([...plugins, ...tests].map((p) => p.name))).size ? swap(read("deny.toml"), "allow-git = []", `allow-git = ["${palantarr}"]`) : read("deny.toml"),
    "deploy/docker/workspace-build.Dockerfile": workspaceBuild(basename(repository)),
    "deploy/docker/workspace-build.Dockerfile.dockerignore": dockerignore(tests.map((t) => t.folder)),
    "docker-bake.hcl": folder ? swap(bake(folders), "ghcr.io/palantarr/images/", `ghcr.io/palantarr/${folder}/`) : bake(folders),
    "registry/index.yaml": registry,
    ...browserSpecs(lifted, listed),
    ...Object.fromEntries(plugins.map((p) => `${p.folder}/values.yaml`).filter((f) => folder && listed.includes(f)).map((f) => [f, placed(read(f))])),
  };
  const pictures = [...registry.matchAll(/^ {4,6}(?:icon:|- src:) ((?:icons|screenshots)\/\S+)$/gm)].map((m) => `registry/${m[1]}`);
  return { text, copied: [...COPIED, ...new Set(pictures)] };
}

/** The files git has in `folders` of the repository `at` that aren't in
 *  `out`, whole. */
export function uncopied(folders, out, at = repo) {
  const size = (root, path) => statSync(join(root, path), { throwIfNoEntry: false })?.size;
  return lsFiles(at, "--cached", "--", ...folders).filter((f) => (size(out, f) ?? -1) !== size(at, f));
}

/** The environment in which git fetches `url` from the repository `at`. */
export const fetchedFrom = (at, url) => ({
  GIT_CONFIG_COUNT: "1",
  GIT_CONFIG_KEY_0: `url.${pathToFileURL(at)}.insteadOf`,
  GIT_CONFIG_VALUE_0: url,
});

/** Cuts `out`'s Cargo.lock to its own, naming palantarr's address but
 *  reading it here: no login, nor a commit that's pushed. */
export function lock(out, palantarr) {
  const env = { ...process.env, ...fetchedFrom(repo, palantarr) };
  execFileSync("cargo", ["metadata", "--format-version", "1"], { cwd: out, env, stdio: ["ignore", "ignore", "inherit"] });
}

/** Writes the lifted repository to `lifted.out`; how many files it copied. */
export function write(lifted) {
  const own = [...lifted.plugins, ...lifted.tests, ...lifted.moves].map((p) => `${p.folder}/`);
  const listed = files().filter((f) => own.some((o) => f.startsWith(o)));
  const manifests = own.map((o) => read(`${o}Cargo.toml`));
  const { text, copied } = around(lifted, listed, manifests);
  const at = (path) => {
    const to = join(lifted.out, path);
    mkdirSync(dirname(to), { recursive: true });
    return to;
  };
  for (const file of [...listed, ...copied]) copyFileSync(join(repo, file), at(file));
  const left = uncopied(own, lifted.out);
  if (left.length) throw new Error(`${left.length} files weren't copied:\n${left.join("\n")}`);
  for (const [path, body] of Object.entries(text)) writeFileSync(at(path), body);
  return listed.length + copied.length;
}
