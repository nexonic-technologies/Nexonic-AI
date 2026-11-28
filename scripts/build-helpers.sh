#!/usr/bin/env bash
# Builds the native macOS helpers the app bundles (Apple Silicon):
#   services/listen → nexonic-listen (speech recognition on the Mac)
#   services/see    → nexonic-see    (look at the screen: capture once + text recognition)
#   services/avatar → nexonic-avatar (custom avatar clips: checks, cut-out, packing)
# Usage: scripts/build-helpers.sh [OUT_DIR]   (default: apps/desktop/src-tauri/helpers)
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-apps/desktop/src-tauri/helpers}"
mkdir -p "$OUT"
for h in listen see avatar; do
  xcrun swiftc -O -target arm64-apple-macos13.0 \
    "services/$h/main.swift" -o "$OUT/nexonic-$h" \
    -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker "services/$h/Info.plist"
  codesign --force --sign - --identifier "com.nexonictechnologies.ai.$h" "$OUT/nexonic-$h"
  echo "built $OUT/nexonic-$h"
done
