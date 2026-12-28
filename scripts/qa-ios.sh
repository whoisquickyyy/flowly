#!/usr/bin/env zsh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${0:A}")/.." && pwd)"
CRATE_DIR="$ROOT_DIR/crates/flowly-core"
TESTS_DIR="$ROOT_DIR/ios/Flowly/Tests"
APP_SRC="$ROOT_DIR/ios/Flowly/Flowly/Flowly"
TMP_BIN_DIR="/tmp/flowly_qa_tests_$$"
BUNDLE_ID="${FLOWLY_BUNDLE_ID:-dev.whoisquickyyy.Flowly}"

MODE="unit"
QA_SUITE="smoke"

usage() {
  cat <<EOF
Usage:
  $(basename "$0") --unit                 Run all Rust + Swift unit & invariant tests
  $(basename "$0") --device [suite]       Run on-device QA suite via devicectl (smoke|playback_stress|automix_30|ui_stress|all)
  $(basename "$0") --check-env            Check disk space, physical iPhone availability, and signing status
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --unit)
      MODE="unit"
      shift
      ;;
    --device)
      MODE="device"
      if [[ $# -ge 2 && "$2" != --* ]]; then
        QA_SUITE="$2"
        shift 2
      else
        shift
      fi
      ;;
    --check-env)
      MODE="check-env"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

cleanup() {
  rm -rf "$TMP_BIN_DIR"
}
trap cleanup EXIT

run_swift_test() {
  local name="$1"
  shift
  local out_bin="$TMP_BIN_DIR/$name"
  echo "==> [Swift] $name"
  swiftc -parse-as-library "$@" -o "$out_bin"
  "$out_bin"
}

if [[ "$MODE" == "check-env" ]]; then
  echo "=== Flowly iOS QA Environment ==="
  df -h / | awk 'NR==2 {printf "Disk (/): avail=%s used=%s (%s)\n", $4, $3, $5}'
  echo "--- Physical Devices ---"
  xcrun devicectl list devices --timeout 5 2>&1 || true
  exit 0
fi

if [[ "$MODE" == "unit" ]]; then
  mkdir -p "$TMP_BIN_DIR"
  echo "=== 1. Rust Core Tests (flowly-core) ==="
  cargo test --manifest-path "$CRATE_DIR/Cargo.toml"

  echo ""
  echo "=== 2. Swift Unit & Invariant Tests ==="
  run_swift_test "ArtistProfileTests" \
    "$TESTS_DIR/ArtistProfileTests.swift" \
    "$APP_SRC/App/ArtistProfileSupport.swift"

  run_swift_test "AutoMixSilentPlaybackTests" \
    "$TESTS_DIR/AutoMixSilentPlaybackTests.swift"

  run_swift_test "AutoMixTransitionCoordinatorTests" \
    "$TESTS_DIR/AutoMixTransitionCoordinatorTests.swift" \
    "$APP_SRC/App/AutoMixTransitionCoordinator.swift"

  run_swift_test "CollectionSupportTests" \
    "$TESTS_DIR/CollectionSupportTests.swift" \
    "$APP_SRC/App/CollectionSupport.swift"

  run_swift_test "MixStudioTests" \
    "$TESTS_DIR/MixStudioTests.swift" \
    "$APP_SRC/App/MixStudioSupport.swift" \
    "$APP_SRC/App/TransitionStore.swift"

  run_swift_test "NetworkRouteRecoveryTests" \
    "$TESTS_DIR/NetworkRouteRecoveryTests.swift" \
    "$APP_SRC/App/NetworkRouteMonitor.swift"

  run_swift_test "NowPlayingServiceTests" \
    "$TESTS_DIR/NowPlayingServiceTests.swift" \
    "$APP_SRC/Audio/NowPlayingService.swift"

  run_swift_test "PerformanceModePlaybackTests" \
    "$TESTS_DIR/PerformanceModePlaybackTests.swift" \
    "$APP_SRC/App/MixStudioSupport.swift"

  if [[ -f "$TESTS_DIR/QAHarnessInvariantTests.swift" ]]; then
    run_swift_test "QAHarnessInvariantTests" \
      "$TESTS_DIR/QAHarnessInvariantTests.swift" \
      "$APP_SRC/App/QAInvariantChecker.swift"
  fi

  echo ""
  echo "QA UNIT SUITE: ALL PASSED"
  exit 0
fi

if [[ "$MODE" == "device" ]]; then
  echo "=== Physical Device QA ($QA_SUITE) ==="
  DEVICE_JSON="$(mktemp)"
  if ! xcrun devicectl list devices --timeout 5 --json-output "$DEVICE_JSON" >/dev/null 2>&1; then
    rm -f "$DEVICE_JSON"
    echo "ERROR: xcrun devicectl list devices failed." >&2
    exit 1
  fi

  DEVICE_ID="$(python3 - "$DEVICE_JSON" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    d = json.load(f)
for dev in d.get("result", {}).get("devices", []):
    props = dev.get("properties", {})
    hw = props.get("hardware", {}) or dev.get("hardwareProperties", {})
    conn = props.get("connection", {}) or dev.get("connectionProperties", {})
    if hw.get("platform") == "iOS" and hw.get("reality") == "physical":
        if conn.get("pairingState") == "paired" and conn.get("state", conn.get("tunnelState")) not in ("unavailable", "", None):
            print(dev.get("identifier", ""))
            sys.exit(0)
sys.exit(1)
PY
  )" || {
    rm -f "$DEVICE_JSON"
    echo "ERROR: Physical iPhone is unavailable/offline. Connect via USB or unlock on Wi-Fi." >&2
    exit 1
  }
  rm -f "$DEVICE_JSON"

  echo "Target device ID: $DEVICE_ID"
  echo "Launching $BUNDLE_ID with --qa-suite=$QA_SUITE --qa-auto-exit ..."
  xcrun devicectl device process launch \
    --device "$DEVICE_ID" \
    --terminate-existing \
    --activate \
    --console \
    "$BUNDLE_ID" \
    "--qa-suite=$QA_SUITE" \
    "--qa-auto-exit"
fi
