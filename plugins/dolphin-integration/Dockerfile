# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

# What Dolphin runs on, a screen to draw on and what encodes it: Debian's own
# packages, from a dated snapshot, so that every build has the same ones and
# their sources stay at the same address (NOTICE). Dolphin itself isn't here:
# src/package.rs names the snapshot's, which this one's libraries match.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS debian
ARG SNAPSHOT=20261219T223927Z
ARG SECURITY_SNAPSHOT=20261219T175301Z
RUN rm -f /etc/apt/sources.list.d/* \
 && printf 'deb [check-valid-until=no] http://snapshot.debian.org/archive/%s %s main\n' \
      "debian/$SNAPSHOT" trixie \
      "debian/$SNAPSHOT" trixie-updates \
      "debian-security/$SECURITY_SNAPSHOT" trixie-security > /etc/apt/sources.list

FROM debian AS player
RUN apt-get -o Acquire::Retries=5 update \
 && apt-get -o Acquire::Retries=5 install -y --no-install-recommends --allow-downgrades \
      gcc make pkg-config libc6-dev libx11-dev libxext-dev libx264-dev libopus-dev libturbojpeg0-dev \
      libseccomp-dev
COPY crates/session-program/c /shared
COPY plugins/dolphin-integration/player /player
RUN make -C /player SHARED=/shared && make -C /player SHARED=/shared test

FROM debian
# Each package's licence stays, in /usr/share/doc/<package>/copyright.
RUN apt-get -o Acquire::Retries=5 update \
 && apt-get -o Acquire::Retries=5 install -y --no-install-recommends --allow-downgrades \
      libasound2t64 libavcodec61 libavformat61 libavutil59 libbluetooth3 libbz2-1.0 libcubeb0 libcurl4t64 \
      libegl1 libenet7 libevdev2 libfmt10 libglx0 libhidapi-hidraw0 liblz4-1 liblzma5 liblzo2-2 \
      libmgba0.10t64 libopengl0 libpugixml1v5 libpulse0 libqt6core6t64 libqt6dbus6 libsdl2-2.0-0 \
      libsfml-network2.6 libsfml-system2.6 libspng0 libswscale8 libtinygltf6d libudev1 libusb-1.0-0 \
      libx11-6 libxi6 libxrandr2 libxxhash0 libzstd1 zlib1g \
      ca-certificates xvfb xauth libgl1-mesa-dri libasound2-plugins libxext6 libx264-164 libopus0 libturbojpeg0 libseccomp2 \
 && rm -rf /var/lib/apt/lists/* \
# Dolphin looks for its files where Debian puts them: here, where the plugin
# unpacks it.
 && mkdir -p /usr/share/games \
 && ln -s /tmp/dolphin/2503+dfsg-1+deb13u1/usr/share/games/dolphin-emu /usr/share/games/dolphin-emu
COPY --from=player /player/dolphin-player /player/test /usr/local/lib/dolphin-player/
COPY plugins/dolphin-integration/NOTICE /usr/share/doc/palantarr-plugin-dolphin-integration/NOTICE
COPY --from=build /build/target/release/palantarr-plugin-dolphin-integration /usr/local/bin/palantarr-plugin-dolphin-integration
# What a game may do once confined, and the plugin staying up with a server to
# register with (124: `timeout` ended it), tried in the image they run in.
USER 65532:65532
RUN /usr/local/lib/dolphin-player/test && rm -r /tmp/dolphin-player-* \
 && mkdir /tmp/check && /usr/local/lib/dolphin-player/dolphin-player check /tmp/check | grep -aq 'ended ready' && rm -r /tmp/check \
 && { PALANTARR_SERVER_URL=http://127.0.0.1:9 timeout 3 /usr/local/bin/palantarr-plugin-dolphin-integration || [ $? = 124 ]; }
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-dolphin-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-dolphin-integration"]
