// Every plugin ships two guides, declared in its manifest and served by it:
// one for the people using it (`operating`) and one for whoever runs it
// (`administering`).
//
//   node .github/scripts/plugin-docs.mjs
//
// Needs `cargo build --bins` first.
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { plugins, root } from "./lib/manifests.mjs";

const SECTIONS = ["operating", "administering"];

/** What's wrong with `manifest`'s guides: a section with none, or a guide
 *  it declares and `serves(path)` says it doesn't serve. */
export function problems(manifest, serves) {
  const out = [];
  for (const section of SECTIONS) {
    const doc = (manifest.docs || []).find((d) => d.section === section);
    if (!doc) out.push(`${manifest.id}: no ${section} guide`);
    else if (!serves(doc.path)) out.push(`${manifest.id}: declares ${doc.path} but doesn't serve it`);
  }
  return out;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const found = Object.values(plugins(root)).flatMap(({ exe, manifest }) =>
    problems(manifest, (path) => {
      try {
        execFileSync(exe, ["--doc-file", path], { stdio: "ignore", env: { ...process.env, RUST_LOG: "off" } });
        return true;
      } catch {
        return false;
      }
    }),
  );
  if (found.length) {
    console.error(`FAIL every plugin ships a user guide and an admin guide:\n  ${found.join("\n  ")}`);
    process.exit(1);
  }
  console.log("ok   every plugin ships a user guide and an admin guide");
}
