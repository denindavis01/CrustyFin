#!/bin/bash
# Opens the AppImage in a bare Ubuntu 22.04 (glibc 2.35, no libxkbcommon-x11), with no network, as
# the AppImage catalog's test does, and then with the system's own keyboard library installed.
# test_appimage.sh <AppImage> <folder for the screenshots>
set -euo pipefail

appimage=$(realpath "$1")
mkdir -p "$2"
shots=$(realpath "$2")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/Dockerfile" <<'DOCKER'
FROM ubuntu:22.04 AS bare
RUN apt-get update && apt-get install -y --no-install-recommends \
    xvfb icewm xdotool imagemagick procps fontconfig fonts-dejavu-core \
    libssl3 libgcc-s1 libvulkan1 mesa-vulkan-drivers
FROM bare AS full
RUN apt-get install -y --no-install-recommends libxkbcommon-x11-0
DOCKER

cat > "$work/run.sh" <<'RUN'
set -eu
want=$1
if [ "$want" = bundled ] && ldconfig -p | grep -q libxkbcommon-x11; then
  echo "This system has libxkbcommon-x11, so it can't show that the image works without it"; exit 1
fi
# Without Composite, windows are 24 bits deep. This Mesa's software driver can draw only to those
# (it passes a fixed depth of 24 to xcb_put_image); graphics cards take another path.
Xvfb :99 -screen 0 1280x800x24 -extension Composite >/dev/null 2>&1 &
export DISPLAY=:99
for _ in $(seq 50); do xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep 0.2; done
icewm >/dev/null 2>&1 &
# Containers have no FUSE to mount the image with.
APPIMAGE_EXTRACT_AND_RUN=1 /app.AppImage >/tmp/app.log 2>&1 &
window=
for _ in $(seq 150); do
  window=$(xdotool search --onlyvisible --name CrustyFin 2>/dev/null | head -1) && [ -n "$window" ] && break
  sleep 0.2
done
sleep 3
# With no input at all, GPUI may leave its first events unread and draw nothing.
xdotool mousemove 500 400
sleep 2
import -window root "/shots/$want.png" || true
cat /tmp/app.log
[ -n "$window" ] || { echo "No window appeared"; exit 1; }
pid=$(pgrep -x crustyfin) || { echo "CrustyFin is no longer running"; exit 1; }
# The middle of the window, without its frame. An empty one has a single colour.
colors=$(convert "/shots/$want.png" -crop 1000x600+100+100 -format %k info:)
echo "Colours in the window: $colors"
[ "$colors" -gt 500 ] || { echo "The window is empty"; exit 1; }
# One path each, all from the same place.
used=$(awk '/libxkbcommon-x11|libxkbcommon\.so|libxcb-xkb/ { print $6 }' "/proc/$pid/maps" | sort -u)
echo "$used"
case "$want" in
  bundled) from='^/tmp/appimage_extracted_[^/]*/usr/lib/lib' ;;
  system) from='^/usr/lib/x86_64-linux-gnu/lib' ;;
esac
[ "$(echo "$used" | wc -l)" = 3 ] && [ "$(echo "$used" | grep -c "$from")" = 3 ] ||
  { echo "Expected the three $want keyboard libraries"; exit 1; }
echo "The window opened, with the $want keyboard libraries"
RUN

check() {
  docker build -q --target "$1" -t "crustyfin-appimage-$1" "$work" >/dev/null
  docker run --rm --network none -v "$appimage:/app.AppImage:ro" -v "$work/run.sh:/run.sh:ro" \
    -v "$shots:/shots" "crustyfin-appimage-$1" bash /run.sh "$2"
}
check bare bundled
check full system
