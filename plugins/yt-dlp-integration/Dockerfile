# Built by docker-bake.hcl, which supplies the workspace-build (every
# binary, compiled once) and runtime bases; context is the repo root.
FROM workspace-build AS build

# yt-dlp itself: the standalone build (no Python needed), unpacked, so it
# runs on the pod's read-only filesystem without extracting to /tmp; and
# deno, the JavaScript runtime yt-dlp runs YouTube's pages with (found on
# its PATH). Each a release at least two weeks old, held to its published
# SHA-256.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS yt-dlp
ARG YT_DLP_VERSION=2026.12.12
ARG YT_DLP_SHA256=37490532c844b62736f0625b355ef7af7f9006ffc7a7fcb51a4a0edd07294367
ARG DENO_VERSION=2.9.8
ARG DENO_SHA256=e890975bc2549807bbcc0b584ffafda72cc7c93349dd99c80483dd784f6c4609
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl unzip && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL -o /tmp/yt-dlp.zip "https://github.com/yt-dlp/yt-dlp/releases/download/${YT_DLP_VERSION}/yt-dlp_linux.zip" \
 && echo "${YT_DLP_SHA256}  /tmp/yt-dlp.zip" | sha256sum -c - \
 && mkdir -p /opt/yt-dlp && unzip -q /tmp/yt-dlp.zip -d /opt/yt-dlp \
 && exe="$(find /opt/yt-dlp -maxdepth 2 -type f -name 'yt-dlp_linux' | head -1)" \
 && test -n "$exe" && chmod 0755 "$exe" \
 && ln -s "$exe" /opt/yt-dlp/yt-dlp \
 && curl -fsSL -o /tmp/deno.zip "https://github.com/denoland/deno/releases/download/v${DENO_VERSION}/deno-x86_64-unknown-linux-gnu.zip" \
 && echo "${DENO_SHA256}  /tmp/deno.zip" | sha256sum -c - \
 && mkdir -p /opt/deno && unzip -q /tmp/deno.zip -d /opt/deno && chmod 0755 /opt/deno/deno

# ffmpeg, which yt-dlp merges a separate video and audio with (the default
# format, bestvideo+bestaudio): a static build, needing no libraries.
FROM mwader/static-ffmpeg:8.1@sha256:6fb848850b647688910ccf88112a96afe5ee46bcd54ee41daf875cac98b02bff AS ffmpeg

FROM runtime
COPY --from=yt-dlp /opt/yt-dlp /opt/yt-dlp
COPY --from=ffmpeg /ffmpeg /ffprobe /usr/local/bin/
COPY --from=yt-dlp /opt/deno/deno /usr/local/bin/deno
# The one library it needs that the distroless base lacks (same Debian release).
COPY --from=yt-dlp /lib/x86_64-linux-gnu/libz.so.1* /lib/x86_64-linux-gnu/
ENV PATH=/opt/yt-dlp:/usr/local/bin:/usr/bin:/bin
COPY --from=build /build/target/release/palantarr-plugin-yt-dlp-integration /usr/local/bin/palantarr-plugin-yt-dlp-integration
# Compose and Docker ask the binary itself: distroless has no shell.
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s CMD ["/usr/local/bin/palantarr-plugin-yt-dlp-integration", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/palantarr-plugin-yt-dlp-integration"]
