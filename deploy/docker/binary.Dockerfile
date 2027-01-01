# One binary of workspace-build's, alone in its layer: the image of the same
# name builds from it (docker-bake.hcl's binary-<image>), so its build pulls
# its own binary and not the layer with every one.

FROM workspace-build AS all

FROM scratch
ARG BINARY
COPY --from=all /build/target/release/${BINARY} /build/target/release/${BINARY}
