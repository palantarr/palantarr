#!/usr/bin/env bash
# Puts in the Linux app's package what it bundles and under which licences:
#   notices.sh <AppDir>
# run in the build image (desktop/linux.Dockerfile) by `./palantarr.sh linux`,
# from desktop/, on what the package is then packed from. NOTICES.txt lists
# it all; the texts are beside it.
{
set -euo pipefail

APPDIR="$(realpath "$1")"
DOC="$APPDIR/usr/share/doc"
OUT="$DOC/palantarr"
rm -rf "$OUT"
mkdir -p "$OUT/licenses" "$OUT/crates" "$OUT/web"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# --- The distribution's packages ---

# Which package each of its files is from, by name: packed, a file is moved
# and patched, never renamed.
(cd /var/lib/dpkg/info && awk '/\/lib|\/bin\// { n = split($0, path, "/"); pkg = FILENAME; sub(/(:[^.:]*)?\.list$/, "", pkg); print path[n] "\t" pkg }' ./*.list) \
  | sed 's#\t\./#\t#' | sort -u > "$work/owners"
(cd "$APPDIR/usr" && find lib bin \( -type f -o -type l \) ! -name palantarr-desktop ! -name '*.cache' -printf '%f\n') | sort -u > "$work/packed"
join -t "$(printf '\t')" "$work/packed" "$work/owners" > "$work/found"
unknown="$(cut -f1 "$work/found" | sort -u | comm -13 - "$work/packed")"
[ -z "$unknown" ] || { echo "FAIL no package is known for: ${unknown//$'\n'/ }"; exit 1; }

cut -f2 "$work/found" | sort -u > "$work/packages"
while read -r package; do
  [ -f "/usr/share/doc/$package/copyright" ] || { echo "FAIL $package has no copyright file"; exit 1; }
  mkdir -p "$DOC/$package"
  cp -L "/usr/share/doc/$package/copyright" "$DOC/$package/copyright"
done < "$work/packages"
cp -L /usr/share/common-licenses/* "$OUT/licenses/"

# --- The app's own: Rust crates, and what its pages use ---

cargo tree --locked -p palantarr-desktop -e normal --target x86_64-unknown-linux-gnu --prefix none -f '{p}|{l}' \
  | sed 's/ (\*)$//' | grep -v '^palantarr-' | sed -E 's/ \([^|]*\)//' | sort -u | grep . > "$work/crates"
while IFS='|' read -r crate _; do
  dir="${crate/ v/-}"
  for text in "$CARGO_HOME"/registry/src/*/"$dir"/{LICEN[CS]E,licen[cs]e,COPYING,COPYRIGHT,NOTICE,UNLICENSE}*; do
    [ -f "$text" ] || continue
    mkdir -p "$OUT/crates/$dir"
    cp "$text" "$OUT/crates/$dir/"
  done
done < "$work/crates"
for license in ../web/vendor/*/LICENSE; do
  name="$(basename "$(dirname "$license")")"
  mkdir -p "$OUT/web/$name"
  cp "$license" "$OUT/web/$name/"
done
cp ../LICENSE-MIT ../LICENSE-APACHE "$OUT/"

# --- The list ---

{
  cat <<'TEXT'
palantarr is licensed under MIT or Apache-2.0, at your option (LICENSE-MIT,
LICENSE-APACHE). This package also holds the work of others, each under its
own licence, listed here.

Some of it is under the GNU GPL, FFmpeg as Ubuntu builds it, x264 and x265
among it: whoever passes this package on has the GPL's terms to meet for it,
its source included.

== Libraries and programs, from Ubuntu 22.04 ==

Unchanged but for where they look for each other. Each one's copyright and
licence: ../<package>/copyright; the licences these name: licenses/. The
source of each is Ubuntu's, by the source package and version given.

package | version | source package | source version
TEXT
  xargs dpkg-query -W -f '${binary:Package} | ${Version} | ${source:Package} | ${source:Version}\n' < "$work/packages" | sort -u
  cat <<'TEXT'

== The package's own start ==

The AppImage runtime (github.com/AppImage/type2-runtime), AppRun
(github.com/AppImage/AppImageKit) and linuxdeploy's start scripts
(github.com/linuxdeploy) are under MIT; the runtime has in it squashfuse
(BSD-2-Clause), libfuse (LGPL-2.1), zstd (BSD-3-Clause), zlib (Zlib) and
musl (MIT).

== In the app's pages ==

TEXT
  for dir in "$OUT"/web/*/; do echo "$(basename "$dir"): web/$(basename "$dir")/LICENSE"; done
  cat <<'TEXT'

== Rust crates in the app ==

With Rust's standard library (MIT or Apache-2.0). The texts each crate came
with: crates/<crate>-<version>/; one that came with none is under the
licence named.

TEXT
  sed 's/|/ | /' "$work/crates"
} > "$OUT/NOTICES.txt"
echo "ok   notices for $(wc -l < "$work/packages") packages and $(wc -l < "$work/crates") crates"
exit
}
