# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

# VLC, its Blu-ray library's Java and a Java to run it: Debian's own packages,
# from a dated snapshot, so that every build has the same ones and their
# sources stay at the same address (NOTICE). None of them undoes a disc's
# encryption, and the check below holds the image to it.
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
      gcc make pkg-config libc6-dev libvlc-dev libvlccore-dev libbluray-dev libdvdread-dev libx264-dev libopus-dev \
      libturbojpeg0-dev libseccomp-dev
COPY crates/session-program/c /shared
COPY plugins/vlc-integration/player /player
RUN make -C /player SHARED=/shared && make -C /player SHARED=/shared test

FROM debian
# Each package's licence stays, in /usr/share/doc/<package>/copyright.
RUN apt-get -o Acquire::Retries=5 update \
 && apt-get -o Acquire::Retries=5 install -y --no-install-recommends --allow-downgrades \
      libvlc5 vlc-plugin-base libbluray-bdj openjdk-21-jre libdvdread8t64 libx264-164 libopus0 libturbojpeg0 libseccomp2 \
      fonts-dejavu-core \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /usr/local/lib/disc-player \
 && ln -s /usr/lib/jvm/java-21-openjdk-* /usr/local/lib/disc-player/java \
 && test -d /usr/local/lib/disc-player/java/lib \
 && ! find / -xdev \( -name 'libaacs*' -o -name 'libbdplus*' -o -name 'libdvdcss*' -o -iname 'keydb.cfg' \) | read -r found
COPY --from=player /player/disc-player /player/test /usr/local/lib/disc-player/
COPY --from=player /player/modules /usr/local/lib/disc-player/modules
COPY plugins/vlc-integration/NOTICE /usr/share/doc/palantarr-plugin-vlc-integration/NOTICE
COPY --from=build /build/target/release/palantarr-plugin-vlc-integration /usr/local/bin/palantarr-plugin-vlc-integration
# What it may do once confined, tried in the image it runs in.
USER 65532:65532
RUN /usr/local/lib/disc-player/test && rm -r /tmp/disc-test-*
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-vlc-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-vlc-integration"]
