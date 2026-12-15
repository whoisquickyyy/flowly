#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
XCODEPROJ="$ROOT_DIR/ios/Flowly/Flowly/Flowly.xcodeproj"
BUILD_DIR="$ROOT_DIR/ios/Flowly/build"
OUT_IPA="$ROOT_DIR/ios/Flowly/Flowly.ipa"

rm -rf "$BUILD_DIR" "$OUT_IPA"

echo "==> Building Release Flowly.app for iOS device (unsigned for Feather)..."
xcodebuild \
  -project "$XCODEPROJ" \
  -scheme Flowly \
  -configuration Release \
  -sdk iphoneos \
  -derivedDataPath "$BUILD_DIR" \
  IPHONEOS_DEPLOYMENT_TARGET=17.0 \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY="" \
  build

APP_PATH="$BUILD_DIR/Build/Products/Release-iphoneos/Flowly.app"
if [ ! -d "$APP_PATH" ]; then
  echo "Error: Flowly.app not found at $APP_PATH" >&2
  exit 1
fi

echo "==> Packaging Payload/Flowly.app -> $OUT_IPA..."
PAYLOAD_DIR="$BUILD_DIR/Payload"
mkdir -p "$PAYLOAD_DIR"
cp -R "$APP_PATH" "$PAYLOAD_DIR/Flowly.app"
(
  cd "$BUILD_DIR"
  zip -qry "$OUT_IPA" Payload
)

echo "Done! IPA ready at: $OUT_IPA"
ls -lh "$OUT_IPA"
