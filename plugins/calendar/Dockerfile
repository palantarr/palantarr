# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

FROM runtime
COPY --from=build /build/target/release/palantarr-plugin-calendar /usr/local/bin/palantarr-plugin-calendar
# Its own module, for a device to run (GET /v1/module).
COPY --from=modules /build/modules/calendar.wasm /usr/share/palantarr/module.wasm
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-calendar", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-calendar"]
