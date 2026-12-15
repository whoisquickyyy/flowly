#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATE_DIR="$ROOT_DIR/crates/flowly-core"
IOS_DIR="$ROOT_DIR/ios/Flowly"
OUT_DIR="$IOS_DIR/Generated"
XCFRAMEWORK_PATH="$IOS_DIR/Frameworks/FlowlyCore.xcframework"

mkdir -p "$OUT_DIR" "$IOS_DIR/Frameworks"

echo "==> Building flowly-core for iOS device (aarch64-apple-ios)..."
cargo build --manifest-path "$CRATE_DIR/Cargo.toml" --release --target aarch64-apple-ios

echo "==> Building flowly-core for iOS simulator (aarch64-apple-ios-sim)..."
cargo build --manifest-path "$CRATE_DIR/Cargo.toml" --release --target aarch64-apple-ios-sim

echo "==> Generating Swift UniFFI bindings..."
(
  cd "$CRATE_DIR"
  cargo run --bin uniffi-bindgen -- \
    generate --library "$CRATE_DIR/target/aarch64-apple-ios/release/libflowly_core.a" \
    --language swift \
    --out-dir "$OUT_DIR"
)

echo "==> Creating FlowlyCore.xcframework..."
rm -rf "$XCFRAMEWORK_PATH"
mkdir -p "$OUT_DIR/headers"
cp "$OUT_DIR/flowly_coreFFI.h" "$OUT_DIR/headers/"
cp "$OUT_DIR/flowly_coreFFI.modulemap" "$OUT_DIR/headers/module.modulemap"

xcodebuild -create-xcframework \
  -library "$CRATE_DIR/target/aarch64-apple-ios/release/libflowly_core.a" \
  -headers "$OUT_DIR/headers" \
  -library "$CRATE_DIR/target/aarch64-apple-ios-sim/release/libflowly_core.a" \
  -headers "$OUT_DIR/headers" \
  -output "$XCFRAMEWORK_PATH"

echo "Done! XCFramework: $XCFRAMEWORK_PATH"
