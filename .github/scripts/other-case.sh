#!/usr/bin/env bash
# Runs a command with its temporary folders on a disk that takes case the
# other way than this system's own: ignoring it on Linux, heeding it on
# Windows.
#
#   bash .github/scripts/other-case.sh cargo test -p palantarr-file-ops
#
# On Linux the disk is an image, mounted as root (sudo, without a password):
# ext4 that folds case, or XFS where the kernel's can't. In CI one that can't
# be made fails; elsewhere it's said, and the command isn't run.
{
set -euo pipefail

without() {
  echo "other-case.sh: $1: not run on a disk that takes case the other way: $COMMAND" >&2
  [ -z "${CI:-}" ] || exit 1
  exit 0
}

COMMAND="$*"
at="$(mktemp -d)"
disk="$at/disk"
mkdir "$disk"
as_root=()
mounted=

clean() {
  [ -z "$mounted" ] || "${as_root[@]}" umount "$disk"
  rm -rf "$at"
}
trap clean EXIT

# Mounts the image, with a folder of ours on it.
mounts() {
  "${as_root[@]}" mount -o loop "$at/image" "$disk" 2>/dev/null || return 1
  mounted=1
  "${as_root[@]}" mkdir "$disk/tmp"
}

folding() {
  mkfs.ext4 -q -F -O casefold -E encoding=utf8 "$at/image" 2>/dev/null && mounts &&
    "${as_root[@]}" chattr +F "$disk/tmp"
}

xfs() {
  mkfs.xfs -q -f -n version=ci "$at/image" 2>/dev/null && mounts
}

case "$(uname -s)" in
  Linux)
    ignoring=1
    if [ "$(id -u)" != 0 ]; then
      as_root=(sudo -n)
      sudo -n true 2>/dev/null || without "no sudo without a password"
    fi
    truncate -s 4G "$at/image"
    folding || xfs || without "no disk that ignores case can be mounted"
    "${as_root[@]}" chown "$(id -u):$(id -g)" "$disk/tmp"
    export TMPDIR="$disk/tmp"
    ;;
  MINGW* | MSYS*)
    ignoring=
    mkdir "$disk/tmp"
    fsutil.exe file setCaseSensitiveInfo "$(cygpath -w "$disk/tmp")" enable >/dev/null || without "no folder that heeds case"
    TMP="$(cygpath -w "$disk/tmp")"
    TEMP="$TMP"
    export TMP TEMP
    ;;
  *) without "no such disk is made on $(uname -s)" ;;
esac

# It does take case so, or nothing here is shown.
touch "$disk/tmp/probe"
takes=
[ ! -e "$disk/tmp/PROBE" ] || takes=1
rm "$disk/tmp/probe"
[ "$takes" = "$ignoring" ] || { echo "other-case.sh: $disk takes case as this system does" >&2; exit 1; }

"$@"
exit
}
