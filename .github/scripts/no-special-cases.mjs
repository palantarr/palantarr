// Nothing in the core is for one media type (CLAUDE.md, principle 1): its
// code names none of those the plugins declare. What they are is read from
// the plugins, so a new one is held to it as it's added. Tests may name
// them: they stand in for a plugin.
//
//   node .github/scripts/no-special-cases.mjs
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const CORE = /^(crates\/(sdk|server|store|api|doctor)\/src|web|desktop\/src|desktop\/android)\/.*\.(rs|js|kt)$/;
const SKIPPED = /^web\/(assets|tests)\/|\/tests?\/|(^|\/)testing(\/|\.rs$)/;

/** Media types that are also words of any program's: an input's type, an
 *  element's name. */
export const WORDS = ["file", "video"];

/** Where one is something else, and what. */
export const ALLOWED = [{ path: "crates/sdk/src/runtime/config.rs", type: "series", why: "a chart's, its lines of data" }];

/** Whether `path` is the core's own code. */
export const covered = (path) => CORE.test(path) && !SKIPPED.test(path);

/** `text` without its unit tests, which end a Rust file. */
const code = (path, text) => (path.endsWith(".rs") ? text.split(/^#\[cfg\((?:all\()?test\b/m)[0] : text);

/** The media types `files` (`{path, text}`, the plugins' and their shared
 *  crates') declare, by name or by a constant of any of them. */
export function mediaTypes(files) {
  const texts = files.map(({ path, text }) => code(path, text));
  const found = (re) => texts.flatMap((t) => [...t.matchAll(re)]);
  const constants = found(/\bconst (\w+): &(?:'static )?str = "([^"]+)"/g);
  const by = (name) => constants.filter((c) => c[1] === name).map((c) => c[2]);
  const declared = found(/\bMediaType::new\(\s*(?:"([^"]+)"|(?:\w+::)*([A-Z][A-Z_]*))/g);
  const all = [...declared.flatMap((m) => (m[1] ? [m[1]] : by(m[2]))), ...by("MEDIA_TYPE")];
  return [...new Set(all)].filter((t) => !WORDS.includes(t)).sort();
}

/** Each line of `files` with one of `types` as a string of its own. */
export function problems(files, types, allowed = ALLOWED) {
  const named = new RegExp(`(["'\`])(${types.join("|")})\\1`);
  return files.flatMap(({ path, text }) =>
    code(path, text).split("\n").flatMap((line, i) => {
      const m = /^\s*(\/\/|\/?\*)/.test(line) ? null : line.match(named);
      const other = m && allowed.some((a) => a.path === path && a.type === m[2]);
      return m && !other ? [`${path}:${i + 1}: ${m[2]}`] : [];
    }),
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const tracked = execFileSync("git", ["ls-files"], { cwd: repo, encoding: "utf8" }).split("\n");
  const read = (is) => tracked.filter(is).map((path) => ({ path, text: readFileSync(join(repo, path), "utf8") }));
  const types = mediaTypes(read((p) => /^(plugins|crates)\/[^/]+\/src\/.*\.rs$/.test(p) && !CORE.test(p)));
  if (types.length < 2) throw new Error("no media types found in plugins/: the check can't tell");
  const found = problems(read(covered), types);
  if (found.length) {
    console.error(`FAIL the core is for no one media type: have the plugin declare what differs\n  ${found.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`ok   the core names none of the plugins' media types: ${types.join(", ")}`);
}
