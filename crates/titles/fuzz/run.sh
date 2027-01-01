#!/usr/bin/env bash
# Fuzzes a name parser (film, episode or comic) for SECONDS (default 300), on
# nightly, in a throwaway container: nothing is installed on the host. Starts
# from the parser's corpus; a crash is left in fuzz/artifacts.
#   crates/titles/fuzz/run.sh film 300
{
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
TARGET="${1:-film}"
SECONDS_MAX="${2:-300}"
case "$TARGET" in
  film) field=input ;;
  episode) field=filename ;;
  comic) field=input ;;
  *) echo "usage: run.sh film|episode|comic [seconds]" >&2; exit 2 ;;
esac

docker run --rm -v "$REPO:/w" -w /w/crates/titles/fuzz \
  -v palantarr-fuzz-cargo:/usr/local/cargo/registry \
  -v palantarr-fuzz-target:/w/crates/titles/fuzz/target \
  -e RUSTUP_TOOLCHAIN=nightly \
  rustlang/rust:nightly@sha256:a7ef2c618f9880e16119c8fae0c3cdd5889b9bb6c73516fd8f7c5a187bac279c sh -c '
    set -e
    command -v cargo-fuzz >/dev/null || cargo install cargo-fuzz --locked
    mkdir -p "corpus/'"$TARGET"'"
    grep "\"'"$field"'\":" "../tests/'"$TARGET"'_corpus.json" \
      | sed "s/^ *\"'"$field"'\": \"//; s/\",\$//" \
      | while IFS= read -r name; do printf "%s" "$name" > "corpus/'"$TARGET"'/$(printf "%s" "$name" | cksum | cut -d" " -f1)"; done
    cargo fuzz run '"$TARGET"' -- -max_total_time='"$SECONDS_MAX"' -timeout=5
  '
exit
}
