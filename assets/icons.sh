#!/usr/bin/env bash
# Writes every logo copy and raster palantarr ships from the SVG sources in
# this folder. The outputs are committed (Tauri needs them on disk); running
# this is the only way they change.
#
#   logo.svg, logo-blink.svg          the full logo: the web app and sites
#   logo-orb.svg                      the globe only: favicons, the desktop app and
#                                     Android's notifications
#
# Runs Tauri's icon generator in a container (no install), pinned below.
#
#   ./assets/icons.sh
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
TAURI_CLI="@tauri-apps/cli@2.12.4"

# The web app uses the SVGs as they are: copies, not renders.
cp "$HERE/logo.svg" "$REPO/web/assets/logo.svg"
cp "$HERE/logo-blink.svg" "$REPO/web/assets/logo-blink.svg"
cp "$HERE/logo-orb.svg" "$REPO/web/favicon.svg"

# Android's notifications: painted in one colour by its shape alone, so the
# globe's disc with the eye cut out of it, and the iris in that.
notification() {
  local orb="$HERE/logo-orb.svg" size eye globe iris
  size="$(sed -nE 's/^<svg .*viewBox="([^"]+)".*/\1/p' "$orb")"
  eye="$(sed -nE 's/.*<clipPath id="eyeclip"><path d="([^"]+)".*/\1/p' "$orb")"
  globe="$(sed -nE '0,/<circle /s/.*<circle cx="([0-9.]+)" cy="([0-9.]+)" r="([0-9.]+)".*/\1 \2 \3/p' "$orb")"
  iris="$(sed -nE 's/.*id="irisshade".* cx="([0-9.]+)" cy="([0-9.]+)" r="([0-9.]+)".*/\1 \2 \3/p' "$orb")"
  [ -n "$size" ] && [ -n "$eye" ] && [ -n "$globe" ] && [ -n "$iris" ] || { echo "logo-orb.svg: no globe, eye or iris where they were" >&2; return 1; }
  awk -v size="$size" -v eye="$eye" -v globe="$globe" -v iris="$iris" '
    function disc(of, c) { split(of, c, " "); return sprintf("M%s %s a%s %s 0 1 0 %s 0 a%s %s 0 1 0 -%s 0 Z", c[1] - c[3], c[2], c[3], c[3], 2 * c[3], c[3], c[3], 2 * c[3]) }
    BEGIN {
      split(size, v, " ")
      print "<!-- Made by assets/icons.sh from logo-orb.svg. -->"
      print "<vector xmlns:android=\"http://schemas.android.com/apk/res/android\""
      printf "    android:width=\"24dp\" android:height=\"24dp\" android:viewportWidth=\"%s\" android:viewportHeight=\"%s\">\n", v[3], v[4]
      printf "    <group android:translateX=\"-%s\" android:translateY=\"-%s\">\n", v[1], v[2]
      printf "        <path android:fillColor=\"#FFFFFFFF\" android:fillType=\"evenOdd\" android:pathData=\"%s %s\"/>\n", disc(globe), eye
      printf "        <path android:fillColor=\"#FFFFFFFF\" android:pathData=\"%s\"/>\n", disc(iris)
      print "    </group>"
      print "</vector>"
    }' </dev/null
}
drawable="$REPO/desktop/android/android/src/main/res/drawable"
mkdir -p "$drawable"
notification >"$drawable/palantarr_notification.xml"

# Rasters: from the globe, its iris's CSS variable resolved to its fallback
# (a renderer outside a browser may not resolve it).
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
sed -E 's/var\(--palantarr-iris, *([^)]+)\)/\1/g' "$HERE/logo-orb.svg" >"$work/orb.svg"

# The full set, then the touch icon (asking for a size writes only that).
# On Git Bash, Docker wants a Windows path, and no path rewriting.
mount="$work"
command -v cygpath >/dev/null 2>&1 && mount="$(cygpath -w "$work")"
MSYS_NO_PATHCONV=1 docker run --rm -v "$mount:/w" -w /w node:22@sha256:7c400d78797d8cbe3f6bb21d2227b86af4cd24b0014cc9f62ff989cc16de988e sh -c \
  "npx --yes $TAURI_CLI icon orb.svg --output out && npx --yes $TAURI_CLI icon orb.svg --output touch --png 180" \
  >/dev/null 2>&1

# The desktop app: what tauri.conf.json lists (and macOS's .icns).
icons="$REPO/desktop/icons"
rm -f "$icons"/*.png "$icons"/*.ico "$icons"/*.icns
for f in 32x32.png 128x128.png 128x128@2x.png icon.png icon.ico icon.icns; do
  cp "$work/out/$f" "$icons/$f"
done

# Favicons beside the SVG one: PNG for older browsers, a touch icon, an ICO.
cp "$work/out/32x32.png" "$REPO/web/favicon-32.png"
cp "$work/touch/180x180.png" "$REPO/web/apple-touch-icon.png"
cp "$work/out/icon.ico" "$REPO/web/favicon.ico"

echo "written: web/assets/logo.svg, logo-blink.svg; web/favicon.svg, favicon-32.png, apple-touch-icon.png, favicon.ico; desktop/icons/*; desktop/android/.../palantarr_notification.xml"
exit
}
