// The static demo's copies of plugins' UI files and docs
// (web/assets/demo/ui/<plugin>/ and web/assets/demo/docs/<plugin>/), each
// what the plugin itself serves at that path (its binary's `--ui-file` and
// `--doc-file`), so the demo shows the plugins as they are; and the reports
// plugin's templates, and what its engine makes of them over the demo's
// library and calendar (its binary's `evaluate`), so the demo needn't run
// reports itself. And `plugins.json`'s plugins, each with its manifest, and
// the store's listings, each as registry/index.yaml has it. And the demo
// plugins' covers (lib/demo-covers.mjs): each fetched from its listed source
// and scaled into its plugin's covers/, with its credit beside it, and copied
// to web/assets/demo/images/<plugin>/ as the plugin serves it.
//
//   node .github/scripts/demo-files.mjs           rewrite them
//   node .github/scripts/demo-files.mjs --check   fail if any is out of date
//
// Needs `cargo build --bins` first (and sync-fixtures.mjs's library and
// search); a cover to rewrite needs the network and Docker. Which files the
// demo has is what's in those folders: add one there and this fills it.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { routes } from "../../web/assets/demo/stand-ins/index.js";
import { copyCovers, coversOf, refreshCovers, staleCovers } from "./lib/demo-covers.mjs";
import { plugins } from "./lib/manifests.mjs";

/** Every file under `dir`, as paths relative to it with `/`. */
export function files(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => relative(dir, join(e.parentPath, e.name)).split("\\").join("/"))
    .sort();
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const ps = plugins(repo);
  const stale = [];
  for (const kind of ["ui", "docs"]) {
    const root = join(repo, "web", "assets", "demo", kind);
    for (const id of readdirSync(root)) {
      if (!ps[id]) throw new Error(`web/assets/demo/${kind}/${id}: no plugin ${id}`);
      for (const path of files(join(root, id))) {
        const flag = kind === "ui" ? "--ui-file" : "--doc-file";
        const served = execFileSync(ps[id].exe, [flag, path], { env: { ...process.env, RUST_LOG: "off" } });
        const file = join(root, id, path);
        if (!served.equals(readFileSync(file))) {
          stale.push(`web/assets/demo/${kind}/${id}/${path}`);
          if (!process.argv.includes("--check")) writeFileSync(file, served);
        }
      }
    }
  }
  const demo = (name) => join(repo, "web", "assets", "demo", name);
  const calendar = JSON.parse(readFileSync(demo("calendar.json"), "utf8"));
  const input = JSON.stringify({
    library: JSON.parse(readFileSync(demo("library.json"), "utf8")).items,
    calendar: calendar.data.entries,
    now: `${calendar._anchor}T00:00:00Z`,
  });
  const runs = JSON.parse(execFileSync(ps.reports.exe, ["evaluate"], { input, env: { ...process.env, RUST_LOG: "off" } }));
  const reports = JSON.parse(readFileSync(demo("plugins-reports-app-reports.json"), "utf8"));
  const write = (name, value) => {
    const text = Buffer.from(`${JSON.stringify(value, null, 2)}\n`);
    let before = Buffer.alloc(0);
    try {
      before = readFileSync(demo(name));
    } catch {}
    if (!text.equals(before)) {
      stale.push(`web/assets/demo/${name}`);
      if (!process.argv.includes("--check")) writeFileSync(demo(name), text);
    }
  };
  // The plugins the demo has, each as the server lists it: its manifest, and
  // where and how it runs (which stay as the fixture says).
  const running = JSON.parse(readFileSync(demo("plugins.json"), "utf8"));
  write(
    "plugins.json",
    running.map(({ url, id, last_seen_secs, install, trust }) => {
      if (!ps[id]) throw new Error(`web/assets/demo/plugins.json: no plugin ${id}`);
      return { url, ...ps[id].manifest, last_seen_secs, ...(install ? { install } : {}), trust };
    }),
  );
  // The store: the demo's listings as the registry plugin lists them from
  // registry/index.yaml (its binary's `print`), each where the fixture says
  // it's from and as installed as it says.
  const store = JSON.parse(readFileSync(demo("plugins-registry-app-listings.json"), "utf8"));
  const index = JSON.parse(
    execFileSync(ps.registry.exe, ["print", "--demo", join(repo, "registry", "index.yaml")], {
      env: { ...process.env, RUST_LOG: "off" },
    }),
  );
  const indexed = Object.fromEntries(index.listings.map((l) => [l.id, l]));
  write("plugins-registry-app-listings.json", {
    ...store,
    registries: index.registries.map((r, i) => ({ ...r, url: store.registries[i].url })),
    uses: index.uses,
    capabilities: index.capabilities,
    listings: store.listings.map(({ id, registry, state, installed }) => {
      if (!indexed[id]) throw new Error(`web/assets/demo/plugins-registry-app-listings.json: ${id} isn't in registry/index.yaml`);
      return { ...indexed[id], registry, state, ...(installed ? { installed } : {}) };
    }),
  });
  const listed = { ...reports, templates: runs.map((r) => r.spec) };
  write("plugins-reports-app-reports.json", listed);
  const options = execFileSync(ps.reports.exe, ["options"], { input: JSON.stringify(listed), env: { ...process.env, RUST_LOG: "off" } });
  write("plugins-reports-app-report-options.json", JSON.parse(options));
  // Runs of the templates, as the demo's reports answer them (its name and
  // description aside: a copy of a template runs the same).
  write("plugins-reports-app-run.json", {
    _ignore: ["spec.name", "spec.description", "spec.builtin"],
    calls: runs.map((r) => ({ body: { spec: r.spec }, answer: { result: r.result, failures: [] } })),
  });
  // What the demo's contributions name, it has: each guide and screen's
  // file, and each fill's answer (or a stand-in for it), or its screen's file.
  const contributions = JSON.parse(readFileSync(demo("contributions.json"), "utf8"));
  const absent = [
    ...contributions.docs.map((d) => `docs/${d.plugin}/${d.path}`),
    ...contributions.views.map((v) => `ui/${v.plugin}/${v.ui.module}`),
    ...contributions.viewers.filter((v) => v.open.kind === "component").map((v) => `ui/${v.plugin}/${v.open.module}`),
    ...contributions.fills.filter((f) => f.content.kind === "component").map((f) => `ui/${f.plugin}/${f.content.ui.module}`),
    ...contributions.fills
      .filter((f) => f.content.kind !== "component" && !routes[`GET /fills/${f.plugin}/${f.id}`])
      .map((f) => `fills-${f.plugin}-${f.id}.json`),
  ].filter((path) => !existsSync(demo(path)));
  if (absent.length) {
    console.error(`FAIL the demo's contributions name files it hasn't: ${absent.map((p) => `web/assets/demo/${p}`).join(", ")}`);
    process.exit(1);
  }
  // The demo plugins' covers their items in the library and search show.
  const catalogues = Object.fromEntries(
    Object.entries(ps)
      .filter(([id]) => id.startsWith("demo-") && existsSync(join(repo, "plugins", ps[id].dir, "data", "catalogue.json")))
      .map(([id, p]) => [id, { dir: p.dir, catalogue: JSON.parse(readFileSync(join(repo, "plugins", p.dir, "data", "catalogue.json"), "utf8")) }]),
  );
  const shown = [
    ...JSON.parse(readFileSync(demo("library.json"), "utf8")).items,
    ...JSON.parse(readFileSync(demo("search.json"), "utf8")).results,
  ];
  const covers = coversOf(shown, catalogues);
  const staleOnes = staleCovers(repo, covers);
  if (!process.argv.includes("--check")) {
    for (const c of await refreshCovers(repo, covers)) {
      console.log(`wrote the cover of ${c.title} (${c.plugin}/${c.ref}), from ${c.cover.source}`);
    }
    for (const path of copyCovers(repo, covers)) console.log(`copied ${path}`);
    const kept = staleCovers(repo, covers);
    if (kept.length) {
      console.error(`FAIL the demo's covers: ${kept.join("; ")} (remove a cover no item has)`);
      process.exit(1);
    }
  } else if (staleOnes.length) {
    console.error(`FAIL the demo's covers: ${staleOnes.join("; ")}: node .github/scripts/demo-files.mjs`);
    process.exit(1);
  }
  if (process.argv.includes("--check")) {
    if (stale.length) {
      console.error(`FAIL not what the plugins serve: ${stale.join(", ")}: node .github/scripts/demo-files.mjs`);
      process.exit(1);
    }
    console.log("ok   the demo's UI files, docs and covers are what the plugins serve");
  }
}
