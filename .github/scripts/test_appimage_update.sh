#!/bin/bash
# Updates an older AppImage to this one with AppImageUpdate, the reference tool, in a container
# without network where a local server stands in for GitHub.
# test_appimage_update.sh <AppImage> <folder with appimagetool and runtime>
# The .zsync file has to be beside the AppImage.
set -euo pipefail

UPDATETOOL_URL=https://github.com/AppImageCommunity/AppImageUpdate/releases/download/2.0.0-alpha-1-20251018/appimageupdatetool-x86_64.AppImage
UPDATETOOL_SHA256=d976cdac667b03dee8cb23fb95ef74b042c406c5cbab3ff294d2b16efeaff84f

appimage=$(realpath "$1")
tools=$(realpath "$2")
scripts=$(dirname "$(realpath "$0")")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/release" "$work/older"

curl -fsSL --retry 3 -o "$work/updatetool" "$UPDATETOOL_URL"
echo "$UPDATETOOL_SHA256  $work/updatetool" | sha256sum -c -
chmod +x "$work/updatetool"

# The release, with a file before and after the two that matter.
cp "$appimage" "$appimage.zsync" "$work/release/"
echo other > "$work/release/CrustyFin-linux-x86_64.tar.gz"
echo other > "$work/release/SHA256SUMS.txt"

# The older version has the same update information and differs in one file.
information=$("$appimage" --appimage-updateinformation)
(
  cd "$work/older"
  "$appimage" --appimage-extract >/dev/null
  head -c 1000000 /dev/urandom > squashfs-root/only-in-the-older-version
  ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tools/appimagetool" --no-appstream \
    --updateinformation "$information" --runtime-file "$tools/runtime" \
    squashfs-root CrustyFin-x86_64.AppImage
)

cat > "$work/Dockerfile" <<'DOCKER'
FROM ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates openssl python3
DOCKER

cat > "$work/run.sh" <<'RUN'
set -eu
hosts="api.github.com github.com release-assets.githubusercontent.com"
echo "127.0.0.1 $hosts" >> /etc/hosts
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=Stand-in for GitHub" \
  -addext "subjectAltName=$(printf 'DNS:%s,' $hosts | sed 's/,$//')" \
  -keyout /tmp/key.pem -out /usr/local/share/ca-certificates/stand-in.crt 2>/dev/null
update-ca-certificates >/dev/null 2>&1
touch /tmp/sent.log
python3 /server.py /release /usr/local/share/ca-certificates/stand-in.crt /tmp/key.pem /tmp/sent.log \
  2>/tmp/server.log &
for _ in $(seq 50); do python3 -c 'import socket; socket.create_connection(("127.0.0.1", 443))' 2>/dev/null && break; sleep 0.2; done

fail() { echo "$1"; cat /tmp/server.log; exit 1; }
export APPIMAGE_EXTRACT_AND_RUN=1
mkdir /apps
app=/apps/CrustyFin-x86_64.AppImage
new=/release/CrustyFin-x86_64.AppImage
cp /older/CrustyFin-x86_64.AppImage "$app"
chmod 755 "$app"
if cmp -s "$app" "$new"; then fail "The older version is the same as the new one"; fi

# 1 means that there is an update, 0 that there is none.
code=0; /updatetool --check-for-update "$app" || code=$?
[ "$code" = 1 ] || fail "Looking for an update gave $code instead of 1"
/updatetool --overwrite "$app" || fail "The update failed"
cmp "$app" "$new" || fail "The updated file isn't the one in the release"
[ -x "$app" ] || fail "The updated file can't be started"
code=0; /updatetool --check-for-update "$app" || code=$?
[ "$code" = 0 ] || fail "Looking for an update after the update gave $code instead of 0"

sent=$(awk '$1 == "CrustyFin-x86_64.AppImage" { n += $2 } END { print n + 0 }' /tmp/sent.log)
size=$(stat -c %s "$new")
echo "Updated by downloading $sent of $size bytes"
[ "$sent" -gt 0 ] && [ "$sent" -lt $((size / 2)) ] || fail "Expected to download only what changed"
RUN

docker build -q -t crustyfin-appimage-update "$work" >/dev/null
docker run --rm --network none -v "$work/release:/release:ro" -v "$work/older:/older:ro" \
  -v "$work/updatetool:/updatetool:ro" -v "$work/run.sh:/run.sh:ro" \
  -v "$scripts/fake_github_release.py:/server.py:ro" crustyfin-appimage-update bash /run.sh
