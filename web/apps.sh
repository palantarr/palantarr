#!/bin/sh
# Lists the app files in a folder, for the page offering them (get/), as the
# web image starts: each one's platform (its extension), architecture and
# version (its name, where that says), size and SHA-256.
#   apps.sh [folder] [listing]
# The folder is the deployment's, mounted; with none, the listing is empty.
# A file added or replaced is listed at the next start. Reading them all
# takes a while, which the web app doesn't wait for: it's done in the
# background, the listing saying `checking` until it's there whole, or
# `failed` if one couldn't be read.
{
set -eu
apps="${1:-/srv/palantarr/apps}"
listing="${2:-/tmp/apps.json}"

entry() {
  file="${1##*/}"
  case "$file" in
    .* | *[!A-Za-z0-9._-]*) echo "apps: $file is passed over: its name isn't letters, digits, dots, - and _" >&2; return ;;
    *.apk) platform=android ;;
    *.AppImage) platform=linux ;;
    *.exe | *.msi) platform=windows ;;
    *.dmg) platform=macos ;;
    *) return ;;
  esac
  # A link could lead out of the folder: nginx won't follow one either.
  if [ -L "$1" ] || [ ! -f "$1" ] || [ ! -s "$1" ] || [ ! -r "$1" ]; then
    echo "apps: $file is passed over: it's empty, a link, or can't be read" >&2; return
  fi
  case "$file" in
    *arm64* | *aarch64*) arch=arm64 ;;
    *x86_64* | *amd64* | *x64*) arch=x86_64 ;;
    *) arch= ;;
  esac
  version="$(printf '%s' "$file" | sed -n 's/^[^0-9]*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
  size="$(wc -c <"$1")" && sha256="$(sha256sum <"$1")" || { echo "apps: $file couldn't be read" >&2; return 1; }
  printf '%s{"file":"%s","platform":"%s","arch":"%s","version":"%s","size":%s,"sha256":"%s"}' \
    "$comma" "$file" "$platform" "$arch" "$version" "$((size))" "${sha256%% *}"
  comma=,
}

list() {
  comma=
  printf '{"files":['
  for path in "$apps"/*; do entry "$path" || return 1; done
  printf ']}\n'
}

# The listing is `$1` from now, whole at any moment it's read.
is() {
  printf '%s\n' "$1" >"$listing.is"
  mv "$listing.is" "$listing"
}

if [ -d "$apps" ]; then
  is '{"files":[],"checking":true}'
  { { list >"$listing.new" && mv "$listing.new" "$listing"; } || is '{"files":[],"failed":true}'; } &
else
  is '{"files":[]}'
fi
exit
}
