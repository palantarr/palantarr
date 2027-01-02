// What a release says of its apps, for a server to fetch and check them by
// (crates/server/src/clients.rs): each client's file, its size and SHA-256.
//   node .github/scripts/apps-listing.mjs 1.2.0 apps > palantarr-clients.json
// One that wasn't built isn't listed, said on stderr: the others still are.
import { createHash } from "node:crypto";
import { createReadStream, readdirSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

/** Which built file is a client's, and for which machine. */
const CLIENTS = {
  android: [/\.apk$/, "arm64"],
  linux: [/\.AppImage$/, "x86_64"],
  windows: [/-setup\.exe$/, "x86_64"],
  macos: [/\.dmg$/, "arm64"],
};

async function sha256(path) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
}

/** The listing of release `version`, whose files are in `folder` or the
 *  folders in it, and the clients it has none for. */
export async function listing(version, folder) {
  const built = readdirSync(folder, { recursive: true }).map((file) => join(folder, file)).filter((path) => statSync(path).isFile());
  const clients = {}, missing = [];
  for (const [client, [named, arch]] of Object.entries(CLIENTS)) {
    const files = built.filter((path) => named.test(path));
    if (files.length > 1) throw new Error(`more than one file for ${client}: ${files.join(", ")}`);
    if (files.length) clients[client] = { file: basename(files[0]), arch, size: statSync(files[0]).size, sha256: await sha256(files[0]) };
    else missing.push(client);
  }
  if (!Object.keys(clients).length) throw new Error(`no app in ${folder}`);
  return { listing: { version, clients }, missing };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { listing: said, missing } = await listing(process.argv[2], process.argv[3]);
  for (const client of missing) console.error(`::error::this release has no app for ${client}: a server can't fetch it`);
  console.log(JSON.stringify(said, null, 2));
}
