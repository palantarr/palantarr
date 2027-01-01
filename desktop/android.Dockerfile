# Builds the Android app: the pinned Rust toolchain, its Android targets, a
# JDK, the Android SDK and NDK, and the Tauri CLI. Nothing is installed on the
# host; the repository is mounted in to build (`./palantarr.sh android`).
#
# The Android SDK's packages are only installed once their license is
# accepted, so this refuses to build unless ANDROID_ACCEPT_LICENSES=yes is
# passed, by whoever has read and accepted it.

ARG RUST_IMAGE
FROM ${RUST_IMAGE}

ARG ANDROID_ACCEPT_LICENSES
RUN test "$ANDROID_ACCEPT_LICENSES" = "yes" || { \
      echo "The Android SDK's license must be accepted: build with --build-arg ANDROID_ACCEPT_LICENSES=yes" >&2; exit 1; }

RUN apt-get update \
 && apt-get install -y --no-install-recommends openjdk-17-jdk-headless unzip \
 && rm -rf /var/lib/apt/lists/*

ARG CMDLINE_TOOLS=11076708
ARG CMDLINE_TOOLS_SHA256=2d2d50857e4eb553af5a6dc3ad507a17adf43d115264b1afc116f95c92e5e258
ARG ANDROID_PLATFORM=34
ARG BUILD_TOOLS=34.0.0
ARG NDK=27.2.12479018
ENV JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64 \
    ANDROID_HOME=/opt/android-sdk \
    NDK_HOME=/opt/android-sdk/ndk/${NDK}
ENV PATH=${ANDROID_HOME}/cmdline-tools/latest/bin:${ANDROID_HOME}/platform-tools:${PATH}

RUN curl -fsSLo /tmp/tools.zip "https://dl.google.com/android/repository/commandlinetools-linux-${CMDLINE_TOOLS}_latest.zip" \
 && echo "${CMDLINE_TOOLS_SHA256}  /tmp/tools.zip" | sha256sum -c - \
 && mkdir -p "${ANDROID_HOME}/cmdline-tools" \
 && unzip -q /tmp/tools.zip -d /tmp/tools \
 && mv /tmp/tools/cmdline-tools "${ANDROID_HOME}/cmdline-tools/latest" \
 && rm -rf /tmp/tools /tmp/tools.zip \
 && yes | sdkmanager --licenses > /dev/null \
 && sdkmanager --install "platform-tools" "platforms;android-${ANDROID_PLATFORM}" "build-tools;${BUILD_TOOLS}" "ndk;${NDK}" > /dev/null

RUN rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android

ARG TAURI_CLI=2.12.4
RUN cargo install tauri-cli --version "${TAURI_CLI}" --locked

WORKDIR /w/desktop
