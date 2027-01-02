# The server. Built by docker-bake.hcl (`docker buildx bake server` for the
# lean image, `docker buildx bake server-wasm` for the image with the
# in-process WebAssembly plugin host, whose workspace-build is that
# feature's); context is the repo root.

FROM workspace-build AS build

# The data directory, where each plugin's token is written (Compose mounts
# each container plugin its own), and where Compose keeps the sealing and
# plugin token keys (apart from both): owned by its nonroot user, so a volume
# mounted on any starts out writable.
FROM scratch AS dirs
WORKDIR /data
WORKDIR /run/palantarr
WORKDIR /run/palantarr-key

FROM runtime
# The build it is: shown in the app, and compared to notice a redeploy.
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
COPY --from=build /build/target/release/palantarr-server /usr/local/bin/palantarr-server
COPY --from=dirs --chown=65532:65532 /data /data
COPY --from=dirs --chown=65532:65532 /run/palantarr /run/palantarr
COPY --from=dirs --chown=65532:65532 /run/palantarr-key /run/palantarr-key
# The official plugin registry this build was made from: the plugin store
# falls back to it when palantarr's own registry can't be read.
COPY registry/ /usr/share/palantarr/registry/
# The database lives here: mount a volume on it to keep it.
ENV PALANTARR_DATA_DIR=/data
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-server", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-server"]
