#!/usr/bin/env bash
# Builds libs/<abi>/libffmpegJNI.so, the sound decoders many phones lack. See README.md.
#
# Usage: build.sh [abi...]    without any: all four
# Runs on Linux, macOS and Git Bash. Needs the NDK of app/build.gradle.kts (or ANDROID_NDK_HOME),
# make (gmake) and a C compiler for this computer.
set -euo pipefail

VERSION=6.1.7
SHA256=bda602e66efa78163a8c6d3280b984f75e680d6fe4d521761fa8d72c816e2e08
DECODERS=(ac3 eac3 dca mlp truehd alac)
API=25

here=$(cd "$(dirname "$0")" && pwd)
work=$here/build
ndk_version=$(sed -n 's/.*ndkVersion = "\(.*\)"/\1/p' "$here/../app/build.gradle.kts")
sdk=${ANDROID_HOME:-${LOCALAPPDATA:-$HOME}/Android/Sdk}
ndk=${ANDROID_NDK_HOME:-$sdk/ndk/$ndk_version}
exe=
case $(uname -s) in
    Linux) host=linux-x86_64 ;;
    Darwin) host=darwin-x86_64 ;;
    # FFmpeg can't be built with a space in a path, and a user's folder may have one.
    *) host=windows-x86_64 exe=.exe ndk=$(cygpath -ms "$ndk") ;;
esac
bin=$ndk/toolchains/llvm/prebuilt/$host/bin
[ -e "$bin/clang$exe" ] || { echo "build.sh: no NDK at $ndk" >&2; exit 1; }
make=$(command -v gmake || command -v make)
jobs=$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)

mkdir -p "$work"
tarball=$work/ffmpeg-$VERSION.tar.xz
[ -e "$tarball" ] || curl -fsSL --retry 5 --retry-all-errors -C - -o "$tarball" "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
if command -v sha256sum >/dev/null; then sum=$(sha256sum <"$tarball"); else sum=$(shasum -a 256 <"$tarball"); fi
[ "${sum%% *}" = "$SHA256" ] || { echo "build.sh: $tarball isn't FFmpeg $VERSION, or not all of it" >&2; exit 1; }

build() {
    local abi=$1 target arch extra=()
    case $abi in
        arm64-v8a) target=aarch64-linux-android arch=aarch64 ;;
        armeabi-v7a) target=armv7a-linux-androideabi arch=arm extra=(--cpu=armv7-a) ;;
        # Only emulators use these, so they do without the fast paths, which need nasm.
        x86_64) target=x86_64-linux-android arch=x86_64 extra=(--disable-asm) ;;
        x86) target=i686-linux-android arch=x86 extra=(--disable-asm) ;;
        *) echo "build.sh: unknown processor $abi" >&2; return 1 ;;
    esac
    local flags="--target=$target$API" dir=$work/$abi
    rm -rf "$dir" && mkdir -p "$dir/tmp" "$here/libs/$abi"
    tar -xJf "$tarball" -C "$dir" --strip-components=1
    cd "$dir"
    TMPDIR=$dir/tmp ./configure --enable-cross-compile --target-os=android --arch="$arch" "${extra[@]}" \
        --cc="$bin/clang$exe" --cxx="$bin/clang++$exe" --ar="$bin/llvm-ar$exe" --nm="$bin/llvm-nm$exe" \
        --ranlib="$bin/llvm-ranlib$exe" --strip="$bin/llvm-strip$exe" --host-cc="${HOST_CC:-gcc}" --pkg-config=false \
        --extra-cflags="$flags" --extra-ldflags="$flags" --enable-pic --enable-static --disable-shared \
        --disable-everything --disable-autodetect --disable-doc --disable-programs --disable-avdevice --disable-avformat \
        --disable-swscale --disable-postproc --disable-avfilter --disable-symver --enable-swresample \
        $(printf -- '--enable-decoder=%s ' "${DECODERS[@]}")
    # Where .S and .s are one name, make asks for the second, which isn't preprocessed.
    sed -i.bak 's/^AS_C=-c$/AS_C=-x assembler-with-cpp -c/' ffbuild/config.mak
    "$make" -j"$(((jobs + count - 1) / count))"
    # The same as Media3's CMakeLists.txt does. FFmpeg's folder comes last, as its VERSION could pass for C++'s <version>.
    "$bin/clang++$exe" "$flags" -std=c++11 -O2 -fPIC -fvisibility=hidden -shared -static-libstdc++ -idirafter . "$here_native/ffmpeg_jni.cc" \
        libswresample/libswresample.a libavcodec/libavcodec.a libavutil/libavutil.a -llog -landroid -lm \
        -Wl,-soname,libffmpegJNI.so -Wl,-Bsymbolic -Wl,-z,max-page-size=16384 -Wl,--exclude-libs,ALL -Wl,--gc-sections -Wl,--no-undefined -s \
        -o libffmpegJNI.so
    cp libffmpegJNI.so "$here/libs/$abi/"
}

here_native=$here
[ -z "$exe" ] || here_native=$(cygpath -m "$here")
[ $# -gt 0 ] || set -- arm64-v8a armeabi-v7a x86_64 x86
count=$#
# At the same time, each with its own log.
pids=()
for abi; do (build "$abi") >"$work/$abi.log" 2>&1 & pids+=($!); done
failed=0 i=0
for abi; do
    if wait "${pids[i]}"; then
        echo "$abi: $(wc -c <"$here/libs/$abi/libffmpegJNI.so") bytes"
    else
        echo "build.sh: $abi failed, see $work/$abi.log" >&2 && tail -n 15 "$work/$abi.log" >&2
        failed=1
    fi
    i=$((i + 1))
done
exit $failed
