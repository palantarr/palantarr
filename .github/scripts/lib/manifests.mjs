// Each plugin's manifest and settings' variables, from its built binary
// (`--manifest`, `--env`): what the generated files are made from.
//
// Reads the binaries `cargo build --bins` left in target/debug (or
// $CARGO_TARGET_DIR/debug).
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** The repository whose plugins are read: this one, or the one lifted out of
 *  it that lifted.sh checks (PALANTARR_ROOT). */
export const root = process.env.PALANTARR_ROOT || join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");

/** Where `cargo build --bins` puts the binary `name`. */
export function binary(repo, name) {
  const bin = join(process.env.CARGO_TARGET_DIR || join(repo, "target"), "debug");
  return join(bin, process.platform === "win32" ? `${name}.exe` : name);
}

/** Every plugin with a binary, by id: `{ dir, exe, manifest, env }`, `env` being
 *  `[setting id, variable]` pairs in the manifest's order. */
export function plugins(repo) {
  const out = {};
  for (const dir of readdirSync(join(repo, "plugins")).sort()) {
    if (!existsSync(join(repo, "plugins", dir, "src", "main.rs"))) continue;
    const name = /^name = "([^"]+)"/m.exec(readFileSync(join(repo, "plugins", dir, "Cargo.toml"), "utf8"))[1];
    const exe = binary(repo, name);
    if (!existsSync(exe)) throw new Error(`${exe} isn't built: cargo build --bins`);
    const run = (flag) =>
      JSON.parse(execFileSync(exe, [flag], { encoding: "utf8", env: { ...process.env, RUST_LOG: "off" } }));
    const manifest = run("--manifest");
    out[manifest.id] = { dir, exe, manifest, env: run("--env") };
  }
  return out;
}
