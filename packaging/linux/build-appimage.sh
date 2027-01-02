#!/bin/bash
# Packs CrustyFin as an AppImage, with the .zsync file that AppImage tools update it with:
# build-appimage.sh <crustyfin binary> <output folder>
# Leaves appimagetool and the runtime in <output folder>/appimage_tools. Both are pinned by checksum;
# appimagetool brings the zsyncmake it uses.
set -euo pipefail

APPIMAGETOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
# Where the tools look for a newer version: this file in the latest release.
# https://github.com/AppImage/AppImageSpec/blob/master/draft.md#github-releases
UPDATE_INFORMATION='gh-releases-zsync|denindavis01|CrustyFin|latest|CrustyFin-x86_64.AppImage.zsync'

here=$(dirname "$(realpath "$0")")
binary=$(realpath "$1")
mkdir -p "$2"
cd "$2"

mkdir -p appimage_tools AppDir/usr/bin
curl -fsSL -o appimage_tools/appimagetool "$APPIMAGETOOL_URL"
curl -fsSL -o appimage_tools/runtime "$RUNTIME_URL"
echo "$APPIMAGETOOL_SHA256  appimage_tools/appimagetool" | sha256sum -c -
echo "$RUNTIME_SHA256  appimage_tools/runtime" | sha256sum -c -
chmod +x appimage_tools/appimagetool

install -m755 "$binary" AppDir/usr/bin/crustyfin
install -m755 "$here/AppRun" AppDir/AppRun
"$here/bundle-keyboard-libs.sh" AppDir
install -m644 "$here/../macos/icon.png" AppDir/crustyfin.png
install -m644 "$here/com.crustyfin.desktop.desktop" AppDir/com.crustyfin.desktop.desktop

# Writes the .zsync file to the current folder, last of all. Nothing may change the image after that.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 appimage_tools/appimagetool --no-appstream \
  --updateinformation "$UPDATE_INFORMATION" \
  --runtime-file appimage_tools/runtime AppDir CrustyFin-x86_64.AppImage

# The image must open and hold the binary just built.
./CrustyFin-x86_64.AppImage --appimage-extract usr/bin/crustyfin >/dev/null
cmp squashfs-root/usr/bin/crustyfin "$binary"
rm -rf squashfs-root
