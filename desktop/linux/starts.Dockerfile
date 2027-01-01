# A machine to start the Linux app on that isn't the one it was built on: Arch,
# as SteamOS is, as it was on a day, with a screen of its own drawn by Mesa in
# software, and none of what the package is to bring (GTK, WebKit, GStreamer).
# The driver is from the build image, whose WebKit the package has.

ARG BUILD_IMAGE
FROM ${BUILD_IMAGE} AS build

FROM archlinux:base@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334
RUN echo 'Server=https://archive.archlinux.org/repos/2026/12/22/$repo/os/$arch' > /etc/pacman.d/mirrorlist \
 && pacman -Syu --noconfirm --noprogressbar \
      alsa-lib dbus fontconfig freetype2 fribidi harfbuzz imagemagick jq libglvnd mesa ttf-dejavu xorg-server-xvfb \
 && pacman -Scc --noconfirm \
 && ! pacman -Qq gtk3 webkit2gtk-4.1 gstreamer 2>/dev/null \
 && useradd -m deck
COPY --from=build /usr/bin/WebKitWebDriver /usr/local/bin/
USER deck
WORKDIR /home/deck
ENV DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1
