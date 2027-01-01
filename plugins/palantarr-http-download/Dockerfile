# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

FROM runtime
COPY --from=build /build/target/release/palantarr-plugin-palantarr-http-download /usr/local/bin/palantarr-plugin-palantarr-http-download
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-palantarr-http-download", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-palantarr-http-download"]
