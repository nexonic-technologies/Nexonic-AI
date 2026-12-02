#!/usr/bin/env bash
set -euo pipefail

BUNDLE_ROOT="${1:-target/aarch64-apple-darwin/release/bundle}"
APP="$BUNDLE_ROOT/macos/Nexonic AI.app"
DMG_DIR="$BUNDLE_ROOT/dmg"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

EXPECTED_VERSION="$(python3 -c "import json; print(json.load(open('$ROOT/apps/desktop/src-tauri/tauri.conf.json'))['version'])")"
QWEN_SHA="aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223"
EMBED_SHA="64e9d486b70249537ee391c10bed279e975284006fd574bb0aadd01392cf945f"

verify_app_bundle() {
  local target_app="$1"
  test -d "$target_app"
  codesign --verify --deep --strict "$target_app"
  echo "codesign: valid ($target_app)"

  local bid bver
  bid="$(plutil -extract CFBundleIdentifier raw "$target_app/Contents/Info.plist")"
  bver="$(plutil -extract CFBundleShortVersionString raw "$target_app/Contents/Info.plist")"
  [ "$bid" = "com.nexonictechnologies.ai" ] || { echo "unexpected bundle identifier: $bid" >&2; exit 1; }
  [ "$bver" = "$EXPECTED_VERSION" ] || { echo "version mismatch: $bver != $EXPECTED_VERSION" >&2; exit 1; }
  echo "bundle metadata: $bid v$bver"

  lipo -archs "$target_app/Contents/MacOS/"* | tee /dev/stderr | grep -q arm64

  local res="$target_app/Contents/Resources"
  test -f "$res/models/qwen3.5-2b-q4_k_m.gguf"
  test -f "$res/models/multilingual-e5-small-q8_0.gguf"
  echo "$QWEN_SHA  $res/models/qwen3.5-2b-q4_k_m.gguf" | shasum -a 256 -c -
  echo "$EMBED_SHA  $res/models/multilingual-e5-small-q8_0.gguf" | shasum -a 256 -c -

  for h in nexonic-listen nexonic-see; do
    test -x "$res/helpers/$h" || { echo "missing executable helper: $h" >&2; exit 1; }
  done
  otool -l "$res/helpers/nexonic-listen" | grep -q __info_plist
  test ! -e "$res/helpers/nexonic-voice" || { echo "unexpected legacy helper nexonic-voice" >&2; exit 1; }
  test ! -e "$res/helpers/nexonic-avatar" || { echo "unexpected removed helper nexonic-avatar" >&2; exit 1; }
}

verify_app_bundle "$APP"

shopt -s nullglob
DMGS=("$DMG_DIR"/*.dmg)
shopt -u nullglob
[ "${#DMGS[@]}" -ge 1 ] || { echo "no .dmg found in $DMG_DIR" >&2; exit 1; }

MNT="$(mktemp -d "${TMPDIR:-/tmp}/nexonic-dmg-check.XXXXXX")"
ATTACHED=""
cleanup() {
  if [ -n "$ATTACHED" ]; then
    hdiutil detach "$ATTACHED" -quiet || hdiutil detach "$ATTACHED" -force -quiet || true
  fi
  rmdir "$MNT" 2>/dev/null || true
}
trap cleanup EXIT

for dmg in "${DMGS[@]}"; do
  echo "mounting DMG for verification: $dmg"
  hdiutil attach "$dmg" -readonly -nobrowse -mountpoint "$MNT" >/dev/null
  ATTACHED="$MNT"

  verify_app_bundle "$MNT/Nexonic AI.app"
  [ -L "$MNT/Applications" ] && [ "$(readlink "$MNT/Applications")" = "/Applications" ] || {
    echo "DMG Applications link invalid or missing" >&2
    exit 1
  }

  hdiutil detach "$ATTACHED" -quiet
  ATTACHED=""
done

(
  cd "$DMG_DIR"
  shasum -a 256 *.dmg | tee SHA256SUMS.txt
  shasum -a 256 -c SHA256SUMS.txt
)
echo "DMG packaging & bundle verification passed."
