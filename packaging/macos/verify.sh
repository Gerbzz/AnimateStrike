#!/usr/bin/env bash
# Check the macOS release artifacts exactly as users download them:
#
#   $DIST/anicraft-<version>-macos-<arch>.dmg       signed, notarized, ticket stapled
#   $DIST/anicraft-cli-<version>-macos-<arch>.zip   unpacked here; the binary inside must be
#                                                    Developer ID signed with the hardened runtime,
#                                                    timestamped and notarized
#
# Usage: packaging/macos/verify.sh [--arch universal|aarch64|x86_64]
#
# With a real signing identity and notarization credentials in the environment (the same
# MACOS_SIGN_IDENTITY / APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID that package.sh uses), every
# check is strict and a failure exits non-zero. Without them (local ad-hoc builds, or a release run
# whose secrets are missing) only the signature's integrity is checked and the rest is a warning,
# matching package.sh. Nothing here reads or prints a secret's value; it only tests whether one is set.
#
# A bare Mach-O can't carry a stapled notarization ticket (only .app, .dmg and .pkg can), so for the
# CLI Gatekeeper looks the ticket up online the first time a quarantined copy runs. `spctl --assess
# --type install` does that same online lookup here, which is how this script proves the CLI was
# notarized.
#
# The app in the DMG is always strict-verified (codesign --verify --strict --deep), in the image and as
# a ditto copy taken out of it, even for ad-hoc builds: extended attributes such as FinderInfo make
# strict verification fail, and that must not ship.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"

ARCH=universal
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    -h | --help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) WANT_ARCHS="x86_64 arm64" ;;
  aarch64) WANT_ARCHS="arm64" ;;
  x86_64) WANT_ARCHS="x86_64" ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

DMG="$DIST/anicraft-$VERSION-macos-$ARCH.dmg"
CLI_ZIP="$DIST/anicraft-cli-$VERSION-macos-$ARCH.zip"
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
STRICT=0
if [[ "$IDENTITY" != "-" ]] && [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_PASSWORD:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  STRICT=1
fi

FAILED=0
fail() {
  if [[ "$STRICT" = 1 ]]; then
    echo "error: $*" >&2
    FAILED=1
  else
    warn "$* (expected without signing secrets)"
  fi
}

# spctl's online ticket lookup can lag a few seconds behind notarytool's "Accepted".
assess() {
  local out attempt tries=1
  [[ "$STRICT" = 1 ]] && tries=5
  for attempt in $(seq "$tries"); do
    if out="$(spctl "$@" 2>&1)"; then
      printf '%s\n' "$out"
      return 0
    fi
    [[ "$attempt" = "$tries" ]] || sleep 10
  done
  printf '%s\n' "$out"
  return 1
}

# `stapler validate` asks Apple's CloudKit service too, which sometimes drops the connection
# (error 68) though the ticket is there.
validate_staple() {
  local target="$1" attempt
  for attempt in 1 2 3 4 5; do
    xcrun stapler validate "$target" && return 0
    [[ "$attempt" = 5 ]] || sleep $((attempt * 20))
  done
  return 1
}

for f in "$DMG" "$CLI_ZIP"; do
  if [[ ! -f "$f" ]]; then
    echo "error: missing $f" >&2
    exit 1
  fi
done

WORK="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/anicraft-verify.XXXXXX")"
MOUNTED_DMG=0
cleanup() {
  if [[ "$MOUNTED_DMG" = 1 ]]; then
    hdiutil detach "$WORK/dmg" >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

# Deep, strict signature check of a bundle. On failure print the extended attributes that break it
# (com.apple.FinderInfo from an image built with makehybrid) for diagnosis.
strict_verify() {
  if codesign --verify --strict --deep --verbose=2 "$1"; then
    return
  fi
  echo "error: $(basename "$1") fails strict code signing verification; extended attributes:" >&2
  xattr -lr "$1" >&2 || true
  return 1
}

# ---- CLI zip -----------------------------------------------------------------------------------
echo "==> $(basename "$CLI_ZIP")"
ditto -x -k "$CLI_ZIP" "$WORK/cli"
CLI="$WORK/cli/anicraft-cli-$VERSION-macos-$ARCH/anicraft-cli"
if [[ ! -x "$CLI" ]]; then
  echo "error: $(basename "$CLI_ZIP") has no executable anicraft-cli-$VERSION-macos-$ARCH/anicraft-cli" >&2
  exit 1
fi

have_archs="$(lipo -archs "$CLI" | tr ' ' '\n' | awk 'NF' | sort | paste -sd ' ' -)"
want_archs="$(printf '%s\n' "$WANT_ARCHS" | tr ' ' '\n' | awk 'NF' | sort | paste -sd ' ' -)"
if [[ "$have_archs" != "$want_archs" ]]; then
  echo "error: anicraft-cli architectures mismatch (want: $want_archs, has: $have_archs)" >&2
  exit 1
fi

# Integrity first: this must hold even for ad-hoc builds.
codesign --verify --strict --verbose=2 "$CLI"
details="$(codesign -d --verbose=2 "$CLI" 2>&1)"
printf '%s\n' "$details" | grep -E '^(Identifier|Format|CodeDirectory|Authority|Timestamp|TeamIdentifier)[= ]' || true

printf '%s\n' "$details" | grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' \
  || fail "anicraft-cli is not signed with the hardened runtime"
printf '%s\n' "$details" | grep -q '^Authority=Developer ID Application:' \
  || fail "anicraft-cli is not signed with a Developer ID Application identity"
printf '%s\n' "$details" | grep -q '^Timestamp=' \
  || fail "anicraft-cli signature has no secure timestamp"
if [[ -n "${APPLE_TEAM_ID:-}" ]]; then
  printf '%s\n' "$details" | grep -qx "TeamIdentifier=$APPLE_TEAM_ID" \
    || fail "anicraft-cli is signed by a different team"
fi
if gk="$(assess --assess --type install -vv "$CLI")"; then
  printf '%s\n' "$gk"
  printf '%s\n' "$gk" | grep -q 'source=Notarized Developer ID' \
    || fail "Gatekeeper accepts anicraft-cli but not as notarized"
else
  printf '%s\n' "$gk"
  fail "Gatekeeper rejects anicraft-cli (not notarized?)"
fi
HOST_ARCH="$(uname -m)"
if [[ "$ARCH" = universal || ( "$ARCH" = aarch64 && "$HOST_ARCH" = arm64 ) || ( "$ARCH" = x86_64 && "$HOST_ARCH" = x86_64 ) ]]; then
  "$CLI" --version
elif [[ "$ARCH" = x86_64 ]] && arch -x86_64 /usr/bin/true 2>/dev/null; then
  arch -x86_64 "$CLI" --version
else
  warn "macOS: skipped anicraft-cli --version (cannot execute $ARCH binary on $HOST_ARCH host without Rosetta)"
fi

# ---- DMG ---------------------------------------------------------------------------------------
echo "==> $(basename "$DMG")"
codesign --verify --strict --verbose=2 "$DMG"
if [[ "$STRICT" = 1 ]]; then
  validate_staple "$DMG" || fail "no notarization ticket stapled to the DMG"
  assess --assess --type open --context context:primary-signature -vv "$DMG" \
    || fail "Gatekeeper rejects the DMG"
fi

want_archs="$(printf '%s\n' "$WANT_ARCHS" | tr ' ' '\n' | awk 'NF' | sort | paste -sd ' ' -)"
mkdir -p "$WORK/dmg"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$WORK/dmg" "$DMG" >/dev/null
MOUNTED_DMG=1
app_found=0
for app_bundle in "$WORK/dmg"/*.app; do
  [[ -d "$app_bundle" ]] || continue
  app_found=1
  bin_found=0
  for app_bin in "$app_bundle/Contents/MacOS"/*; do
    [[ -f "$app_bin" && -x "$app_bin" ]] || continue
    bin_found=1
    have_archs="$(lipo -archs "$app_bin" | tr ' ' '\n' | awk 'NF' | sort | paste -sd ' ' -)"
    if [[ "$have_archs" != "$want_archs" ]]; then
      echo "error: $(basename "$app_bin") in $(basename "$app_bundle") architectures mismatch (want: $want_archs, has: $have_archs)" >&2
      exit 1
    fi
  done
  if [[ "$bin_found" = 0 ]]; then
    echo "error: $(basename "$app_bundle") has no executables in Contents/MacOS" >&2
    exit 1
  fi
  # Integrity of the app as shipped: in the image, then as a copy taken out of it (what gets installed).
  strict_verify "$app_bundle" || exit 1
  mkdir -p "$WORK/installed"
  installed="$WORK/installed/$(basename "$app_bundle")"
  ditto "$app_bundle" "$installed"
  strict_verify "$installed" || exit 1
done
if [[ "$app_found" = 0 ]]; then
  echo "error: $(basename "$DMG") has no .app bundle" >&2
  exit 1
fi
hdiutil detach "$WORK/dmg" >/dev/null
MOUNTED_DMG=0

if [[ "$FAILED" != 0 ]]; then
  echo "error: macOS artifacts failed verification" >&2
  exit 1
fi

if [[ "$STRICT" = 1 ]]; then
  result="signed (Developer ID, hardened runtime), notarized; DMG stapled; app in the DMG strict-verified"
else
  result="signature intact; app in the DMG strict-verified; Developer ID and notarization not required (no signing secrets)"
fi
echo "==> verified: $result"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  {
    echo "- macOS \`$(basename "$DMG")\`, \`$(basename "$CLI_ZIP")\`: $result"
  } >>"$GITHUB_STEP_SUMMARY"
fi
