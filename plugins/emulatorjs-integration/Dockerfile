# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

# Self-hosted EmulatorJS, each file pinned by emulatorjs.sha256, fetched at
# image build so the pod makes no outside calls; with its licence and NOTICE.
# None of its cores: the server fetches those (cores.txt) once an admin
# approves them.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS emulatorjs
ARG EMULATORJS_VERSION=4.2.3
COPY plugins/emulatorjs-integration/emulatorjs.sha256 plugins/emulatorjs-integration/NOTICE /opt/emulatorjs/
WORKDIR /opt/emulatorjs
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
 && cdn="https://cdn.emulatorjs.org/${EMULATORJS_VERSION}/data" \
 && get() { mkdir -p "$(dirname "$2")" && curl -fsSL -o "$2" "$1"; } \
 && get "$cdn/emulator.min.js" data/emulator.min.js \
 && get "$cdn/emulator.min.css" data/emulator.min.css \
 && get "https://raw.githubusercontent.com/EmulatorJS/EmulatorJS/v${EMULATORJS_VERSION}/LICENSE" data/licenses/EmulatorJS.txt \
 && sha256sum -c --strict emulatorjs.sha256 \
 && cp NOTICE data/licenses/NOTICE

# What the plugin's module carries (build.rs), for workspace-build's modules
# and the release's (docker-bake.hcl's module-files).
FROM scratch AS module-files
COPY --from=emulatorjs /opt/emulatorjs/data /emulatorjs-integration/data

FROM runtime
COPY --from=emulatorjs /opt/emulatorjs/data /usr/share/palantarr/emulatorjs/data
COPY --from=build /build/target/release/palantarr-plugin-emulatorjs-integration /usr/local/bin/palantarr-plugin-emulatorjs-integration
# Its own module, for a device to run (GET /v1/module).
COPY --from=modules /build/modules/emulatorjs-integration.wasm /usr/share/palantarr/module.wasm
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-emulatorjs-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-emulatorjs-integration"]
