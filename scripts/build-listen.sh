#!/usr/bin/env bash
# Builds the on-device listening helper (services/listen) for Apple Silicon.
# Usage: scripts/build-listen.sh [OUT]   (default: apps/desktop/src-tauri/helpers/nexonic-listen)
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-apps/desktop/src-tauri/helpers/nexonic-listen}"
mkdir -p "$(dirname "$OUT")"
xcrun swiftc -O -target arm64-apple-macos13.0 \
  services/listen/main.swift -o "$OUT" \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker services/listen/Info.plist
codesign --force --sign - --identifier com.nexonictechnologies.ai.listen "$OUT"
echo "built $OUT"
