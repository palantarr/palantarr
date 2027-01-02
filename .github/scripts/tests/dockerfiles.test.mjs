// The workspace compiles once (deploy/docker/workspace-build.Dockerfile):
// every Rust image copies its binary from that build, and an edit no binary
// is built from (docs, the web app, corpora) does not reach its context.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const read = (path) => readFileSync(join(repo, path), "utf8");

const plugins = readdirSync(join(repo, "plugins")).filter((p) => existsSync(join(repo, "plugins", p, "Dockerfile")));

test("every plugin image copies its binary from the one workspace build", () => {
  assert.ok(plugins.length > 0);
  for (const p of plugins) {
    const file = read(`plugins/${p}/Dockerfile`);
    assert.match(file, /^FROM workspace-build AS build$/m, `${p}: builds FROM workspace-build`);
    assert.doesNotMatch(file, /cargo build/, `${p}: compiles nothing of its own`);
    assert.match(file, new RegExp(`COPY --from=build /build/target/release/palantarr-plugin-${p} `), `${p}: its binary`);
  }
});

test("both server images are the workspace build's", () => {
  const file = read("crates/server/Dockerfile");
  assert.match(file, /^FROM workspace-build AS build$/m);
  assert.doesNotMatch(file, /cargo build/, "the plugin host's is compiled with the workspace");
  assert.match(read("docker-bake.hcl"), /workspace-build = "target:workspace-build-plugin-host"/);
});

test("the workspace build's context leaves out what no binary is built from", () => {
  const ignored = read("deploy/docker/workspace-build.Dockerfile.dockerignore").split("\n").map((l) => l.trim());
  for (const path of ["target", "docs", "web", "registry", "*.md", "*/*/tests", "*/*/Dockerfile"]) {
    assert.ok(ignored.includes(path), `workspace-build leaves out ${path}`);
  }
});

test("every image says whether it's healthy", () => {
  for (const file of ["crates/server/Dockerfile", "web/Dockerfile", ...plugins.map((p) => `plugins/${p}/Dockerfile`)]) {
    assert.match(read(file), /^HEALTHCHECK /m, `${file}: a HEALTHCHECK`);
  }
});

test("yt-dlp's image has ffmpeg, which its default format merges with", () => {
  const file = read("plugins/yt-dlp-integration/Dockerfile");
  assert.match(file, /^COPY --from=ffmpeg \/ffmpeg \/ffprobe \/usr\/local\/bin\/$/m);
});

test("yt-dlp's image has deno, which YouTube's pages need, pinned and checked", () => {
  const file = read("plugins/yt-dlp-integration/Dockerfile");
  assert.match(file, /^ARG DENO_VERSION=\d+\.\d+\.\d+$/m);
  assert.match(file, /^ARG DENO_SHA256=[0-9a-f]{64}$/m);
  assert.match(file, /echo "\$\{DENO_SHA256\}  \/tmp\/deno\.zip" \| sha256sum -c -/);
  assert.match(file, /^COPY --from=yt-dlp \/opt\/deno\/deno \/usr\/local\/bin\/deno$/m);
});

test("the workspace build keeps its target directory between local builds", () => {
  const file = read("deploy/docker/workspace-build.Dockerfile");
  const builds = file.match(/^RUN .*\n(?:.*\n)*?.*cargo build/gm) ?? [];
  assert.equal(builds.length, 3, "the services, the plugin host, the devices' modules");
  const [services, host, modules] = builds;
  for (const run of [services, host]) {
    assert.match(run, /--mount=type=cache,id=palantarr-workspace-target,target=\/build\/target,from=deps,source=\/build\/target/);
  }
  assert.match(modules, /--mount=type=cache,id=palantarr-modules-target,target=\/build\/target,sharing=locked/);
  for (const run of [services, modules]) assert.match(run, /sources\.sh changed/);
  assert.equal(file.match(/sources\.sh built/g).length, 2, "each keeps its sources' checksums");
});

test("the dependencies compile in the workspace build's file, under its ignore file", () => {
  assert.ok(!existsSync(join(repo, "deploy/docker/workspace-deps.Dockerfile")), "no Dockerfile of their own");
  const file = read("deploy/docker/workspace-build.Dockerfile");
  assert.match(file, /^FROM rust-builder AS planner\nCOPY \. \.\nRUN cargo chef prepare/m);
  assert.match(file, /^FROM rust-builder AS deps$/m);
  assert.match(file, /^FROM deps AS compile$/m);
  const bake = read("docker-bake.hcl");
  const block = (name) => bake.match(new RegExp(`^target "${name}" \\{\n(?:.*\n)*?\\}`, "m"))?.[0] ?? "";
  assert.match(block("workspace-deps"), /dockerfile = "deploy\/docker\/workspace-build.Dockerfile"\n\s*target\s*= "deps"/);
  assert.match(block("workspace-build"), /rust-builder = "target:rust-builder"/);
  assert.match(block("workspace-build"), /cache-from = .*cache_from\("workspace-deps"\)/);
});

test("a module carrying files that aren't in the repository is built with them, in its image and released", () => {
  assert.match(read("deploy/docker/workspace-build.Dockerfile"), /^ENV PALANTARR_MODULE_FILES=\/module-files\nCOPY --from=module-files \/ \/module-files\/$/m);
  const bake = read("docker-bake.hcl");
  assert.match(bake, /module-files = "target:module-files"/);
  const [, plugin] = bake.match(/^target "module-files" \{\n(?:.*\n)*?  dockerfile = "plugins\/([^/"]+)\/Dockerfile"/m);
  const [, folder] = read(`plugins/${plugin}/Dockerfile`).match(/^FROM scratch AS module-files\nCOPY --from=\S+ \S+ \/([^/\s]+)\/\S+$/m);
  assert.equal(folder, plugin, "each plugin's under its own name");
  const released = read(".github/workflows/images.yml");
  const fetched = released.indexOf("bake -f docker-bake.hcl module-files");
  assert.ok(fetched > 0 && fetched < released.indexOf("cargo build --release --locked --target wasm32-wasip2"));
  assert.match(released, /PALANTARR_MODULE_FILES: \$\{\{ github\.workspace \}\}\/target\/module-files/);
});

// A target others are built from is built before their caches are looked at:
// without a cache of its own, each image's job compiles it again.
test("what compiles the workspace has a cache of its own, which CI fills and every image's job reads", () => {
  const targets = [...read("docker-bake.hcl").matchAll(/^target "([^"]+)" \{\n(?:.*\n)*?\}/gm)];
  const compiles = (block) => /workspace-build\.Dockerfile"|inherits\s*= \["workspace-build"\]/.test(block);
  const scopes = targets.filter(([block]) => compiles(block)).map(([block, name]) => {
    const scope = block.match(/cache-to\s*= cache_to\("([^"]+)"/)?.[1];
    assert.ok(scope, `${name} writes none`);
    assert.ok(block.includes(`cache_from("${scope}")`), `${name} doesn't read its own`);
    return scope;
  });
  assert.ok(scopes.length >= 4, `${scopes}`);
  assert.equal(new Set(scopes).size, scopes.length, `one each: ${scopes}`);
});

test("each Rust image builds from its own binary alone, not the layer with every one", () => {
  const bake = read("docker-bake.hcl");
  const block = (name) => bake.match(new RegExp(`^target "${name}" \{\n(?:.*\n)*?\}`, "m"))?.[0] ?? "";
  assert.match(block("server"), /workspace-build = "target:binary-server"/);
  assert.match(block("server-wasm"), /workspace-build = "target:binary-server-wasm"/);
  assert.match(block("plugin"), /workspace-build = "target:binary-plugin-\$\{p\}"/);
  assert.match(block("binary-plugin"), /BINARY = "palantarr-plugin-\$\{p\}"/);
  assert.match(read("deploy/docker/binary.Dockerfile"), /^COPY --from=all \/build\/target\/release\/\$\{BINARY\} /m);
});

test("an image says its version only if what it runs reads it, and a release builds just those", () => {
  const files = { server: "crates/server/Dockerfile", web: "web/Dockerfile", ...Object.fromEntries(plugins.map((p) => [`plugin-${p}`, `plugins/${p}/Dockerfile`])) };
  const reads = (name) => name === "web" || readdirSync(join(repo, dirname(files[name]), "src"), { recursive: true })
    .some((f) => /\.rs$/.test(f) && /"PALANTARR_(VERSION|COMMIT)"/.test(read(join(dirname(files[name]), "src", f))));
  const stamped = Object.keys(files).filter((name) => /^ENV PALANTARR_VERSION=/m.test(read(files[name])));
  assert.deepEqual(stamped, Object.keys(files).filter(reads));
  assert.doesNotMatch(read("deploy/docker/runtime.Dockerfile"), /PALANTARR_/, "nor does the base under them all");
  const built = JSON.parse(execFileSync("bash", [".github/scripts/plugins.sh", "matrix-stamped"], { cwd: repo, encoding: "utf8" }));
  assert.deepEqual(built.filter((c) => c !== "server-wasm").sort(), stamped.sort());
});
