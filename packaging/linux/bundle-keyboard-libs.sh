#!/bin/sh
# Puts the keyboard libraries AppRun falls back to into an AppDir: bundle-keyboard-libs.sh <AppDir>
# They are Ubuntu 22.04's builds, because Ubuntu 24.04's need glibc 2.38. All three come from one
# release: libxkbcommon-x11 only works with the libxkbcommon it was built with.
set -eu

appdir=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

while read -r sha256 package file; do
	# Launchpad keeps every published build at a fixed address.
	curl -fsSL --retry 3 -o "$work/$file" "https://launchpad.net/ubuntu/+archive/primary/+files/$file"
	echo "$sha256  $work/$file" | sha256sum -c -
	dpkg-deb -x "$work/$file" "$work/root"
	install -Dm644 "$work/root/usr/share/doc/$package/copyright" "$appdir/usr/share/doc/$package/copyright"
done <<'DEBS'
a0470edb237d52b71ad41f755c043164abed01423585ed5ea19525b3baaf84f7 libxkbcommon0 libxkbcommon0_1.4.0-1_amd64.deb
e29c40fab6e0f055218aee4c7e60cd61ea82283229d7ac7ac02e226e92a5b0d5 libxkbcommon-x11-0 libxkbcommon-x11-0_1.4.0-1_amd64.deb
4cf69af3ff6a60b63f9f6ea6e7d27471114c6bcbcf3f981f7b88f361029e5eb8 libxcb-xkb1 libxcb-xkb1_1.14-3ubuntu3_amd64.deb
DEBS

for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
	install -Dm644 "$work/root/usr/lib/x86_64-linux-gnu/$lib" "$appdir/usr/lib/$lib"
done
