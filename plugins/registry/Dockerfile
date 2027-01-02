# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

FROM runtime
# A release's store reads the index it carries first.
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
COPY --from=build /build/target/release/palantarr-plugin-registry /usr/local/bin/palantarr-plugin-registry
# The official plugin registry this build was made from: the store falls
# back to it when palantarr's own registry can't be read.
COPY registry/ /usr/share/palantarr/registry/
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-registry", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-registry"]
