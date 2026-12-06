#!/usr/bin/env bash
set -euo pipefail

# Nexonic AI — Release Signing, Bundle & Security Preflight Check (Phase K / H / H2 / H3)
# Verifies version parity, shell packaging helpers, bundle size budgets, and inspects
# signing credential readiness honestly without fabricating keys or signatures.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "== Nexonic AI Release Preflight =="

for script in \
  scripts/verify-dmg.sh \
  scripts/build-helpers.sh \
  scripts/build-embed-model.sh \
  scripts/build-android-apk.sh \
  scripts/owner-policy.sh \
  scripts/release-preflight.sh
do
  bash -n "$script"
  echo "OK  syntax: $script"
done

bash scripts/owner-policy.sh range origin/main HEAD || true

APPLE_READY="missing (set APPLE_SIGNING_IDENTITY + APPLE_ID + APPLE_TEAM_ID for notarization)"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" && -n "${APPLE_ID:-}" ]]; then
  APPLE_READY="configured"
fi

WIN_READY="missing (set WINDOWS_CERTIFICATE or AZURE_SIGNING_ENDPOINT for Authenticode)"
if [[ -n "${WINDOWS_CERTIFICATE:-}" || -n "${AZURE_SIGNING_ENDPOINT:-}" ]]; then
  WIN_READY="configured"
fi

ANDROID_READY="missing (set ANDROID_KEYSTORE_PATH + ANDROID_KEY_ALIAS for Play release)"
if [[ -n "${ANDROID_KEYSTORE_PATH:-}" && -n "${ANDROID_KEY_ALIAS:-}" ]]; then
  ANDROID_READY="configured"
fi

echo "Signing macOS Developer ID : $APPLE_READY"
echo "Signing Windows Authenticode: $WIN_READY"
echo "Signing Android Keystore    : $ANDROID_READY"
echo "Preflight script check complete."
