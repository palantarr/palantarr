# The Rust build base: the pinned toolchain and cargo-chef. Generic, so a
# plugin outside this repository can build FROM it too.
#
# RUST_IMAGE is rust-toolchain.toml's, passed in by docker-bake.hcl.

ARG RUST_IMAGE
FROM ${RUST_IMAGE}
RUN cargo install cargo-chef --locked --version 0.1.78
# A plugin's own module, for devices (GET /v1/module).
RUN rustup target add wasm32-wasip2
WORKDIR /build
