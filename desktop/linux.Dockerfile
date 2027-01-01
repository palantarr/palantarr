# Builds the Linux app: the pinned Rust toolchain on the oldest Ubuntu with
# the WebView Tauri needs (WebKitGTK 4.1), so the package runs on any glibc
# from 2.35 on, that WebView and its codecs, and the Tauri CLI with the tools
# it packs an AppImage with. Nothing is installed on the host; the repository
# is mounted in to build (`./palantarr.sh linux`).

ARG RUST_IMAGE
FROM ${RUST_IMAGE} AS rust

FROM ubuntu:22.04@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f

# The GStreamer packages are what WebKit plays with; every plugin installed
# here is packed. libav has the decoders (H.264, AAC), bad the parsers they need.
# The driver isn't packed: it's what desktop/linux/starts.sh asks the window with.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates cmake curl file git patchelf pkg-config \
      libwebkit2gtk-4.1-dev librsvg2-dev \
      gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
      gstreamer1.0-gl gstreamer1.0-libav \
      webkit2gtk-driver \
 && rm -rf /var/lib/apt/lists/*

COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

# As android.Dockerfile's.
ARG TAURI_CLI=2.12.4
RUN cargo install tauri-cli --version "${TAURI_CLI}" --locked

# What the CLI would fetch as it packs, unchecked: found here, it doesn't. The
# names are the ones that version looks for.
ARG LINUXDEPLOY=07333c6
ARG LINUXDEPLOY_SHA256=36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62
ARG APPRUN_SHA256=f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f
ARG APPIMAGE_PLUGIN=1-alpha-20250213-1
ARG APPIMAGE_PLUGIN_SHA256=992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3
ARG RUNTIME=20251108
ARG RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
RUN mkdir -p /root/.cache/tauri && cd /root/.cache/tauri \
 && binaries=https://github.com/tauri-apps/binary-releases/releases/download \
 && curl -fsSLo "linuxdeploy-${LINUXDEPLOY}-x86_64.AppImage" "${binaries}/linuxdeploy-${LINUXDEPLOY}/linuxdeploy-x86_64.AppImage" \
 && curl -fsSLo AppRun-x86_64 "${binaries}/apprun-old/AppRun-x86_64" \
 && curl -fsSLo linuxdeploy-plugin-appimage.AppImage "https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/${APPIMAGE_PLUGIN}/linuxdeploy-plugin-appimage-x86_64.AppImage" \
 && curl -fsSLo runtime-x86_64 "https://github.com/AppImage/type2-runtime/releases/download/${RUNTIME}/runtime-x86_64" \
 && { echo "${LINUXDEPLOY_SHA256}  linuxdeploy-${LINUXDEPLOY}-x86_64.AppImage"; \
      echo "${APPRUN_SHA256}  AppRun-x86_64"; \
      echo "${APPIMAGE_PLUGIN_SHA256}  linuxdeploy-plugin-appimage.AppImage"; \
      echo "${RUNTIME_SHA256}  runtime-x86_64"; } | sha256sum -c - \
 && chmod +x ./*

# The runtime at the package's head, which its packer would fetch too.
ENV LDAI_RUNTIME_FILE=/root/.cache/tauri/runtime-x86_64

# The machine's own, as its Mesa needs: with older ones packed beside it, the
# window is blank or the app stops (EGL_BAD_PARAMETER).
ENV LINUXDEPLOY_EXCLUDED_LIBRARIES=libwayland-*.so*

# rust-toolchain.toml's components, and what the app's tests build plugins
# for: fetched here, not by every build.
RUN rustup component add rustfmt clippy && rustup target add wasm32-wasip2

WORKDIR /w/desktop
