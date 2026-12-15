#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CRATE_DIR="$ROOT_DIR/crates/flowly-core"
IOS_DIR="$ROOT_DIR/ios/Flowly"
XCODEPROJ="$IOS_DIR/Flowly/Flowly.xcodeproj"
SCHEME="Flowly"
OUT_DIR="$IOS_DIR/Generated"
SWIFT_BINDINGS_DST="$IOS_DIR/Flowly/Flowly/flowly_core.swift"
XCFRAMEWORK_PATH="$IOS_DIR/Frameworks/FlowlyCore.xcframework"

SIGNING_CONFIG_DIR="${FLOWLY_SIGNING_DIR:-$HOME/.config/flowly/ios-signing}"
ACTIVE_PROFILE_LINK="$SIGNING_CONFIG_DIR/active.mobileprovision"
ACTIVE_BUNDLE_FILE="$SIGNING_CONFIG_DIR/bundle-id"
PROFILE_PATH="${FLOWLY_PROVISIONING_PROFILE:-$ACTIVE_PROFILE_LINK}"

if [[ -n "${FLOWLY_BUNDLE_ID:-}" ]]; then
  BUNDLE_ID="$FLOWLY_BUNDLE_ID"
elif [[ -f "$ACTIVE_BUNDLE_FILE" ]]; then
  BUNDLE_ID="$(tr -d '[:space:]' < "$ACTIVE_BUNDLE_FILE")"
else
  BUNDLE_ID="dev.whoisquickyyy.Flowly"
fi

DERIVED_DATA_PATH="${FLOWLY_DERIVED_DATA:-$HOME/Library/Developer/Xcode/DerivedData/Flowly-dev}"
JOBS="${FLOWLY_BUILD_JOBS:-2}"
RUST_PROFILE="${FLOWLY_RUST_PROFILE:-release}"
TARGET_DEVICE="${FLOWLY_DEVICE:-}"

MODE="run"
SETUP_P12=""
SETUP_PROFILE=""
NO_LAUNCH=0
CONSOLE_ATTACH=0
FORCE_RUST=0

usage() {
  cat <<EOF
Usage:
  $(basename "$0") [options]
  $(basename "$0") --setup --p12 <cert.p12> --profile <app.mobileprovision>

Fast incremental Debug build, manual signing, install, and launch on a physical iPhone (USB or Wi-Fi).

Setup options (one-time):
      --setup                  Import .p12 into macOS Keychain and register .mobileprovision
      --p12 <path>             Path to .p12 certificate file (used with --setup)
      --profile <path>         Path to .mobileprovision file

Daily dev options:
  -d, --device <id|name>       Target a specific physical iPhone (UDID, CoreDevice UUID, or name)
  -b, --bundle-id <id>         Override Bundle ID for dev build (default: $BUNDLE_ID)
  -j, --jobs <n>               Max parallel build jobs (default: $JOBS, tuned for 8 GB RAM)
      --force-rust             Force rebuilding Rust Core (flowly-core) even if unchanged
      --no-launch              Build and install without launching the app
      --console                Attach stdout/stderr console after launching (Development profiles only)
  -h, --help                   Show this help

Environment overrides:
  FLOWLY_DEVICE                Same as --device
  FLOWLY_BUNDLE_ID             Same as --bundle-id (default: dev.whoisquickyyy.Flowly)
  FLOWLY_PROVISIONING_PROFILE  Same as --profile (default: $ACTIVE_PROFILE_LINK)
  FLOWLY_BUILD_JOBS            Same as --jobs (default: 2)
  FLOWLY_DERIVED_DATA          Persistent DerivedData path (default: $DERIVED_DATA_PATH)
  FLOWLY_RUST_PROFILE          Rust profile: release or debug (default: release)
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --setup)
      MODE="setup"
      shift
      ;;
    --p12)
      [[ $# -ge 2 ]] || { echo "Error: --p12 requires a file path" >&2; exit 2; }
      SETUP_P12="$2"
      shift 2
      ;;
    --profile)
      [[ $# -ge 2 ]] || { echo "Error: --profile requires a file path" >&2; exit 2; }
      SETUP_PROFILE="$2"
      PROFILE_PATH="$2"
      shift 2
      ;;
    -d|--device)
      [[ $# -ge 2 ]] || { echo "Error: --device requires an argument" >&2; exit 2; }
      TARGET_DEVICE="$2"
      shift 2
      ;;
    -b|--bundle-id)
      [[ $# -ge 2 ]] || { echo "Error: --bundle-id requires an argument" >&2; exit 2; }
      BUNDLE_ID="$2"
      shift 2
      ;;
    -j|--jobs)
      [[ $# -ge 2 ]] || { echo "Error: --jobs requires an argument" >&2; exit 2; }
      JOBS="$2"
      shift 2
      ;;
    --force-rust)
      FORCE_RUST=1
      shift
      ;;
    --no-launch)
      NO_LAUNCH=1
      shift
      ;;
    --console)
      CONSOLE_ATTACH=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

now_sec() {
  date +%s
}

format_duration() {
  local secs="$1"
  if (( secs >= 60 )); then
    printf "%dm %02ds" $((secs / 60)) $((secs % 60))
  else
    printf "%ds" "$secs"
  fi
}

require_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "Error: Required command '$1' not found in PATH." >&2
    exit 1
  fi
}

require_cmd xcodebuild
require_cmd xcrun
require_cmd security
require_cmd python3
require_cmd cargo
require_cmd shasum

install_provisioning_profile() {
  local src="$1"
  local uuid="$2"
  local dir1="$HOME/Library/MobileDevice/Provisioning Profiles"
  local dir2="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"

  mkdir -p "$dir1" "$dir2" "$SIGNING_CONFIG_DIR"
  cp "$src" "$dir1/$uuid.mobileprovision"
  cp "$src" "$dir2/$uuid.mobileprovision"
  if [[ "$src" != "$ACTIVE_PROFILE_LINK" ]]; then
    cp "$src" "$ACTIVE_PROFILE_LINK"
  fi
}

# Validate .mobileprovision, check Bundle ID, expiration, optional device UDID,
# and match DeveloperCertificates against Keychain codesigning identities.
# Outputs: OK|<UUID>|<TEAM_ID>|<NAME>|<CERT_SHA1>|<CERT_NAME>|<GET_TASK_ALLOW>|<EXPIRED>
inspect_and_match_profile() {
  local prof_path="$1"
  local device_udid="${2:-}"
  local tmp_plist
  tmp_plist="$(mktemp)"

  if ! security cms -D -i "$prof_path" > "$tmp_plist" 2>/dev/null; then
    rm -f "$tmp_plist"
    echo "ERR|INVALID_PROFILE|Failed to decode provisioning profile: $prof_path"
    return 0
  fi

  local identities
  identities="$(security find-identity -v -p codesigning 2>/dev/null || true)"

  python3 - "$tmp_plist" "$BUNDLE_ID" "$device_udid" "$identities" <<'PYEOF'
import datetime, fnmatch, hashlib, plistlib, re, sys

plist_path, bundle_id, device_udid, identities_raw = sys.argv[1:5]

with open(plist_path, "rb") as f:
    p = plistlib.load(f)

uuid = p.get("UUID", "")
name = p.get("Name", "Unnamed Profile")
exp = p.get("ExpirationDate")
ent = p.get("Entitlements", {})
app_id = ent.get("application-identifier", "")
team_ids = p.get("TeamIdentifier") or []
team_id = team_ids[0] if team_ids else (app_id.split(".", 1)[0] if "." in app_id else "")
get_task_allow = bool(ent.get("get-task-allow", False))
provisions_all = bool(p.get("ProvisionsAllDevices", False))
provisioned_devices = p.get("ProvisionedDevices") or []

if not uuid or not team_id:
    print("ERR|MISSING_FIELDS|Provisioning profile is missing UUID or TeamIdentifier.")
    sys.exit(0)

now = datetime.datetime.now(datetime.timezone.utc)
if exp is not None:
    if exp.tzinfo is None:
        exp = exp.replace(tzinfo=datetime.timezone.utc)
    if exp <= now:
        print(f"ERR|EXPIRED|Provisioning profile '{name}' expired on {exp.isoformat()}.")
        sys.exit(0)

# Check Bundle ID against application-identifier (e.g. TEAM.dev.whoisquickyyy.Flowly or TEAM.*)
expected_prefix = team_id + "."
if app_id.startswith(expected_prefix):
    pattern = app_id[len(expected_prefix):]
else:
    pattern = app_id

if not fnmatch.fnmatchcase(bundle_id, pattern):
    print(f"ERR|BUNDLE_MISMATCH|Profile '{name}' allows '{app_id}', which does not match Bundle ID '{bundle_id}'.")
    sys.exit(0)

# Check device UDID if a device UDID was provided and profile is not Enterprise/wildcard
if device_udid and not provisions_all:
    if provisioned_devices and device_udid not in provisioned_devices:
        print(f"ERR|UDID_MISMATCH|Device UDID '{device_udid}' is not in ProvisionedDevices of '{name}'.")
        sys.exit(0)

# Match certificates in profile against valid Keychain codesigning identities
profile_sha1s = {
    hashlib.sha1(cert_bytes).hexdigest().upper()
    for cert_bytes in (p.get("DeveloperCertificates") or [])
}

keychain_certs = {}
for line in identities_raw.splitlines():
    m = re.match(r'^\s*\d+\)\s+([0-9A-Fa-f]{40})\s+"([^"]+)"', line)
    if m:
        keychain_certs[m.group(1).upper()] = m.group(2)

matched_sha1 = ""
matched_name = ""
for sha1 in profile_sha1s:
    if sha1 in keychain_certs:
        matched_sha1 = sha1
        matched_name = keychain_certs[sha1]
        break

if not matched_sha1:
    print(f"ERR|NO_MATCHING_CERT|No matching certificate in macOS Keychain for profile '{name}'. Run --setup with your .p12.")
    sys.exit(0)

gta_str = "true" if get_task_allow else "false"
print(f"OK|{uuid}|{team_id}|{name}|{matched_sha1}|{matched_name}|{gta_str}")
PYEOF

  rm -f "$tmp_plist"
}

# ---------------------------------------------------------------------------
# Setup mode: one-time .p12 Keychain import + .mobileprovision registration
# ---------------------------------------------------------------------------
if [[ "$MODE" == "setup" ]]; then
  if [[ -z "$SETUP_P12" ]]; then
    read -rp "Path to .p12 certificate: " SETUP_P12
  fi
  if [[ -z "$SETUP_PROFILE" ]]; then
    read -rp "Path to .mobileprovision profile: " SETUP_PROFILE
  fi

  SETUP_P12="${SETUP_P12/#\~/$HOME}"
  SETUP_PROFILE="${SETUP_PROFILE/#\~/$HOME}"

  if [[ ! -f "$SETUP_P12" ]]; then
    echo "Error: .p12 file not found: $SETUP_P12" >&2
    exit 1
  fi
  if [[ ! -f "$SETUP_PROFILE" ]]; then
    echo "Error: .mobileprovision file not found: $SETUP_PROFILE" >&2
    exit 1
  fi

  LOGIN_KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"
  if [[ ! -f "$LOGIN_KEYCHAIN" ]]; then
    LOGIN_KEYCHAIN="$HOME/Library/Keychains/login.keychain"
  fi

  echo "==> Importing .p12 certificate into macOS login Keychain..."
  if [[ -n "${FLOWLY_P12_PASSWORD:-}" ]]; then
    P12_PASS="$FLOWLY_P12_PASSWORD"
  else
    read -rsp "Enter .p12 password (input hidden, not saved): " P12_PASS
    echo ""
  fi

  if ! security import "$SETUP_P12" \
      -f pkcs12 \
      -k "$LOGIN_KEYCHAIN" \
      -P "$P12_PASS" \
      -T /usr/bin/codesign \
      -T /usr/bin/security >/dev/null 2>&1; then
    if command -v openssl >/dev/null 2>&1; then
      echo "    Direct import failed; re-wrapping PKCS#12 for macOS Keychain compatibility..."
      TMP_DIR="$(mktemp -d)"
      chmod 700 "$TMP_DIR"
      TMP_PEM="$TMP_DIR/cert.pem"
      TMP_P12="$TMP_DIR/cert.p12"
      trap 'rm -rf "$TMP_DIR"' EXIT
      export P12_PASS
      if openssl pkcs12 -in "$SETUP_P12" -passin "env:P12_PASS" -nomacver -nodes -out "$TMP_PEM" >/dev/null 2>&1 \
          && openssl pkcs12 -export -in "$TMP_PEM" -out "$TMP_P12" -passout "env:P12_PASS" -legacy >/dev/null 2>&1 \
          && security import "$TMP_P12" \
              -f pkcs12 \
              -k "$LOGIN_KEYCHAIN" \
              -P "$P12_PASS" \
              -T /usr/bin/codesign \
              -T /usr/bin/security >/dev/null 2>&1; then
        rm -rf "$TMP_DIR"
      else
        rm -rf "$TMP_DIR"
        unset P12_PASS
        echo "Error: Failed to import .p12 into Keychain (check password or .p12 file)." >&2
        exit 1
      fi
    else
      unset P12_PASS
      echo "Error: Failed to import .p12 into Keychain (check password or .p12 file)." >&2
      exit 1
    fi
  fi
  unset P12_PASS

  echo "==> Validating provisioning profile..."
  PROF_CHECK="$(inspect_and_match_profile "$SETUP_PROFILE" "")"
  IFS='|' read -r P_STATUS P_A P_B P_C P_D P_E P_F <<< "$PROF_CHECK"
  if [[ "$P_STATUS" != "OK" ]]; then
    echo "Error: $P_B" >&2
    exit 1
  fi

  install_provisioning_profile "$SETUP_PROFILE" "$P_A"
  printf "%s\n" "$BUNDLE_ID" > "$ACTIVE_BUNDLE_FILE"

  echo ""
  echo "Setup complete!"
  echo "  Profile:     $P_C ($P_A)"
  echo "  Bundle ID:   $BUNDLE_ID"
  echo "  Team ID:     $P_B"
  echo "  Certificate: $P_E"
  echo "  Debuggable:  $P_F (get-task-allow)"
  echo "  Stored at:   $ACTIVE_PROFILE_LINK (outside Git)"
  echo ""
  echo "You can now run ./scripts/dev-ios.sh for daily development."
  exit 0
fi

# ---------------------------------------------------------------------------
# Daily dev mode
# ---------------------------------------------------------------------------
if [[ ! -d "$XCODEPROJ" ]]; then
  echo "Error: Xcode project not found at $XCODEPROJ" >&2
  exit 1
fi

PROFILE_PATH="${PROFILE_PATH/#\~/$HOME}"
if [[ ! -f "$PROFILE_PATH" ]]; then
  echo "Error: No provisioning profile configured at $PROFILE_PATH" >&2
  echo "Run one-time setup first:" >&2
  echo "  ./scripts/dev-ios.sh --setup --p12 /path/to/cert.p12 --profile /path/to/profile.mobileprovision" >&2
  exit 1
fi

TOTAL_START=$(now_sec)
mkdir -p "$DERIVED_DATA_PATH" "$OUT_DIR" "$IOS_DIR/Frameworks"

# ---------------------------------------------------------------------------
# 1. Auto-detect connected physical iPhone (USB or paired Wi-Fi)
# ---------------------------------------------------------------------------
echo "==> Detecting connected physical iPhone..."
DEVICES_JSON="$(mktemp)"
trap 'rm -f "$DEVICES_JSON"' EXIT

if ! xcrun devicectl list devices --timeout 5 --json-output "$DEVICES_JSON" >/dev/null 2>&1; then
  echo "Error: 'xcrun devicectl list devices' failed." >&2
  echo "If you are running inside a sandboxed environment, run ./scripts/dev-ios.sh from macOS Terminal." >&2
  exit 1
fi

DEVICE_INFO="$(python3 - "$DEVICES_JSON" "$TARGET_DEVICE" <<'PYEOF'
import json, sys

json_path = sys.argv[1]
target = sys.argv[2].strip()

with open(json_path, "r", encoding="utf-8") as f:
    data = json.load(f)

devices = data.get("result", {}).get("devices", [])

def get_info(d):
    props = d.get("properties", {})
    hw = props.get("hardware", {}) or d.get("hardwareProperties", {})
    conn = props.get("connection", {}) or d.get("connectionProperties", {})
    state_obj = props.get("state", {}) or d.get("deviceProperties", {})

    platform = hw.get("platform")
    reality = hw.get("reality")
    udid = hw.get("udid") or ""
    core_id = d.get("identifier") or ""
    name = state_obj.get("name") or d.get("deviceProperties", {}).get("name") or "Unknown iPhone"
    model = hw.get("marketingName") or hw.get("productType") or "iPhone"
    pairing = conn.get("pairingState") or ""
    conn_state = conn.get("state") or conn.get("tunnelState") or ""
    transport = conn.get("transportType") or ""

    dev_mode = state_obj.get("developerModeStatus")
    if isinstance(dev_mode, dict):
        dev_mode_str = "enabled" if "enabled" in dev_mode else "disabled"
    elif isinstance(dev_mode, str):
        dev_mode_str = dev_mode
    else:
        dev_mode_str = "unknown"

    return {
        "platform": platform,
        "reality": reality,
        "udid": udid,
        "core_id": core_id,
        "name": name,
        "model": model,
        "pairing": pairing,
        "conn_state": conn_state,
        "transport": transport,
        "dev_mode": dev_mode_str,
    }

physical_ios = []
for d in devices:
    info = get_info(d)
    if info["platform"] == "iOS" and info["reality"] == "physical":
        physical_ios.append(info)

if target:
    matched = [
        x for x in physical_ios
        if target in (x["udid"], x["core_id"], x["name"])
    ]
    if not matched:
        print("ERR|NOT_FOUND|" + target)
        sys.exit(0)
    chosen = matched[0]
else:
    available = [
        x for x in physical_ios
        if x["pairing"] == "paired" and x["conn_state"] not in ("unavailable", "")
    ]
    if not available:
        paired_offline = [x for x in physical_ios if x["pairing"] == "paired"]
        unpaired = [x for x in physical_ios if x["pairing"] != "paired"]
        if paired_offline:
            names = ", ".join(f"{x['name']} ({x['model']})" for x in paired_offline)
            print("ERR|OFFLINE|" + names)
        elif unpaired:
            names = ", ".join(f"{x['name']} ({x['model']})" for x in unpaired)
            print("ERR|UNPAIRED|" + names)
        else:
            print("ERR|NONE|")
        sys.exit(0)
    available.sort(key=lambda x: (
        0 if x["transport"] == "wired" else (1 if x["transport"] == "localNetwork" else 2),
        0 if x["conn_state"] in ("connected", "available") else 1,
    ))
    chosen = available[0]

if chosen["conn_state"] in ("unavailable", ""):
    print(f"ERR|TARGET_OFFLINE|{chosen['name']} ({chosen['model']}, state={chosen['conn_state']})")
    sys.exit(0)

if chosen["dev_mode"] == "disabled":
    print(f"ERR|DEV_MODE|{chosen['name']}")
    sys.exit(0)

transport_map = {"wired": "USB", "localNetwork": "Wi-Fi"}
label_state = transport_map.get(chosen["transport"], chosen["transport"] or chosen["conn_state"])
print(f"OK|{chosen['core_id']}|{chosen['udid']}|{chosen['name']}|{chosen['model']}|{label_state}")
PYEOF
)"

IFS='|' read -r DEV_STATUS DEV_A DEV_B DEV_C DEV_D DEV_E <<< "$DEVICE_INFO"

if [[ "$DEV_STATUS" != "OK" ]]; then
  echo "" >&2
  case "$DEV_A" in
    NONE)
      echo "Error: No physical iPhone detected." >&2
      echo "  - Connect your iPhone via USB (and tap 'Trust' if prompted), or ensure Wi-Fi pairing is active." >&2
      ;;
    OFFLINE)
      echo "Error: Paired iPhone(s) found, but currently unavailable: $DEV_B" >&2
      echo "  - Unlock your iPhone and connect it via USB or ensure it is on the same Wi-Fi network." >&2
      ;;
    UNPAIRED)
      echo "Error: Unpaired iPhone(s) found: $DEV_B" >&2
      echo "  - Connect via USB, unlock the iPhone, and tap 'Trust This Computer'." >&2
      ;;
    NOT_FOUND)
      echo "Error: Requested device '$DEV_B' was not found among physical iOS devices." >&2
      echo "  - Run 'xcrun devicectl list devices' to inspect available device IDs and names." >&2
      ;;
    TARGET_OFFLINE)
      echo "Error: Target device is currently unavailable: $DEV_B" >&2
      echo "  - Unlock your iPhone and verify USB or Wi-Fi connection." >&2
      ;;
    DEV_MODE)
      echo "Error: Developer Mode is disabled on '$DEV_B'." >&2
      echo "  - On iPhone: Settings -> Privacy & Security -> Developer Mode -> Enable & Restart." >&2
      ;;
    *)
      echo "Error: Failed to resolve physical iPhone ($DEVICE_INFO)." >&2
      ;;
  esac
  echo "  - Note: If Antigravity's sandbox blocks USB/CoreDevice access, run ./scripts/dev-ios.sh in macOS Terminal." >&2
  exit 1
fi

DEVICE_CORE_ID="$DEV_A"
DEVICE_UDID="$DEV_B"
DEVICE_NAME="$DEV_C"
DEVICE_MODEL="$DEV_D"
DEVICE_CONN_STATE="$DEV_E"

echo "    Using: $DEVICE_NAME ($DEVICE_MODEL) [UDID: $DEVICE_UDID, state: $DEVICE_CONN_STATE]"

# ---------------------------------------------------------------------------
# 2. Verify manual signing compatibility (profile, UDID, Bundle ID, Keychain cert)
# ---------------------------------------------------------------------------
echo "==> Verifying manual signing profile and Keychain certificate..."
PROF_CHECK="$(inspect_and_match_profile "$PROFILE_PATH" "$DEVICE_UDID")"
IFS='|' read -r P_STATUS P_A P_B P_C P_D P_E P_F <<< "$PROF_CHECK"

if [[ "$P_STATUS" != "OK" ]]; then
  echo "Error: $P_B" >&2
  echo "Fallback: You can still build an unsigned IPA for Feather with ./scripts/build-ipa.sh" >&2
  exit 1
fi

PROFILE_UUID="$P_A"
TEAM_ID="$P_B"
PROFILE_NAME="$P_C"
CERT_SHA1="$P_D"
CERT_NAME="$P_E"
GET_TASK_ALLOW="$P_F"

install_provisioning_profile "$PROFILE_PATH" "$PROFILE_UUID"
echo "    Profile: $PROFILE_NAME (Team: $TEAM_ID, get-task-allow: $GET_TASK_ALLOW)"
echo "    Identity: $CERT_NAME"

# ---------------------------------------------------------------------------
# 3. Build Rust Core (arm64 device only) ONLY if sources or parameters changed
# ---------------------------------------------------------------------------
RUST_STAMP_FILE="$DERIVED_DATA_PATH/.flowly-core-dev.sha256"

compute_rust_fingerprint() {
  {
    echo "target=aarch64-apple-ios"
    echo "profile=$RUST_PROFILE"
    rustc --version
    shasum -a 256 "$CRATE_DIR/Cargo.toml" "$CRATE_DIR/Cargo.lock"
    if [[ -f "$CRATE_DIR/build.rs" ]]; then
      shasum -a 256 "$CRATE_DIR/build.rs"
    fi
    find "$CRATE_DIR/src" -type f | LC_ALL=C sort | xargs shasum -a 256
  } | shasum -a 256 | awk '{print $1}'
}

RUST_FINGERPRINT="$(compute_rust_fingerprint)"
RUST_LIB_PATH="$CRATE_DIR/target/aarch64-apple-ios/$RUST_PROFILE/libflowly_core.a"
XCF_DEVICE_LIB="$XCFRAMEWORK_PATH/ios-arm64/libflowly_core.a"

NEED_RUST_BUILD=0
if (( FORCE_RUST == 1 )); then
  NEED_RUST_BUILD=1
elif [[ ! -f "$RUST_STAMP_FILE" ]] || [[ "$(cat "$RUST_STAMP_FILE")" != "$RUST_FINGERPRINT" ]]; then
  NEED_RUST_BUILD=1
elif [[ ! -f "$XCF_DEVICE_LIB" ]] || [[ ! -f "$SWIFT_BINDINGS_DST" ]]; then
  NEED_RUST_BUILD=1
fi

RUST_ELAPSED=0
if (( NEED_RUST_BUILD == 1 )); then
  RUST_START=$(now_sec)
  echo "==> Building flowly-core (aarch64-apple-ios, $RUST_PROFILE, jobs=$JOBS)..."

  CARGO_ARGS=(build --manifest-path "$CRATE_DIR/Cargo.toml" --target aarch64-apple-ios)
  if [[ "$RUST_PROFILE" == "release" ]]; then
    CARGO_ARGS+=(--release)
  elif [[ "$RUST_PROFILE" != "debug" ]]; then
    echo "Error: Unsupported FLOWLY_RUST_PROFILE='$RUST_PROFILE' (expected 'release' or 'debug')." >&2
    exit 1
  fi

  CARGO_BUILD_JOBS="$JOBS" cargo "${CARGO_ARGS[@]}"

  echo "==> Updating Swift UniFFI bindings..."
  (
    cd "$CRATE_DIR"
    CARGO_BUILD_JOBS="$JOBS" cargo run --bin uniffi-bindgen -- \
      generate --library "$RUST_LIB_PATH" \
      --language swift \
      --out-dir "$OUT_DIR"
  )

  if [[ ! -f "$SWIFT_BINDINGS_DST" ]] || ! cmp -s "$OUT_DIR/flowly_core.swift" "$SWIFT_BINDINGS_DST"; then
    cp "$OUT_DIR/flowly_core.swift" "$SWIFT_BINDINGS_DST"
    echo "    Updated $SWIFT_BINDINGS_DST"
  else
    echo "    Swift bindings unchanged (preserving incremental cache)"
  fi

  echo "==> Updating FlowlyCore.xcframework (ios-arm64)..."
  rm -rf "$XCFRAMEWORK_PATH"
  mkdir -p "$OUT_DIR/headers"
  cp "$OUT_DIR/flowly_coreFFI.h" "$OUT_DIR/headers/"
  cp "$OUT_DIR/flowly_coreFFI.modulemap" "$OUT_DIR/headers/module.modulemap"

  xcodebuild -create-xcframework \
    -library "$RUST_LIB_PATH" \
    -headers "$OUT_DIR/headers" \
    -output "$XCFRAMEWORK_PATH" >/dev/null

  echo "$RUST_FINGERPRINT" > "$RUST_STAMP_FILE"
  RUST_ELAPSED=$(( $(now_sec) - RUST_START ))
  echo "    Rust Core ready in $(format_duration "$RUST_ELAPSED")"
else
  echo "==> Rust Core unchanged — skipping rebuild"
fi

# ---------------------------------------------------------------------------
# 4. Incremental Debug build via xcodebuild (manual signing, arm64, persistent DerivedData)
# ---------------------------------------------------------------------------
BUILD_START=$(now_sec)
echo "==> Building Flowly (Debug, arm64, Manual signing, jobs=$JOBS)..."

if ! xcodebuild \
  -project "$XCODEPROJ" \
  -scheme "$SCHEME" \
  -configuration Debug \
  -sdk iphoneos \
  -destination "id=$DEVICE_UDID" \
  -derivedDataPath "$DERIVED_DATA_PATH" \
  -jobs "$JOBS" \
  ARCHS=arm64 \
  ONLY_ACTIVE_ARCH=YES \
  CODE_SIGN_STYLE=Manual \
  CODE_SIGN_IDENTITY="$CERT_SHA1" \
  DEVELOPMENT_TEAM="$TEAM_ID" \
  PROVISIONING_PROFILE_SPECIFIER="$PROFILE_UUID" \
  PRODUCT_BUNDLE_IDENTIFIER="$BUNDLE_ID" \
  CODE_SIGNING_ALLOWED=YES \
  CODE_SIGNING_REQUIRED=YES \
  build; then
  echo "" >&2
  echo "Error: xcodebuild failed." >&2
  echo "Fallback: You can still build an unsigned IPA for Feather with ./scripts/build-ipa.sh" >&2
  exit 1
fi

BUILD_ELAPSED=$(( $(now_sec) - BUILD_START ))

APP_PATH="$DERIVED_DATA_PATH/Build/Products/Debug-iphoneos/Flowly.app"
if [[ ! -d "$APP_PATH" ]]; then
  echo "Error: Signed Flowly.app not found at $APP_PATH" >&2
  exit 1
fi
echo "    Xcode build finished in $(format_duration "$BUILD_ELAPSED")"

# ---------------------------------------------------------------------------
# 5. Install signed .app directly on iPhone via devicectl
# ---------------------------------------------------------------------------
INSTALL_START=$(now_sec)
echo "==> Installing Flowly.app on $DEVICE_NAME..."

if ! xcrun devicectl device install app --device "$DEVICE_CORE_ID" "$APP_PATH"; then
  echo "" >&2
  echo "Error: Failed to install Flowly.app on '$DEVICE_NAME' via devicectl." >&2
  echo "Possible reasons:" >&2
  echo "  1. If Flowly was previously installed via Feather with a different signing certificate," >&2
  echo "     uninstall that copy on your iPhone once, then re-run ./scripts/dev-ios.sh." >&2
  echo "  2. If your purchased certificate/profile does not allow direct devicectl installation," >&2
  echo "     use the fallback IPA workflow: ./scripts/build-ipa.sh (and install via Feather)." >&2
  echo "  3. If running in a sandboxed terminal, run ./scripts/dev-ios.sh in macOS Terminal." >&2
  exit 1
fi

INSTALL_ELAPSED=$(( $(now_sec) - INSTALL_START ))
echo "    Installed in $(format_duration "$INSTALL_ELAPSED")"

# ---------------------------------------------------------------------------
# 6. Launch Flowly (with graceful fallback for non-debuggable Distribution profiles)
# ---------------------------------------------------------------------------
LAUNCH_ELAPSED=0
LAUNCH_STATUS="skipped"
if (( NO_LAUNCH == 0 )); then
  LAUNCH_START=$(now_sec)
  echo "==> Launching $BUNDLE_ID on $DEVICE_NAME..."

  LAUNCH_ARGS=(device process launch --device "$DEVICE_CORE_ID" --terminate-existing --activate)
  if (( CONSOLE_ATTACH == 1 )) && [[ "$GET_TASK_ALLOW" == "true" ]]; then
    LAUNCH_ARGS+=(--console)
  fi
  LAUNCH_ARGS+=("$BUNDLE_ID")

  if xcrun devicectl "${LAUNCH_ARGS[@]}"; then
    LAUNCH_ELAPSED=$(( $(now_sec) - LAUNCH_START ))
    LAUNCH_STATUS="$(format_duration "$LAUNCH_ELAPSED")"
  else
    echo "" >&2
    if [[ "$GET_TASK_ALLOW" != "true" ]]; then
      echo "Note: App is installed, but automatic launch is restricted by the Distribution/Ad-Hoc profile (get-task-allow=false)." >&2
      echo "      Open Flowly manually on your iPhone home screen." >&2
      LAUNCH_STATUS="manual launch required (Distribution profile)"
    else
      echo "Warning: App is installed, but devicectl launch failed." >&2
      echo "         Trust the certificate on iPhone (Settings -> General -> VPN & Device Management) and open Flowly manually." >&2
      LAUNCH_STATUS="manual launch required"
    fi
  fi
fi

TOTAL_ELAPSED=$(( $(now_sec) - TOTAL_START ))
echo ""
echo "Done! Flowly deployed to $DEVICE_NAME in $(format_duration "$TOTAL_ELAPSED")"
echo "  Rust Core: $( (( NEED_RUST_BUILD == 1 )) && format_duration "$RUST_ELAPSED" || echo "skipped (cached)" )"
echo "  Xcode:     $(format_duration "$BUILD_ELAPSED")"
echo "  Install:   $(format_duration "$INSTALL_ELAPSED")"
echo "  Launch:    $LAUNCH_STATUS"
