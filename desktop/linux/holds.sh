#!/usr/bin/env bash
# The Linux app's package holds what it must and nothing it mustn't:
#   holds.sh <AppImage>
# run in the build image (desktop/linux.Dockerfile) by `./palantarr.sh linux`.
{
set -uo pipefail

APPIMAGE="$(realpath "$1")"
# The oldest glibc it may ask for: the build image's.
GLIBC=2.35
fail=0
bad() { echo "FAIL $1"; fail=1; }

dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
cd "$dir" || exit 1
"$APPIMAGE" --appimage-extract >/dev/null || { echo "FAIL it doesn't unpack"; exit 1; }
cd squashfs-root || exit 1

# The app, its entry and icon; WebKit whole (its processes are programs of
# their own); HTTPS for it; what it plays video and sound with.
plugins=usr/lib/gstreamer-1.0
for want in AppRun palantarr.desktop .DirIcon usr/bin/palantarr-desktop \
  usr/lib/libwebkit2gtk-4.1.so.0 usr/lib/libjavascriptcoregtk-4.1.so.0 usr/lib/libmanette-0.2.so.0 \
  usr/lib/*/webkit2gtk-4.1/WebKitWebProcess usr/lib/*/webkit2gtk-4.1/WebKitNetworkProcess \
  usr/lib/*/webkit2gtk-4.1/injected-bundle/libwebkit2gtkinjectedbundle.so \
  usr/lib/gio/modules/libgiognutls.so \
  usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner \
  "$plugins"/libgst{app,playback,typefindfunctions,audioconvert,audioresample,autodetect,pulseaudio,opengl}.so \
  "$plugins"/libgst{isomp4,matroska,audioparsers,videoparsersbad,libav,vpx,opus,ogg,vorbis,flac,mpg123}.so; do
  [ -e "$want" ] || bad "it lacks $want"
done

# What it bundles, and under which licences (notices.sh).
doc=usr/share/doc
for want in palantarr/NOTICES.txt palantarr/licenses/GPL-2 libwebkit2gtk-4.1-0/copyright libavcodec58/copyright; do
  [ -s "$doc/$want" ] || bad "it lacks $doc/$want"
done

# The machine's own, which its graphics drivers are built against.
for lib in 'libwayland-*' 'libEGL.*' 'libGL.*' 'libGLX*' 'libgbm.*' 'libdrm.*' 'libstdc++.*' 'libc.so*'; do
  found="$(find usr/lib -name "$lib" -printf '%p ')"
  [ -z "$found" ] || bad "it holds the machine's own: $found"
done

# Nothing in it asks for a newer glibc.
newest="$(find . -type f \( -name '*.so*' -o -perm -u+x \) -exec objdump -T {} + 2>/dev/null \
  | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
[ -n "$newest" ] || bad "no glibc version was read from it"
[ "$(printf '%s\n' "GLIBC_$GLIBC" "$newest" | sort -V | tail -1)" = "GLIBC_$GLIBC" ] || bad "it needs $newest, past $GLIBC"

[ "$fail" = 0 ] && echo "ok   the package holds the app, its WebView and codecs; it needs glibc ${newest#GLIBC_}"
exit "$fail"
}
