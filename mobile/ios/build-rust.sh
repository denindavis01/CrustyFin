#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
IOS_DIR="$ROOT/mobile/ios"
MODE="${PLATFORM_NAME:-all}"
DEVICE_LIB="$ROOT/target/aarch64-apple-ios/release/libcrustyfin.a"
SIM_AARCH64_LIB="$ROOT/target/aarch64-apple-ios-sim/release/libcrustyfin.a"
SIM_X64_LIB="$ROOT/target/x86_64-apple-ios/release/libcrustyfin.a"
SIM_UNIVERSAL="$ROOT/target/ios-simulator-universal/libcrustyfin.a"

cd "$ROOT"
mkdir -p "$ROOT/target/ios-simulator-universal" "$IOS_DIR/Frameworks/iphoneos" "$IOS_DIR/Frameworks/iphonesimulator"

if [ "$MODE" = "iphoneos" ] || [ "$MODE" = "all" ]; then
    rustup target add aarch64-apple-ios >/dev/null
    cargo rustc --release --locked --lib --target aarch64-apple-ios --crate-type staticlib
    cp "$DEVICE_LIB" "$IOS_DIR/Frameworks/iphoneos/libcrustyfin.a"
fi

if [ "$MODE" = "iphonesimulator" ] || [ "$MODE" = "all" ]; then
    rustup target add aarch64-apple-ios-sim x86_64-apple-ios >/dev/null
    cargo rustc --release --locked --lib --target aarch64-apple-ios-sim --crate-type staticlib
    cargo rustc --release --locked --lib --target x86_64-apple-ios --crate-type staticlib
    lipo -create "$SIM_AARCH64_LIB" "$SIM_X64_LIB" -output "$SIM_UNIVERSAL"
    cp "$SIM_UNIVERSAL" "$IOS_DIR/Frameworks/iphonesimulator/libcrustyfin.a"
fi
