# Every binary in the workspace, compiled once: each image copies its own
# from /build/target/release. Only the binaries are kept, so an image's
# build pulls them and not the whole target directory.
#
# Its stages read the context through one ignore file
# (workspace-build.Dockerfile.dockerignore), the dependencies' included.

# Every service's third-party dependencies (docker-bake.hcl's
# workspace-deps). cargo-chef keys this layer on the manifests and
# Cargo.lock alone, so a code change recompiles only palantarr's own crates.
FROM rust-builder AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM rust-builder AS deps
COPY --from=planner /build/recipe.json recipe.json
# The workspace's default members: the services, not the desktop app (its
# dependencies need GTK/WebKit, which this image doesn't have). And the
# server's plugin host's, so its image doesn't compile them again.
RUN cargo chef cook --release --recipe-path recipe.json \
 && cargo chef cook --release --recipe-path recipe.json -p palantarr-server --features plugin-host

# The target directory is a cache mount, begun from deps' compile: a local
# rebuild compiles only what changed since the last. Where the cache is new
# (CI), it's deps' as it is. sources.sh says what changed.
FROM deps AS compile
COPY . .
RUN --mount=type=cache,id=palantarr-workspace-target,target=/build/target,from=deps,source=/build/target,sharing=locked \
    sh deploy/docker/sources.sh changed \
 && cargo build --release --locked \
 && sh deploy/docker/sources.sh built \
 && mkdir /out \
 && find target/release -maxdepth 1 -type f -perm -u+x -exec cp {} /out/ \;

# The server with its WebAssembly plugin host, on the same compile: only
# what the feature changes is built again (docker-bake.hcl's
# workspace-build-plugin-host, which server-wasm builds from).
FROM compile AS compile-plugin-host
RUN --mount=type=cache,id=palantarr-workspace-target,target=/build/target,from=deps,source=/build/target,sharing=locked \
    cargo build --release --locked -p palantarr-server --features plugin-host \
 && mkdir /out-plugin-host \
 && cp target/release/palantarr-server /out-plugin-host/

# The modules of the plugins for devices (docker-bake.hcl's DEVICE_PLUGINS,
# their ids, by spaces), each beside its binary in its image. The files one
# carries that aren't in the repository are module-files', by plugin.
FROM deps AS compile-modules
ARG DEVICE_PLUGINS
ENV PALANTARR_MODULE_FILES=/module-files
COPY --from=module-files / /module-files/
COPY . .
RUN --mount=type=cache,id=palantarr-modules-target,target=/build/target,sharing=locked \
    sh deploy/docker/sources.sh changed \
 && cargo build --release --locked --target wasm32-wasip2 --lib $(printf -- '-p palantarr-plugin-%s ' $DEVICE_PLUGINS) \
 && sh deploy/docker/sources.sh built \
 && mkdir /out-modules \
 && for p in $DEVICE_PLUGINS; do cp "target/wasm32-wasip2/release/palantarr_plugin_$(echo "$p" | tr - _).wasm" "/out-modules/$p.wasm"; done

FROM scratch AS modules
COPY --from=compile-modules /out-modules/ /build/modules/

FROM scratch AS plugin-host
COPY --from=compile-plugin-host /out-plugin-host/ /build/target/release/

FROM scratch
COPY --from=compile /out/ /build/target/release/
