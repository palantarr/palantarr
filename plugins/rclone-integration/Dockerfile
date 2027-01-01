# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
# rclone isn't in it: the server fetches it once an admin approves it.
FROM workspace-build AS build

FROM runtime
COPY --from=build /build/target/release/palantarr-plugin-rclone-integration /usr/local/bin/palantarr-plugin-rclone-integration
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-rclone-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-rclone-integration"]
