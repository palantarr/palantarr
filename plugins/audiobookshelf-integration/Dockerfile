# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

FROM runtime
COPY --from=build /build/target/release/palantarr-plugin-audiobookshelf-integration /usr/local/bin/palantarr-plugin-audiobookshelf-integration
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-audiobookshelf-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-audiobookshelf-integration"]
