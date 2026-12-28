#!/usr/bin/env zsh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${0:A}")/.." && pwd)"
CRATE_DIR="$ROOT_DIR/crates/flowly-core"
TESTS_DIR="$ROOT_DIR/ios/Flowly/Tests"
APP_SRC="$ROOT_DIR/ios/Flowly/Flowly/Flowly"
TMP_BIN_DIR="/tmp/flowly_qa_tests_$$"
ACTIVE_BUNDLE_FILE="${FLOWLY_SIGNING_DIR:-$HOME/.config/flowly/ios-signing}/bundle-id"
if [[ -n "${FLOWLY_BUNDLE_ID:-}" ]]; then
  BUNDLE_ID="$FLOWLY_BUNDLE_ID"
elif [[ -f "$ACTIVE_BUNDLE_FILE" ]]; then
  BUNDLE_ID="$(tr -d '[:space:]' < "$ACTIVE_BUNDLE_FILE")"
else
  BUNDLE_ID="dev.whoisquickyyy.Flowly"
fi

MODE="unit"
QA_SUITE="smoke"

usage() {
  cat <<EOF
Usage:
  $(basename "$0") --unit                 Run all Rust + Swift unit & invariant tests
  $(basename "$0") --swift                Run all Swift unit & invariant tests (skip Rust target/debug)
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
    --swift)
      MODE="swift"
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

if [[ "$MODE" == "unit" || "$MODE" == "swift" ]]; then
  mkdir -p "$TMP_BIN_DIR"
  if [[ "$MODE" == "unit" ]]; then
    echo "=== 1. Rust Core Tests (flowly-core) ==="
    cargo test --manifest-path "$CRATE_DIR/Cargo.toml"
    echo ""
  fi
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
  echo "Launching $BUNDLE_ID with --qa-suite=$QA_SUITE ..."
  LAUNCH_OK=0
  for attempt in 1 2 3; do
    if xcrun devicectl device process launch \
      --device "$DEVICE_ID" \
      --terminate-existing \
      --activate \
      "$BUNDLE_ID" \
      "--qa-suite=$QA_SUITE"; then
      LAUNCH_OK=1
      break
    fi
    echo "Launch attempt $attempt failed, retrying in 2s..." >&2
    sleep 2
  done
  if (( LAUNCH_OK == 0 )); then
    echo "ERROR: Failed to launch $BUNDLE_ID after 3 attempts." >&2
    exit 1
  fi

  PULL_DIR="$(mktemp -d)"
  REPORT_LOCAL="$PULL_DIR/qa_report.json"
  MAX_WAIT_SEC=900
  ELAPSED=0
  MISSING_COUNT=0
  echo "Waiting for QA report from device (timeout=${MAX_WAIT_SEC}s)..."
  while (( ELAPSED < MAX_WAIT_SEC )); do
    sleep 4
    ELAPSED=$((ELAPSED + 4))
    PROC_OUT=""
    if PROC_OUT="$(xcrun devicectl device info processes --device "$DEVICE_ID" --timeout 10 2>&1)"; then
      if echo "$PROC_OUT" | grep -q "Flowly.app/Flowly"; then
        MISSING_COUNT=0
      else
        MISSING_COUNT=$((MISSING_COUNT + 1))
        echo "Note: Flowly not in process list at ${ELAPSED}s (consecutive=${MISSING_COUNT})" >&2
      fi
    else
      echo "Note: devicectl process query transient failure at ${ELAPSED}s (ignoring)" >&2
    fi

    if xcrun devicectl device copy from \
      --device "$DEVICE_ID" \
      --domain-type appDataContainer \
      --domain-identifier "$BUNDLE_ID" \
      --source Documents/qa_report.json \
      --destination "$REPORT_LOCAL" \
      --timeout 10 >/dev/null 2>&1; then
      STATUS="$(python3 -c "import json,sys; print(json.load(open(sys.argv[1])).get('status','UNKNOWN'))" "$REPORT_LOCAL" 2>/dev/null || echo "UNKNOWN")"
      if [[ "$STATUS" != "RUNNING" && "$STATUS" != "UNKNOWN" ]]; then
        echo ""
        echo "=== QA Report ($STATUS) ==="
        cat "$REPORT_LOCAL"
        rm -rf "$PULL_DIR"
        if [[ "$STATUS" == "PASS" ]]; then
          exit 0
        else
          exit 1
        fi
      fi
    fi

    if (( MISSING_COUNT >= 3 )); then
      echo "ERROR: Flowly process terminated unexpectedly at ${ELAPSED}s!" >&2
      if [[ -f "$REPORT_LOCAL" ]]; then
        cat "$REPORT_LOCAL" >&2
      fi
      rm -rf "$PULL_DIR"
      exit 1
    fi
  done
  rm -rf "$PULL_DIR"
  echo "ERROR: Timed out waiting for qa_report.json after ${MAX_WAIT_SEC}s" >&2
  exit 1
fi
