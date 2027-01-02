// tools/lift-plugin.mjs: a group of plugins, or one, becomes a repository of
// its own: their code, manifests and Dockerfiles unchanged, building on
// palantarr's crates at one commit and checked by palantarr's own scripts.
// And nothing here keeps a group from lifting.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import "../lib/own-git.mjs";
import { fetchedFrom, uncopied } from "../../../tools/lift/write.mjs";
import { files, groupOf, members, outside, packages, plan, problems, read, repo, testsOf, tree } from "../../../tools/lift/groups.mjs";

const data = JSON.parse(read("tools/lift-groups.json"));
const listed = files();
const all = packages(listed);
const head = execFileSync("git", ["-C", repo, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();

/** Lifts `name` and hands `check` a reader of what it made. */
function lifted(name, flags, check) {
  const out = join(mkdtempSync(join(tmpdir(), "palantarr-lift-")), "it");
  try {
    const run = spawnSync(process.execPath, [join(repo, "tools", "lift-plugin.mjs"), name, out, ...flags], { encoding: "utf8" });
    assert.equal(run.status, 0, run.stderr);
    check((path) => readFileSync(join(out, path), "utf8").replace(/\r\n/g, "\n"), (path) => existsSync(join(out, path)), run.stdout);
  } finally {
    rmSync(dirname(out), { recursive: true, force: true });
  }
}

/** A made-up package. */
const pack = (folder, needs = [], published = true) => {
  const name = folder.startsWith("plugins/") ? `palantarr-plugin-${folder.slice(8)}` : `palantarr-${folder.split("/")[1]}`;
  return [name, { name, folder, published, needs: needs.map((n) => (n.startsWith("test:") ? { name: `palantarr-${n.slice(5)}`, test: true } : { name: `palantarr-${n}`, test: false })) }];
};

test("the crates only a group uses move with it; the rest are depended on, and what names them is said", () => {
  const made = Object.fromEntries([
    pack("crates/sdk"),
    pack("crates/server", ["sdk"]),
    pack("crates/own", ["sdk", "deeper"]),
    pack("crates/deeper"),
    pack("crates/both"),
    pack("crates/held"),
    pack("crates/holder", ["held"]),
    pack("plugins/a-kind", ["sdk", "own", "both", "held"]),
    pack("plugins/b-kind", ["sdk", "own"]),
    pack("plugins/other", ["both"]),
    pack("tests/stack", ["own"]),
  ]);
  const groups = { kinds: { plugins: ["*-kind"], crates: [] } };
  const p = plan(made, members(groups, "kinds", made));
  assert.deepEqual(p.moves.map((c) => [c.folder, c.by]), [["crates/deeper", ["own"]], ["crates/own", ["a-kind", "b-kind"]]]);
  assert.deepEqual(p.shared.map((c) => [c.folder, c.by]), [["crates/both", ["other"]], ["crates/held", ["holder"]], ["crates/sdk", ["server"]]]);
  assert.deepEqual(p.behind, [{ folder: "tests/stack", names: ["palantarr-own"] }]);
  assert.deepEqual(plan(made, members(groups, "kinds", made), ["stack"]).behind, [], "unless they're its own tests");
  assert.deepEqual(plan(made, members(groups, "a-kind", made)).moves, [], "a group of one");
});

test("a group that names a plugin has it, whatever pattern it fits", () => {
  const groups = { kinds: { plugins: ["*-kind"] }, few: { plugins: ["odd-kind"] } };
  assert.equal(groupOf(groups, "odd-kind"), "few");
  assert.equal(groupOf(groups, "a-kind"), "kinds");
  assert.equal(groupOf(groups, "shelf"), undefined, "it stays");
});

test("what would stop a group lifting is found: another's crate, the server, a plugin, a path outside", () => {
  const made = Object.fromEntries([
    pack("crates/server"),
    pack("crates/private", [], false),
    pack("crates/theirs"),
    pack("crates/ours"),
    pack("plugins/a", ["server", "private", "theirs", "plugin-b", "ours"]),
    pack("plugins/b"),
  ]);
  const groups = { one: { plugins: ["a"], crates: ["ours"] }, two: { plugins: ["b"], crates: ["theirs"] } };
  const text = { "plugins/a/src/lib.rs": 'include_str!("../../../web/x.js"); "../../../crates/ours/y"', "plugins/a/Dockerfile": "COPY registry/ /r/\nCOPY plugins/a/NOTICE /n\nCOPY --from=build /build/x /x\n" };
  const found = problems({ groups }, made, [...Object.keys(text), "web/x.js", "crates/ours/y", "registry/z"], (p) => text[p]);
  assert.deepEqual(found.map((f) => `${f.path}: ${f.needs}`).sort(), [
    "plugins/a/Cargo.toml: crates/private",
    "plugins/a/Cargo.toml: crates/server",
    "plugins/a/Cargo.toml: crates/theirs",
    "plugins/a/Cargo.toml: plugins/b",
    "plugins/a/Dockerfile: registry/",
    "plugins/a/src/lib.rs: web/x.js",
  ]);
  const there = tree(["plugins/a/ui/x.js", "plugins/b/ui/x.js"]);
  assert.deepEqual(outside("plugins/a/tests/x.mjs", "from '../ui/x.js'; '../../b/ui/x.js'; '../../../etc/passwd'", there), ["plugins/b/ui/x.js"]);
});

// CLAUDE.md, principles 2 and 11.
test("no plugin has gained what would stop its group lifting", () => {
  assert.deepEqual(problems(data, all, listed).map((p) => `${p.path}: ${p.needs} ${p.why}`), []);
});

test("each group's crates are those only it uses, as tools/lift-groups.json says", () => {
  for (const [name, { plugins, crates }] of Object.entries(data.groups)) {
    const folders = members(data.groups, name, all);
    for (const p of plugins.filter((p) => !p.startsWith("*"))) assert.ok(folders.includes(p), `${name}: ${p} is a plugin`);
    assert.deepEqual(plan(all, folders).moves.map((c) => c.folder.slice("crates/".length)), crates, `${name}'s crates (node tools/lift-plugin.mjs ${name})`);
  }
});

test("a lifted group's files come across unchanged, with its crates, its docs and its images", () => {
  lifted("integrations", [], (at, has, said) => {
    const crates = data.groups.integrations.crates;
    assert.match(said, new RegExp(`moves +crates/${crates[0]}: only `));
    for (const p of members(data.groups, "integrations", all)) {
      for (const file of ["Cargo.toml", "docs/README.md", "Dockerfile"]) assert.equal(at(`plugins/${p}/${file}`), read(`plugins/${p}/${file}`), `${p}'s ${file}`);
      assert.match(at("registry/index.yaml"), new RegExp(`^  - id: ${p}$`, "m"));
    }
    for (const c of crates) assert.equal(at(`crates/${c}/Cargo.toml`), read(`crates/${c}/Cargo.toml`));
    assert.ok(!has("crates/sdk") && !has("plugins/library"));
  });
});

/** palantarr's version, as an expression finds it. */
const version = read("Cargo.toml").match(/^version = "(.+)"$/m)[1].replaceAll(".", "\\.");

test("palantarr's crates are one commit's by git, or their published versions; none by a path outside", () => {
  lifted("radarr-integration", ["--palantarr", "https://git.example/pal/pal"], (at) => {
    const toml = at("Cargo.toml");
    assert.match(toml, new RegExp(`^palantarr-sdk = \\{ git = "https://git\\.example/pal/pal", rev = "${head}", version = "${version}" \\}$`, "m"));
    assert.match(toml, /^palantarr-arr-client = \{ git = /m, "others use it too");
    assert.match(toml, /^\[workspace\.lints\.clippy\]$/m);
    assert.match(toml, /^repository = "https:\/\/github\.com\/palantarr\/palantarr-radarr-integration"$/m);
    assert.doesNotMatch(toml, /^palantarr-plugin-|path =|^sqlx/m, "only what it uses");
    assert.match(at("deny.toml"), /allow-git = \["https:\/\/git\.example\/pal\/pal"\]/);
    assert.match(at(".github/workflows/ci.yml"), new RegExp(`uses: palantarr/palantarr/\\.github/workflows/lifted\\.yml@${head} #`), "the same commit");
    assert.match(at("check.sh"), /^palantarr=https:\/\/git\.example\/pal\/pal$/m);
  });
  lifted("radarr-integration", ["--published"], (at) => {
    assert.match(at("Cargo.toml"), new RegExp(`^palantarr-sdk = "${version}"$`, "m"));
    assert.match(at(".github/workflows/ci.yml"), new RegExp(`lifted\\.yml@v${version} #`));
    assert.match(at("deny.toml"), /allow-git = \[\]/);
  });
});

test("its images build on the same bases without the server, a private palantarr's login a secret mount", () => {
  lifted("integrations", [], (at, has) => {
    for (const base of ["rust-builder", "binary", "runtime"]) assert.equal(at(`deploy/docker/${base}.Dockerfile`), read(`deploy/docker/${base}.Dockerfile`));
    const build = at("deploy/docker/workspace-build.Dockerfile");
    assert.doesNotMatch(build, /palantarr-server|plugin-host|id=palantarr-workspace/);
    const fetching = build.split(/^(?=FROM |RUN )/m).filter((s) => /^RUN[^]*cargo (chef cook|build)/.test(s));
    assert.equal(fetching.length, 3);
    for (const run of fetching) assert.match(run, /^RUN --mount=type=secret,id=git,target=\/root\/\.gitconfig /);
    const bake = at("docker-bake.hcl");
    assert.doesNotMatch(bake, /crates\/server|web\/Dockerfile|"library"|module-files"/);
    assert.match(bake, /type=file,id=git,src=\$\{PALANTARR_GITCONFIG\}/);
    for (const [, file] of bake.matchAll(/dockerfile = "([^"$]+)"/g)) assert.ok(has(file), file);
  });
  const { crates, plugins } = data.groups.players;
  lifted("players", [], (at) => {
    assert.match(at("docker-bake.hcl"), /target "module-files" \{/, "a player's module is built with its files");
    assert.ok(crates.length && plugins.length);
  });
});

test("nothing that stays names a group's plugins, crates or tests", () => {
  for (const name of Object.keys(data.groups)) {
    assert.deepEqual(plan(all, members(data.groups, name, all), testsOf(data.groups, name)).behind, [], name);
  }
});

test("a group's tests go with it, palantarr's unpublished harness by git; the live ones run by name", () => {
  for (const [name, { tests }] of Object.entries(data.groups)) {
    lifted(name, ["--palantarr", "https://git.example/pal/pal", ...(name === "managers" ? ["--published"] : [])], (at, has) => {
      const toml = at("Cargo.toml");
      for (const t of tests) assert.equal(at(`tests/${t}/Cargo.toml`), read(`tests/${t}/Cargo.toml`), t);
      assert.deepEqual(JSON.parse(`[${/^default-members = \[(.*)\]$/m.exec(toml)[1]}]`).filter((m) => m.startsWith("tests/")), [`tests/${name}`]);
      assert.match(toml, /^palantarr-stack-tests = \{ git = "https:\/\/git\.example\/pal\/pal", (rev|tag) = /m);
      assert.match(at("deny.toml"), /allow-git = \["https:\/\/git\.example\/pal\/pal"\]/);
      const ignored = at("deploy/docker/workspace-build.Dockerfile.dockerignore");
      for (const [, kept] of ignored.matchAll(/^!(tests\/[^/]+)\/tests$/gm)) assert.ok(kept.includes("*") || has(kept), kept);
      assert.ok(!has("tests/stack"));
    });
  }
  lifted("radarr-integration", [], (at, has) => assert.ok(!has("tests"), "one plugin has no group's"));
});

test("what palantarr's harness reads of the repository it tests, a lifted group has", () => {
  const harness = listed.filter((f) => /^tests\/stack\/src\/.*\.rs$/.test(f)).map(read).join("\n");
  const wanted = [...harness.matchAll(/\brepo\(\)\s*\.join\("([^"]+)"\)/g)].map((m) => m[1]);
  assert.ok(wanted.length);
  for (const name of Object.keys(data.groups)) lifted(name, [], (_, has) => assert.deepEqual(wanted.filter((f) => !has(f)), [], name));
});

test("its part of the registry index names its own repository, with the icons and pictures it needs", () => {
  lifted("managers", ["--repository", "https://git.example/pal/managers"], (at, has) => {
    const index = at("registry/index.yaml");
    assert.match(index, /source_repository: https:\/\/git\.example\/pal\/managers$/m);
    assert.doesNotMatch(index, /palantarr\/palantarr\/(tree|blob|main)\//);
    const pictures = [...index.matchAll(/(?:icon|src): ((?:icons|screenshots)\/\S+)/g)].map((m) => m[1]);
    assert.ok(pictures.length);
    for (const p of pictures) assert.ok(has(`registry/${p}`), p);
  });
});

test("a plugin's browser specs import only packages and their own folder", () => {
  const strays = listed
    .filter((f) => /^plugins\/[^/]+\/e2e\/[^/]+\.mjs$/.test(f))
    .flatMap((f) => [...read(f).matchAll(/^import [^'"]*['"]([^'"]+)['"]/gm)].map((m) => `${f}: ${m[1]}`))
    .filter((s) => /: (\.\.)?\//.test(s));
  assert.deepEqual(strays, []);
});

test("browser specs come with what runs them: the kit's config, and its packages as cargo has the crates", () => {
  lifted("managers", [], (at) => {
    const runner = JSON.parse(read("tests/e2e/package.json")).devDependencies["@playwright/test"];
    assert.deepEqual(JSON.parse(at("package.json")).devDependencies, {
      "@palantarr/e2e": "file:.palantarr/crates/sdk/e2e",
      "@palantarr/manager-e2e": "file:crates/manager/e2e",
      "@playwright/test": runner,
    });
    const config = at("playwright.config.mjs");
    assert.match(config, /from '@palantarr\/e2e\/config'/);
    assert.match(config, /testDir: 'plugins\/palantarr-tv\/e2e'/);
  });
  lifted("radarr-integration", ["--published"], (at, has) => assert.ok(!has("package.json"), "none without specs"));
});

test("what a group needs is asked of the tool without lifting it", () => {
  const said = execFileSync(process.execPath, [join(repo, "tools", "lift-plugin.mjs"), "players"], { encoding: "utf8" });
  assert.match(said, /^players: \d+ plugins$/m);
  assert.match(said, /^ {2}depended +crates\/sdk: also /m);
  assert.notEqual(spawnSync(process.execPath, [join(repo, "tools", "lift-plugin.mjs"), "nothing-here"]).status, 0);
});

/** A repository of its own at a long path, holding `paths`, handed to `check`. */
function deep(paths, check) {
  const top = mkdtempSync(join(tmpdir(), "palantarr-deep-"));
  const at = join(top, "it");
  const git = (...args) => execFileSync("git", ["-C", at, "-c", "core.longpaths=true", ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  try {
    for (const path of paths) {
      mkdirSync(join(at, dirname(path)), { recursive: true });
      writeFileSync(join(at, path), path);
    }
    git("init", "-q");
    git("add", "-A");
    check(at, top);
  } finally {
    rmSync(top, { recursive: true, force: true });
  }
}

test("a file at a path longer than Windows' own limit is taken as any other", () => {
  const long = `plugins/a/${"a-folder-of-a-long-name/".repeat(12)}file.txt`;
  deep([long, "plugins/a/short.txt"], (at) => assert.deepEqual(files(at).sort(), [long, "plugins/a/short.txt"].sort()));
});

test("a file git has that wasn't copied is named, whatever kept it", () => {
  deep(["plugins/a/one.rs", "plugins/a/two.rs", "plugins/b/other.rs"], (at, top) => {
    const out = join(top, "out");
    mkdirSync(join(out, "plugins", "a"), { recursive: true });
    writeFileSync(join(out, "plugins", "a", "one.rs"), "plugins/a/one.rs");
    assert.deepEqual(uncopied(["plugins/a/"], out, at), ["plugins/a/two.rs"]);
    rmSync(join(at, "plugins", "a", "two.rs"));
    assert.deepEqual(uncopied(["plugins/a/"], out, at), ["plugins/a/two.rs"], "nor one that went from here");
    writeFileSync(join(out, "plugins", "a", "two.rs"), "cut sh");
    assert.deepEqual(uncopied(["plugins/a/"], out, at), ["plugins/a/two.rs"], "nor one cut short");
  });
});

test("palantarr's address is fetched from here, with no login asked", () => {
  deep(["a.txt"], (at) => {
    execFileSync("git", ["-C", at, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "one"]);
    const url = "https://palantarr.invalid/palantarr";
    const said = execFileSync("git", ["ls-remote", url, "HEAD"], { encoding: "utf8", env: { ...process.env, ...fetchedFrom(at, url) } });
    assert.match(said, /^[0-9a-f]{40}\tHEAD$/m);
  });
});
