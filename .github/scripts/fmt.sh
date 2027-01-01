#!/usr/bin/env bash
# Every crate's formatting, checked. `cargo fmt --all` gives rustfmt every
# file in one command, more than Windows takes: it's given 25 crates at a time.
{
set -euo pipefail
cargo metadata --no-deps --format-version 1 |
  node -e 'const m = JSON.parse(require("node:fs").readFileSync(0, "utf8")); for (const p of m.packages) console.log("-p\n" + p.name)' |
  xargs -n 50 bash -c 'cargo fmt "$@" -- --check' _
exit
}
