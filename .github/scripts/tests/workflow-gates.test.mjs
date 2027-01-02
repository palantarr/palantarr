// What the workflows publish has passed every check first, and a run that
// signs isn't cancelled halfway: run with
// `node --test .github/scripts/tests/*.test.mjs`.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { PROOF } from "../built-on-main.mjs";
import { repositories } from "../lib/repositories.mjs";
import { jobs } from "../lib/workflow.mjs";
import "../lib/own-git.mjs";

const read = (f) => fs.readFileSync(`.github/workflows/${f}`, "utf8");

/** Every job `name` waits for, directly or through another. */
function upstream(all, name, seen = new Set()) {
  for (const n of all[name].needs) {
    if (!seen.has(n)) {
      seen.add(n);
      upstream(all, n, seen);
    }
  }
  return seen;
}

test("jobs are read with their needs and write rights", () => {
  const yaml = "on: push\njobs:\n  a:\n    runs-on: x\n  b:\n    needs: [a]\n    permissions:\n      contents: read\n      packages: write\n";
  const j = jobs(yaml);
  assert.deepEqual(j.a.needs, []);
  assert.deepEqual(j.b.needs, ["a"]);
  assert.deepEqual(j.b.writes, ["packages"]);
});

test("the Linux app is built one way, the script's", () => {
  const all = jobs(read("ci.yml"));
  assert.match(all["linux-app"].text, /run: \.\/palantarr\.sh linux$/m);
  assert.doesNotMatch(all["desktop-apps"].text, /ubuntu|webkit2gtk/);
});

test("a release's apps say its version, and carry its index, pinned to its own plugins", () => {
  const all = jobs(read("ci.yml"));
  const index = all["release-index"];
  assert.ok(index, "a job pins the index");
  assert.ok(index.needs.includes("stamped-images"), "once every image it names is pushed");
  assert.match(index.text, /pin-digests\.mjs --index registry\/index\.yaml "\$\{GITHUB_REF_NAME#v\}" >/);
  for (const name of ["android", "linux-app", "desktop-apps"]) {
    const { needs, text } = all[name];
    assert.ok(needs.includes("release-index"), name);
    assert.ok(!needs.includes("release"), `${name} is built beside the stack checks; release-apps waits for both`);
    const steps = text.slice(text.indexOf("actions/checkout@"));
    const carried = steps.search(/name: registry-index\n\s+path: registry\n/);
    const built = steps.search(/palantarr\.sh (linux|android)|tauri-apps\/tauri-action@/);
    assert.ok(carried > 0 && carried < built, `${name} has it before it builds`);
    assert.match(text, /PALANTARR_VERSION/, name);
    assert.match(text, /PALANTARR_COMMIT: \$\{\{ github\.sha \}\}/, name);
  }
  // Built in a container, which is given them.
  assert.match(fs.readFileSync("palantarr.sh", "utf8"), /^linux\(\) \{[\s\S]*?desktop\/linux\/in-image\.sh[\s\S]*?^\}/m);
  assert.match(fs.readFileSync("desktop/linux/in-image.sh", "utf8"), /-e PALANTARR_VERSION -e PALANTARR_COMMIT/);
  assert.match(fs.readFileSync("palantarr.sh", "utf8"), /^android\(\) \{[\s\S]*?-e PALANTARR_VERSION -e PALANTARR_COMMIT[\s\S]*?^\}/m);
});

test("every job that pushes, signs or releases waits for every check", () => {
  const all = jobs(read("ci.yml"));
  const checks = ["rust", "supply-chain", "web", "charts"];
  const missing = [];
  for (const [name, job] of Object.entries(all)) {
    // A pull request's build is granted nothing to write.
    if (!job.writes.length) continue;
    const before = upstream(all, name);
    for (const c of checks) if (!before.has(c)) missing.push(`${name} doesn't wait for ${c}`);
  }
  assert.deepEqual(missing, []);
});

test("a chart that can't be pushed says why, and none is left unsigned", () => {
  const { text } = jobs(read("ci.yml"))["publish-charts"];
  assert.match(text, /helm push .*\|\| \{ echo "\$out"; exit 1; \}/);
  assert.match(text, /\[ -n "\$digest" \] \|\| \{ .*exit 1; \}/);
});

test("the stack check runs alone, on images already published, as a release runs it", () => {
  const { stack } = jobs(read("stack.yml"));
  assert.match(read("stack.yml"), /^on:\n  workflow_dispatch:/m);
  assert.deepEqual(stack.writes, []);
  assert.match(stack.text, /\[\[ "\$TAG" =~ \^\[/, "the tag is checked, and no script of its own");
  assert.match(stack.text, /\.\/palantarr\.sh verify$/m);
  const release = jobs(read("ci.yml"))["chart-stack"];
  assert.match(release.text, /\.\/palantarr\.sh verify$/m);
  for (const { text } of [stack, release]) assert.match(text, /PALANTARR_HTTP_PORT: "\d{4}"/, "a port a runner's user may listen on");
});

test("the images' compile runs beside the tests, not after them", () => {
  const { workspace, images, build } = jobs(read("ci.yml"));
  assert.deepEqual(workspace.needs, ["changes", "built-on-main"], "it fills a cache, and publishes nothing");
  assert.deepEqual(workspace.writes, []);
  for (const job of [images, build]) assert.ok(job.needs.includes("rust"), "what comes of it waits for the tests");
});

test("only a pull request's run is cancelled by a newer one: main's signs what it pushed", () => {
  const ci = read("ci.yml");
  assert.match(ci, /^\s*cancel-in-progress: \$\{\{ github\.event_name == 'pull_request' \}\}\s*$/m);
});

test("Pages publishes main only, whoever dispatches it", () => {
  const { site, deploy } = jobs(read("pages.yml"));
  assert.match(site.text, /^    if: github\.ref == 'refs\/heads\/main' &&/m);
  assert.deepEqual(deploy.needs, ["site"]);
  assert.doesNotMatch(deploy.text, /^    if:/m, "skipped or failed, nothing is deployed");
});

test("Pages publishes a demo only once its browser specs pass, all of them", () => {
  const { site } = jobs(read("pages.yml"));
  const at = (what) => site.text.search(what);
  const specs = at(/^        run: bash tests\/e2e\/static\.sh demo$/m);
  assert.ok(at(/demo-media\.mjs/) < specs, "with what the demo opens there");
  assert.ok(specs < at(/upload-pages-artifact/), "before the site is uploaded");
  assert.doesNotMatch(site.text, /continue-on-error/);
});

test("the live tests' input is a test's name, checked, never cargo's arguments", () => {
  const e2e = read("e2e-integration.yml");
  assert.doesNotMatch(e2e, /\$TEST_FILTER|test_filter/);
  assert.match(e2e, /\[\[ "\$TEST" =~ \^\[a-z0-9_\]\*\$ \]\]/);
  assert.match(e2e, /\$\{TEST:\+--test "\$TEST"\}/);
  assert.equal([...e2e.matchAll(/cargo test --locked --no-fail-fast \$\(live_tests\) /g)].length, 2, "every live package, both runs");
});

test("a release's charts are the ones its stack check installed", () => {
  const all = jobs(read("ci.yml"));
  const packaged = all["package-charts"];
  assert.ok(packaged, "a job packages the charts");
  assert.match(packaged.text, /helm package/);
  assert.match(packaged.text, /check-chart-pinned\.sh dist \\\n\s+"ghcr\.io\/[^"]+" "\$\{GITHUB_REF_NAME#v\}"/,
    "each pinned digest is the release's image's");
  assert.match(all["chart-stack"].text, /PALANTARR_IMAGES_TAG: \$\{\{ needs\.components\.outputs\.tag \}\}/, "the one verify runs");
  assert.ok(all["chart-stack"].needs.includes("package-charts"), "the stack check waits for the packages");
  assert.match(all["chart-stack"].text, /PALANTARR_CHART=/, "verify installs the packaged chart");
  const publish = all["publish-charts"];
  assert.ok(publish.needs.includes("public"), "nothing is released that only its owner can pull");
  assert.match(all.public.text, /check-public\.mjs/);
  assert.doesNotMatch(all.public.text, /login/, "asked signed out");
  assert.ok(publish.needs.includes("chart-stack"));
  assert.doesNotMatch(publish.text, /helm package|pin-digests/, "what's pushed isn't packaged again");
});

test("the stack checks run on a pull request that changes what deploys, and no other", () => {
  const all = jobs(read("ci.yml"));
  assert.match(all.changes.text, /deploy: \$\{\{ steps\.diff\.outputs\.deploy \}\}/);
  for (const name of ["chart-stack", "compose-stack"]) {
    const gate = all[name].text.match(/^    if: ([\s\S]*?)\n    needs:/m)?.[1] ?? "";
    assert.match(gate, /needs\.changes\.outputs\.deploy == 'true'/, `${name}: on a pull request that changes what deploys`);
  }
});

/** Whether a job of `yaml` may hold `right` (any, by default) to write: its
 *  own grant, or with none, the workflow's. A reusable workflow that says
 *  nothing holds whatever its caller grants, and never more; any other that
 *  says nothing has the repository's default, which may be to write. */
function mayWrite(yaml, job, right = "[a-z-]+") {
  const granted = job.text.match(/^    permissions:.*\n(?:      .*\n)*/m)?.[0];
  const said = granted ?? yaml.match(/^permissions:.*\n(?:  .*\n)*/m)?.[0] ?? "write-all";
  return new RegExp(`write-all|^\\s+${right}:\\s*write`, "m").test(said);
}

/** A job's text without its comments. */
const code = (job) => job.text.split("\n").filter((l) => !/^\s*#/.test(l)).join("\n");

test("no job that can sign compiles anything: a dependency's build script never holds the token", () => {
  const compiling = [];
  for (const f of fs.readdirSync(".github/workflows").filter((f) => f.endsWith(".yml"))) {
    const yaml = read(f);
    for (const [name, job] of Object.entries(jobs(yaml))) {
      if (mayWrite(yaml, job, "id-token") && /\bcargo\b/.test(code(job))) compiling.push(`${f}: ${name}`);
    }
  }
  assert.deepEqual(compiling, []);
});

/** What runs others' code: a compiler's or package manager's, a container's,
 *  or an action that builds. */
const BUILDS = /\b(cargo|rustup|npm|npx|pnpm|yarn|pip|gradlew?|xcodebuild)\b|palantarr\.sh|\bdocker\s+(run|build|buildx|compose)\b|static\.sh|Swatinem\/rust-cache@|taiki-e\/install-action@|tauri-apps\/tauri-action@|docker\/(build-push|bake)-action@/g;

/** Jobs that write and build, each with what it builds with, and why. */
const BUILD_AND_WRITE = {
  // It compiles in BuildKit's containers, which are given neither the token
  // nor the checkout's (.dockerignore leaves .git out), and pushes the
  // digests it then signs.
  "images.yml: images": ["docker/bake-action@"],
};

/** The scripts a job that writes may run: each builds nothing. */
const WRITERS_RUN = ["apps-listing.mjs", "compose-bundle.sh", "github-release.sh", "install-oras.sh", "pin-digests.mjs", "plugins.sh", "promote.mjs", "signed-version.sh"];

test("no job with a right to write builds: a dependency's code never holds a token that does", () => {
  const found = [];
  for (const f of fs.readdirSync(".github/workflows").filter((f) => /\.ya?ml$/.test(f))) {
    const yaml = read(f);
    for (const [name, job] of Object.entries(jobs(yaml))) {
      if (!mayWrite(yaml, job)) continue;
      const allowed = BUILD_AND_WRITE[`${f}: ${name}`] ?? [];
      for (const [what] of code(job).matchAll(BUILDS)) if (!allowed.includes(what)) found.push(`${f}: ${name} runs ${what}`);
      for (const [, script] of code(job).matchAll(/([\w-]+\.(?:sh|mjs|py))\b/g)) {
        if (!WRITERS_RUN.includes(script)) found.push(`${f}: ${name} runs ${script}`);
      }
    }
  }
  assert.deepEqual(found, []);
  assert.match(fs.readFileSync(".dockerignore", "utf8"), /^\.git$/m);
});

test("a job's right to write is its own, or its workflow's, or its caller's", () => {
  const may = (head, own = "") => {
    const yaml = `${head}jobs:\n  a:\n${own}    runs-on: x\n`;
    return mayWrite(yaml, jobs(yaml).a);
  };
  assert.equal(may("permissions:\n  contents: read\n"), false);
  assert.equal(may("permissions:\n  contents: read\n", "    permissions:\n      contents: write\n"), true);
  assert.equal(may("permissions:\n  pages: write\n"), true);
  assert.equal(may("permissions:\n  pages: write\n", "    permissions:\n      contents: read\n"), false);
  assert.equal(may("permissions: write-all\n"), true);
  assert.equal(may(""), true, "nothing said: the repository's default");
  assert.equal(may("on:\n  workflow_call:\n"), true, "its caller's");
  assert.equal(may("on:\n  workflow_call:\npermissions:\n  contents: read\n"), false, "its caller's, but for no more than it says");
});

test("a push to main skips nothing because something before it was skipped", () => {
  const all = jobs(read("ci.yml"));
  assert.ok(all.images.needs.includes("workspace"), "what the images are built from is compiled once for them all");
  const condition = (name) => all[name].text.match(/^    if: ?(.*\n(?:      .*\n)*)/m)?.[1] ?? "";
  // A release's own, and what waits for one, run only with all before them done.
  const released = (name) => (/refs\/tags\/v/.test(condition(name)) && !/\|\|/.test(condition(name))) || (!condition(name) && all[name].needs.some(released));
  for (const name of Object.keys(all)) {
    if (released(name)) continue;
    const before = [...upstream(all, name)].filter((n) => n !== name && /outputs|github\./.test(condition(n)));
    // Any of these in a condition stands in for the success of all before it.
    if (before.length) assert.match(condition(name), /(failure|cancelled|always)\(\)/, `${name} is skipped with any of ${before.join(", ")}`);
  }
});

test("what a build says of itself reaches the signing step short enough for an environment variable", () => {
  for (const [name, job] of Object.entries(jobs(read("images.yml")))) {
    if (!/outputs\.metadata/.test(code(job))) continue;
    // A plugin's provenance, pushed beside its image, is over the 128 KiB one may hold.
    assert.match(code(job), /BUILDX_METADATA_PROVENANCE: disabled/, name);
  }
});

/** What needs a right to write: pushing to the registry, and signing. */
const NEEDS = { packages: /registry: ghcr\.io[\s\S]*(push: |docker push|helm push|oras push)/, "id-token": /cosign sign|promote\.mjs/ };

test("a job that pushes or signs may, and so may each that calls its workflow", () => {
  let found = 0;
  const all = Object.fromEntries(fs.readdirSync(".github/workflows").filter((f) => /\.ya?ml$/.test(f)).map((f) => [f, read(f)]));
  for (const [f, yaml] of Object.entries(all)) {
    for (const [name, job] of Object.entries(jobs(yaml))) {
      for (const [right, needs] of Object.entries(NEEDS)) {
        if (!needs.test(code(job))) continue;
        found++;
        assert.ok(mayWrite(yaml, job, right), `${f}: ${name} has no ${right}: write`);
        if (!/^\s+workflow_call:/m.test(yaml)) continue;
        for (const [by, caller] of Object.entries(all)) for (const [n, j] of Object.entries(jobs(caller))) {
          if (!code(j).includes(`uses: ./.github/workflows/${f}`) || /github\.event_name == 'pull_request'/.test(code(j))) continue;
          assert.ok(mayWrite(caller, j, right), `${by}: ${n} calls ${f} without ${right}: write`);
        }
      }
    }
  }
  assert.ok(found >= 4, `${found} found`);
});

test("a release's apps are built without its token, and attached by a job that only hands them on", () => {
  const all = jobs(read("ci.yml"));
  for (const name of ["android", "linux-app", "desktop-apps"]) {
    const { text } = all[name];
    assert.match(text, /^    permissions:\n      contents: read\n    [a-z]/m, name);
    assert.match(text, /actions\/checkout@.*\n\s+with:\n\s+persist-credentials: false\n/, `${name}: no token in .git/config`);
    assert.doesNotMatch(code(all[name]), /secrets\.|github\.token/, name);
    assert.match(text, /actions\/upload-artifact@[\s\S]*if-no-files-found: error/, name);
  }
  const attach = all["release-apps"];
  assert.deepEqual(attach.needs, ["release", "android-sign", "linux-app", "desktop-apps"]);
  // What it takes is by the artifact's name: each of them gives one.
  const [, pattern] = /pattern: (\S+)\*/.exec(attach.text);
  for (const name of attach.needs.slice(1)) assert.match(all[name].text, new RegExp(`name: ${pattern}`), `${name}'s is attached`);
  assert.deepEqual([...code(attach).matchAll(/uses: ([^@]+)@/g)].map((m) => m[1]), ["actions/download-artifact"], "not even a checkout");
});

test("the phone app's every release has the one key, which nothing built can read", () => {
  const all = jobs(read("ci.yml"));
  const sign = all["android-sign"];
  const held = Object.entries(all).filter(([, job]) => /ANDROID_KEYSTORE/.test(code(job))).map(([name]) => name);
  assert.deepEqual(held, ["android-sign"]);
  assert.deepEqual([...code(sign).matchAll(/uses: ([^@]+)@/g)].map((m) => m[1]), ["actions/download-artifact", "actions/upload-artifact"], "no checkout");
  assert.match(sign.text, /KEY: [0-9a-f]{64}$/m);
  assert.match(sign.text, /grep -q "certificate SHA-256 digest: \$KEY" certs \|\| \{ .*exit 1; \}/, "another key is refused");
});

test("images.yml signs only the builds of the repositories it names, each to packages of its own, whoever calls it", () => {
  const signing = Object.entries(jobs(read("images.yml"))).filter(([, job]) => /cosign-installer@/.test(code(job)));
  assert.deepEqual(signing.map(([name]) => name), ["images", "wasm-plugins", "promote"]);
  for (const [name, job] of signing) {
    const guard = code(job).search(/!fromJSON\(env\.IMAGES_OF\)\[github\.repository\]/);
    assert.ok(guard > 0, `${name} refuses another repository's build`);
    assert.ok(guard < code(job).indexOf("actions/checkout@"), `${name} refuses before it checks anything out`);
  }
  const named = repositories();
  assert.equal(named["palantarr/palantarr"], "images");
  assert.equal(new Set(Object.values(named)).size, Object.keys(named).length, "no two share packages");
  const groups = Object.keys(JSON.parse(fs.readFileSync("tools/lift-groups.json", "utf8")).groups);
  assert.deepEqual(Object.keys(named).slice(1), groups.map((g) => `palantarr/palantarr-${g}`), "its plugin repositories, no other");
});

test("a plugin repository's release is written by a job that builds nothing, once all of it can be pulled", () => {
  const { public: pulled, release, ...others } = jobs(read("lifted-publish.yml"));
  assert.deepEqual(Object.keys(others), []);
  assert.deepEqual([pulled.writes, release.writes, release.needs], [[], ["contents"], ["public"]]);
  assert.doesNotMatch(code(release), /cargo|npm|bake/);
});

test("every signature binds a version: a release's, or main-<commit>", () => {
  const images = read("images.yml");
  const signs = images.match(/cosign sign .*/g);
  assert.equal(signs.length, 2, "the images and the Wasm components");
  for (const sign of signs) {
    assert.match(sign, /cosign sign --yes -a "org\.opencontainers\.image\.version=\$\{version\}" /);
  }
  // The third is promote.mjs's, which signs with it (promote.test.mjs).
  assert.equal(images.match(/version="\$\(bash "\$SCRIPTS\/signed-version\.sh"\)"/g).length, 3);

  const sha = "0123456789abcdef0123456789abcdef01234567";
  assert.equal(signedVersion("refs/heads/main", sha), `main-${sha}`);
  for (const ref of ["refs/heads/feature", "refs/pull/7/merge", "refs/tags/latest"]) {
    assert.throws(() => signedVersion(ref, sha), ref);
  }
});

/** signed-version.sh's answer for `ref` at commit `sha`, run in `cwd`
 *  (this checkout by default); throws when it refuses. */
function signedVersion(ref, sha, cwd = process.cwd()) {
  const env = { ...process.env, GITHUB_REF: ref, GITHUB_REF_NAME: ref.split("/").pop(), GITHUB_SHA: sha };
  const script = path.resolve(".github/scripts/signed-version.sh");
  return execFileSync("bash", [script], { cwd, env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
}

test("a release signs only a vX.Y.Z tag on a commit main has", () => {
  // An origin with main, a release tag on it, and one off it; each tag's
  // build a shallow clone of its tag, as actions/checkout makes.
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "signed-version-"));
  const env = { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.invalid",
    GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.invalid" };
  const git = (cwd, ...args) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  const origin = path.join(dir, "origin");
  fs.mkdirSync(origin);
  git(origin, "init", "-q", "-b", "main");
  const commit = (m) => git(origin, "commit", "-q", "--allow-empty", "-m", m);
  fs.writeFileSync(path.join(origin, "Cargo.toml"), '[workspace.package]\nversion = "1.2.0"\n');
  git(origin, "add", "Cargo.toml");
  commit("one");
  commit("two");
  for (const t of ["v1.2.0", "v1.3.0", "vtest", "v1.2.0-rc.1"]) git(origin, "tag", t);
  commit("three");
  git(origin, "checkout", "-q", "-b", "side", "HEAD~2");
  commit("off main");
  git(origin, "tag", "v9.0.0");
  git(origin, "checkout", "-q", "main");
  const build = (tag) => {
    const work = path.join(dir, tag);
    git(dir, "clone", "-q", "--depth", "1", "--branch", tag, `file://${origin.replaceAll("\\", "/")}`, work);
    return [git(work, "rev-parse", "HEAD"), work];
  };
  try {
    const release = build("v1.2.0");
    assert.equal(signedVersion("refs/tags/v1.2.0", ...release), "1.2.0");
    assert.throws(() => signedVersion("refs/tags/v1.2.0/x", ...release), "a tag past its version");
    assert.throws(() => signedVersion("refs/tags/v9.0.0", ...build("v9.0.0")), "a tag off main");
    assert.throws(() => signedVersion("refs/tags/v1.3.0", ...build("v1.3.0")), "a tag that isn't Cargo.toml's version");
    for (const tag of ["vtest", "v1.2.0-rc.1"]) {
      assert.throws(() => signedVersion(`refs/tags/${tag}`, ...build(tag)), tag);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a tag off main pushes nothing: the images job refuses before it builds", () => {
  const { images } = jobs(read("images.yml"));
  const steps = code(images);
  const guard = steps.search(/run: bash "\$SCRIPTS\/signed-version\.sh" >\/dev\/null/);
  assert.ok(guard > 0, "the images job checks what it would sign first");
  assert.ok(guard < steps.indexOf("docker/bake-action@"), "before it builds and pushes");
});

test("a deployed stack is tried at a release, and otherwise only for a change to what deploys", () => {
  const all = jobs(read("ci.yml"));
  for (const name of ["chart-stack", "compose-stack"]) {
    const when = all[name].text.match(/^    if: >-\n((?:      .*\n)+)/m)[1].replace(/\s+/g, " ");
    assert.match(when, /\(startsWith\(github\.ref, 'refs\/tags\/v'\) \|\| needs\.changes\.outputs\.deploy == 'true'\)/, name);
    assert.doesNotMatch(when, /event_name/, `${name}: a push is no different from a pull request`);
  }
});

/** A job's condition, on one line. */
const when = (job) => job.text.match(/^    if: (?:>-\n)?((?:.*\n)(?:      .*\n)*)/m)?.[1].replace(/\s+/g, " ").trim() ?? "";

test("a release publishes main's build only once main's run tested it in full and published it", () => {
  const all = jobs(read("ci.yml"));
  const proof = all[PROOF];
  for (const n of ["rust", "rust-windows", "supply-chain", "web", "charts", "images", "public"]) {
    assert.ok(proof.needs.includes(n), `${PROOF} waits for ${n}`);
  }
  for (const n of proof.needs) assert.ok(when(proof).includes(`needs.${n}.result == 'success'`), `${n} ran, and passed`);
  assert.match(when(proof), /github\.ref == 'refs\/heads\/main' && needs\.changes\.outputs\.full == 'true'/, "with nothing narrowed");
  const built = all["built-on-main"];
  assert.match(code(built), /signed-version\.sh[\s\S]*built-on-main\.mjs "\$GITHUB_REPOSITORY" "\$GITHUB_SHA"/);
  assert.match(code(all.images), /promote: \$\{\{ needs\.built-on-main\.outputs\.promote == 'true' \}\}/);
  assert.match(when(all.images), /outputs\.promote == 'true' \|\| \(needs\.rust\.result == 'success' && needs\.rust-windows\.result == 'success'/,
    "or its own run's tests passed");
});

test("what main built and tested isn't built or tested again for its release", () => {
  const all = jobs(read("ci.yml"));
  for (const name of ["rust-parts", "rust", "rust-windows", "workspace"]) {
    assert.ok(all[name].needs.includes("built-on-main"), name);
    assert.match(when(all[name]), /needs\.built-on-main\.outputs\.promote != 'true'/, name);
  }
  const images = jobs(read("images.yml"));
  for (const name of ["images", "wasm-build", "wasm-plugins"]) assert.match(when(images[name]), /!inputs\.promote/, name);
  assert.equal(when(images.promote), "inputs.promote");
});

test("a release's job runs only once each it needs ran and passed, a skipped one being neither", () => {
  const all = jobs(read("ci.yml"));
  for (const name of ["stamped-images", "release-index", "package-charts", "publish-charts", "android-sign", "release", "linux-app", "desktop-apps"]) {
    assert.match(when(all[name]), /!failure\(\) && !cancelled\(\) && [\s\S]*startsWith\(github\.ref, 'refs\/tags\/v'\)/, name);
    for (const n of all[name].needs) assert.ok(when(all[name]).includes(`needs.${n}.result == 'success'`), `${name} waits for ${n} to pass`);
  }
});

test("main's images are tagged by commit and a release's aren't: that tag goes on naming main's build", () => {
  const images = jobs(read("images.yml"));
  assert.match(images.images.text, /type=sha,enable=\$\{\{ !startsWith\(github\.ref, 'refs\/tags\/'\) \}\}/);
  assert.match(images["wasm-plugins"].text, /tag="main,sha-\$\{GITHUB_SHA::7\}"/, "the Wasm components too");
});

test("no build needs one registry to be up, nor takes a scanner that moved", () => {
  for (const f of fs.readdirSync(".github/workflows").filter((f) => /\.ya?ml$/.test(f))) {
    const yaml = read(f);
    const builders = yaml.split(/^(?=\s*- )/m).filter((step) => step.includes("docker/setup-buildx-action@"));
    for (const step of builders) assert.match(step, /\[registry\."docker\.io"\]\n\s+mirrors = \["mirror\.gcr\.io"\]/, `${f}: a builder that asks Docker Hub alone`);
    assert.doesNotMatch(yaml, /^\s+sbom: (?!generator=\S+@sha256:[0-9a-f]{64}$)/m, `${f}: an SBOM's scanner not pinned by digest`);
  }
});

// rustup installs the pinned toolchain when cargo is first asked for
// anything: two at once (tests side by side) break each other's.
test("a job that asks cargo for anything has a toolchain first", () => {
  // Those that don't, or ask it one thing at a time.
  const asks = /^(?!\s*#).*(\bci\.sh (?!charts\b|supply-chain\b|rust-scores\b)|code-changed\.sh|\bcargo (build|test|run|check|clippy|metadata)\b)/m;
  let found = 0;
  for (const f of fs.readdirSync(".github/workflows")) {
    for (const [name, { text }] of Object.entries(jobs(read(f)))) {
      const at = text.search(asks);
      if (at < 0) continue;
      found += 1;
      const before = text.slice(0, at);
      assert.ok(/rustup toolchain install/.test(before) || /^\s+RUSTUP_TOOLCHAIN: stable$/m.test(text), `${f}: ${name}`);
    }
  }
  assert.ok(found > 5, "the jobs are found");
});

// In a job's `if`, `needs.*` is also the jobs its own needs waited for, one
// skipped on purpose among them (GitHub's, found by trying: the needs a
// step reads are only its own).
test("a job's condition names the results it's about", () => {
  for (const f of fs.readdirSync(".github/workflows")) {
    for (const [name, job] of Object.entries(jobs(read(f)))) assert.doesNotMatch(when(job), /needs\.\*/, `${f}: ${name}`);
  }
});

/** Each job's result, as GitHub decides who runs, all that run passing:
 *  `github` its context, `outputs` what the jobs say. */
function run(all, github, outputs) {
  const result = {};
  const of = (name) => (result[name] ??= ran(name) ? "success" : "skipped");
  const ran = (name) => {
    all[name].needs.forEach(of);
    const needs = Object.fromEntries(all[name].needs.map((n) => [n, { result: of(n), outputs: (of(n) === "success" && outputs[n]) || {} }]));
    const said = when(all[name]).replace(/^\$\{\{|\}\}$/g, "").trim();
    // Without a word on how the others ended, every one before it passed.
    const all_passed = [...upstream(all, name)].every((n) => of(n) === "success");
    if (!said) return all_passed;
    const js = said.replace(/\bneeds\.([\w-]+)\.(result|outputs\.(\w+))/g, (_, n, what, output) =>
      (output ? `needs[${JSON.stringify(n)}].outputs.${output}` : `needs[${JSON.stringify(n)}].result`));
    const yes = new Function("needs", "github", "startsWith", "failure", "cancelled", "always", "success", `return (${js})`)(
      needs, github, (s, start) => s.startsWith(start), () => false, () => false, () => true, () => all_passed);
    return !!yes && (/\b(failure|cancelled|always|success)\(\)/.test(said) || all_passed);
  };
  Object.keys(all).forEach(of);
  return Object.keys(all).filter((n) => result[n] === "success");
}
const everything = { code: "true", rust: "true", charts: "true", mobile: "true", deploy: "true", full: "true", crates: "all", parts: "[]" };

test("a version's commit on main is vouched for, and its tag's run publishes all of the release", () => {
  const all = jobs(read("ci.yml"));
  const main = run(all, { ref: "refs/heads/main", event_name: "push" }, { changes: everything });
  assert.ok(main.includes(PROOF), "main vouches for it");
  for (const name of ["release", "release-apps", "publish-charts", "stamped-images"]) assert.ok(!main.includes(name), `main: no ${name}`);
  const tag = { ref: "refs/tags/v1.2.3", event_name: "push" };
  const released = ["images", "stamped-images", "release-index", "package-charts", "publish-charts", "android-sign", "linux-app",
    "desktop-apps", "release", "release-apps", "release-apps-listing"];
  for (const promote of ["true", "false"]) {
    const ran = run(all, tag, { changes: everything, "built-on-main": { promote } });
    for (const name of released) assert.ok(ran.includes(name), `a tag, promote=${promote}: ${name}`);
    assert.equal(ran.includes("rust"), promote === "false", "tested again only when main's wasn't");
  }
  const narrowed = run(all, { ref: "refs/heads/main", event_name: "push" }, { changes: { ...everything, full: "false" } });
  assert.ok(!narrowed.includes(PROOF), "a commit tested in part isn't vouched for");
});
