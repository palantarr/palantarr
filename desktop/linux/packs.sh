#!/usr/bin/env bash
# Packs the Linux app again from its AppDir, which notices.sh added to:
#   packs.sh <the folder with the AppDir and the AppImage>
# run in the build image (desktop/linux.Dockerfile) by `./palantarr.sh linux`,
# with the packer the Tauri CLI used.
{
set -euo pipefail

cd "$1"
image="$(ls ./*.AppImage)"
rm "$image"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 LDAI_OUTPUT="$image" \
  /root/.cache/tauri/linuxdeploy-plugin-appimage.AppImage --appdir ./*.AppDir
[ -x "$image" ] || { echo "FAIL $image wasn't packed again"; exit 1; }
exit
}
