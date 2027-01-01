#!/usr/bin/env bash
# Fuzzes the header and archive reader for SECONDS (default 300), on nightly, in a
# throwaway container: nothing is installed on the host. Starts from the real
# files in tests/files; a crash is left in fuzz/artifacts.
#   crates/probe/fuzz/run.sh 300
{
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
SECONDS_MAX="${1:-300}"

docker run --rm -v "$REPO:/w" -w /w/crates/probe/fuzz \
  -v palantarr-fuzz-cargo:/usr/local/cargo/registry \
  -v palantarr-probe-fuzz-target:/w/crates/probe/fuzz/target \
  -e RUSTUP_TOOLCHAIN=nightly \
  rustlang/rust:nightly@sha256:a7ef2c618f9880e16119c8fae0c3cdd5889b9bb6c73516fd8f7c5a187bac279c sh -c '
    set -e
    command -v cargo-fuzz >/dev/null || cargo install cargo-fuzz --locked
    mkdir -p corpus/probe
    cp ../tests/files/* corpus/probe/
    cargo fuzz run probe -- -max_total_time='"$SECONDS_MAX"' -timeout=5 -max_len=262144
  '
exit
}
