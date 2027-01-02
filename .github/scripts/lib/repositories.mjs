// The repositories images.yml signs for, each with the folder of
// ghcr.io/palantarr its images are in: the workflow's own table
// (IMAGES_OF), read for whoever must agree with it.
//   node .github/scripts/lib/repositories.mjs                  a repository and its folder, a line each
//   node .github/scripts/lib/repositories.mjs <owner>/<name>   that one's folder
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** `{ "<owner>/<repository>": "<folder>" }`. */
export const repositories = (workflow = readFileSync(new URL("../../workflows/images.yml", import.meta.url), "utf8")) =>
  JSON.parse(/^ {2}IMAGES_OF: >-\n((?: {4}.*\n)+)/m.exec(workflow)[1]);

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [one] = process.argv.slice(2);
  const all = repositories();
  if (one && !all[one]) {
    console.error(`images.yml signs nothing for ${one}`);
    process.exit(1);
  }
  console.log(one ? all[one] : Object.entries(all).map((e) => e.join(" ")).join("\n"));
}
