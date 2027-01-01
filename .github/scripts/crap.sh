#!/usr/bin/env bash
# CRAP report: the riskiest functions, by complexity and test coverage.
#
#   bash .github/scripts/crap.sh [--top N | --json | --check | --update]
#
# Measures (cargo-llvm-cov, rust-code-analysis), then joins their output with
# crap.mjs. Coverage is `cargo test` over the default members, doc tests
# included, in cargo-llvm-cov's environment (an ordinary build, palantarr's
# own crates instrumented: ci.sh's later steps build on it), so a run is
# also the test run; the deployed stack's tests (verify) are not counted.
# `--check` holds every score to .github/crap.json (BACKLOG 163). The
# test runs' profiles are removed once reported.
#
# CI has the tools installed (ci.yml pins them); elsewhere they run in a
# container, as an ordinary user: the tests that make a folder unreadable
# need one it stops. CARGO_BUILD_JOBS, when set, holds its build to that many
# jobs: at one a core it can outgrow the memory Docker has. The container is
# also a Windows machine's one Linux build, so the workspace's other members
# are compiled there too: a test for Linux alone is nothing to its own clippy.
{
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
LLVM_COV=0.9.3 # and in ci.yml
RCA=0.0.25     # and in ci.yml
cd "$REPO"
# shellcheck source=.github/scripts/lib/step.sh
. "$HERE/lib/step.sh"
rm -rf target/crap && mkdir -p target/crap/rca

MEASURE='
  [ -n "${CARGO_LLVM_COV_SHOW_ENV:-}" ] || eval "$(cargo llvm-cov show-env --sh)"
  cargo llvm-cov clean --workspace
  cargo test --locked --no-fail-fast
  cargo llvm-cov report --json --output-path target/crap/cov.json
  cargo llvm-cov clean --profraw-only
  rm -rf /tmp/rca && mkdir -p /tmp/rca
  find crates plugins -name "*.rs" -not -path "*/target/*" -print0 |
    xargs -0 -P "$(nproc)" -I{} rust-code-analysis-cli -m -O json -o /tmp/rca -p {} >/dev/null
  cp -r /tmp/rca/. target/crap/rca/'
# One file a run, the runs in parallel: a single run over the whole tree
# stalls part-way, and one at a time took most of the check. Written in
# the container and copied out once: each run writing through a Windows
# bind mount took seconds, most of the check (844 s to measure).

if [ -n "${CI:-}" ]; then
  sh -ec "$MEASURE"
else
  OTHERS="$(other_members)"
  RUST_IMAGE="$(sed -n 's/^# image = //p' rust-toolchain.toml)"
  IMAGE="palantarr-crap-tools:${RUST_IMAGE##*:}-$LLVM_COV-$RCA"
  docker build -q -t "$IMAGE" - >/dev/null <<EOF
FROM $RUST_IMAGE
RUN rustup component add llvm-tools-preview \
 && cargo install cargo-llvm-cov --version $LLVM_COV --locked \
 && cargo install rust-code-analysis-cli --version $RCA --locked \
 && useradd -m tester && mkdir -p /w/target/llvm-cov-target \
 && chown -R tester /usr/local/cargo /w
USER tester
EOF
  MSYS_NO_PATHCONV=1 docker run --rm \
    -e CARGO_PROFILE_DEV_DEBUG=line-tables-only -e CARGO_PROFILE_TEST_DEBUG=line-tables-only \
    -e CARGO_TARGET_DIR=/w/target/llvm-cov-target -e CARGO_BUILD_JOBS -e CARGO_INCREMENTAL=0 \
    -v "$REPO:/w" -v palantarr-crap-target:/w/target/llvm-cov-target \
    -v palantarr-crap-cargo:/usr/local/cargo/registry -w /w "$IMAGE" \
    sh -ec "$MEASURE
      cargo check --locked --all-targets --all-features $OTHERS" >target/crap/cov.log 2>&1 ||
    { grep -E "^test .* FAILED|panicked at|^error" -A5 target/crap/cov.log | head -60; tail -5 target/crap/cov.log; exit 1; }
fi

node "$HERE/crap.mjs" target/crap/cov.json target/crap/rca "$@"
exit
}
