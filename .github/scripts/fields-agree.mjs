// The plugins agree on their fields: no field is declared two ways (its
// kind, label, flags or an option's label) within a media type across
// every plugin's manifest, as built (the doctor's `fields-agree` check,
// before they ship). And each offering a library names a field to browse it
// by, whose values the sidebar lists.
//
//   node .github/scripts/fields-agree.mjs
//
// Needs `cargo build --bins` first.
import { execFileSync } from "node:child_process";
import { binary, plugins, root } from "./lib/manifests.mjs";

const manifests = Object.values(plugins(root)).map((p) => p.manifest);
try {
  execFileSync(process.env.PALANTARR_CONFORMANCE || binary(root, "palantarr-conformance"), ["--manifests", "-"], {
    input: JSON.stringify(manifests),
    stdio: ["pipe", "inherit", "inherit"],
  });
} catch {
  process.exit(1);
}
