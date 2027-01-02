# What every Rust service runs on: distroless and nonroot. No version: an
# image that says one is built again for a release (plugins.sh's
# matrix-stamped), and the others are published as main built them.

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
EXPOSE 8080
