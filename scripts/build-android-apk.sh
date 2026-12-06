#!/usr/bin/env bash
set -euo pipefail

# Builds the arm64-v8a Android APK cleanly from repo root:
# - initializes Tauri Android project if gen/android is absent (e.g. fresh CI checkout)
# - syncs tracked AndroidManifest.xml + NexoAndroidVoice MainActivity.kt overrides
# - configures Gradle release signing when ANDROID_KEYSTORE_PATH + ANDROID_KEY_ALIAS are set
# - builds release signed APK (when keystore is present) or installable debug-signed APK otherwise

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

GEN_ANDROID="$ROOT/apps/desktop/src-tauri/gen/android"
OVERRIDES="$ROOT/apps/desktop/src-tauri/android"

if [ -z "${ANDROID_HOME:-}" ]; then
  if [ -d "$HOME/Library/Android/sdk" ]; then
    export ANDROID_HOME="$HOME/Library/Android/sdk"
  elif [ -d "/usr/local/lib/android/sdk" ]; then
    export ANDROID_HOME="/usr/local/lib/android/sdk"
  fi
fi
[ -n "${ANDROID_HOME:-}" ] && [ -d "$ANDROID_HOME" ] || {
  echo "ANDROID_HOME not found; install Android SDK + NDK" >&2
  exit 1
}
export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-$ANDROID_HOME}"

if [ -z "${ANDROID_NDK_HOME:-}" ] || [ ! -d "$ANDROID_NDK_HOME" ]; then
  ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1 || true)"
  export ANDROID_NDK_HOME
fi
[ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "$ANDROID_NDK_HOME" ] || {
  echo "ANDROID_NDK_HOME not found under $ANDROID_HOME/ndk" >&2
  exit 1
}
export NDK_HOME="$ANDROID_NDK_HOME"
export ANDROID_NDK="$ANDROID_NDK_HOME"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"

if [ ! -f "$GEN_ANDROID/gradlew" ]; then
  npm run tauri -- android init --ci
fi

# Sync tracked Android manifest and NexoAndroidVoice Kotlin bridge into generated project.
cp "$OVERRIDES/AndroidManifest.xml" "$GEN_ANDROID/app/src/main/AndroidManifest.xml"
cp "$OVERRIDES/MainActivity.kt" "$GEN_ANDROID/app/src/main/java/com/nexonictechnologies/ai/MainActivity.kt"

# Inject conditional Play Store release signing configuration idempotently into build.gradle.kts.
python3 - <<'PY'
from pathlib import Path
p = Path("apps/desktop/src-tauri/gen/android/app/build.gradle.kts")
src = p.read_text()
marker = "/* nexonic-release-signing */"
if marker not in src:
    signing_block = """
    /* nexonic-release-signing */
    signingConfigs {
        val ksPath = System.getenv("ANDROID_KEYSTORE_PATH") ?: ""
        val ksAlias = System.getenv("ANDROID_KEY_ALIAS") ?: ""
        if (ksPath.isNotEmpty() && ksAlias.isNotEmpty()) {
            create("release") {
                storeFile = file(ksPath)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD") ?: ""
                keyAlias = ksAlias
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD") ?: storePassword
            }
        }
    }"""
    src = src.replace("    buildTypes {", signing_block + "\n    buildTypes {", 1)
    src = src.replace(
        '        getByName("release") {',
        '        getByName("release") {\n            signingConfig = signingConfigs.findByName("release")',
        1,
    )
    p.write_text(src)
PY

if [ -n "${ANDROID_KEYSTORE_PATH:-}" ] && [ -n "${ANDROID_KEY_ALIAS:-}" ]; then
  npm run tauri -- android build --apk --target aarch64
else
  npm run tauri -- android build --apk --target aarch64 --debug
fi

OUT_DIR="${1:-$ROOT/target/android-apk}"
mkdir -p "$OUT_DIR"
find "$GEN_ANDROID/app/build/outputs/apk" -type f -name '*.apk' -exec cp {} "$OUT_DIR/" \;
ls -lh "$OUT_DIR"
test -n "$(ls -A "$OUT_DIR"/*.apk 2>/dev/null || true)"
