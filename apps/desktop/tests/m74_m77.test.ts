import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pickLocale } from "../src/lib/listen.ts";

const ROOT = resolve(import.meta.dirname, "../../..");

test("Android, Windows & Linux voice bridge locales resolve cleanly via pickLocale", () => {
  const status = {
    available: true,
    reason: null,
    speech: "bridge",
    microphone: "prompt",
    locales: [
      { id: "en-US", name: "English (United States)", onDevice: true },
      { id: "ur-PK", name: "Urdu (Pakistan)", onDevice: true },
    ],
    preferred: ["ur-PK", "en-US"],
  };
  assert.equal(pickLocale(status, null), "ur-PK");
  assert.equal(pickLocale(status, "en-US"), "en-US");
});

test("AndroidManifest declares RECORD_AUDIO permission and MainActivity exposes NexoAndroidVoice", () => {
  const manifest = readFileSync(
    resolve(ROOT, "apps/desktop/src-tauri/android/AndroidManifest.xml"),
    "utf8",
  );
  assert.ok(manifest.includes("android.permission.RECORD_AUDIO"));
  assert.ok(manifest.includes("android.speech.RecognitionService"));

  const kotlin = readFileSync(
    resolve(ROOT, "apps/desktop/src-tauri/android/MainActivity.kt"),
    "utf8",
  );
  assert.ok(kotlin.includes("NexoAndroidVoice"));
  assert.ok(kotlin.includes("SpeechRecognizer"));
  assert.ok(kotlin.includes("TextToSpeech"));

  const genManifest = resolve(ROOT, "apps/desktop/src-tauri/gen/android/app/src/main/AndroidManifest.xml");
  if (existsSync(genManifest)) {
    assert.ok(readFileSync(genManifest, "utf8").includes("android.permission.RECORD_AUDIO"));
  }
});

test("M80 build-android-apk script and CI workflow wire arm64 APK builds & release keystore signing", () => {
  const script = readFileSync(resolve(ROOT, "scripts/build-android-apk.sh"), "utf8");
  assert.ok(script.includes("AndroidManifest.xml"));
  assert.ok(script.includes("MainActivity.kt"));
  assert.ok(script.includes("ANDROID_KEYSTORE_PATH"));
  assert.ok(script.includes("ANDROID_KEY_ALIAS"));

  const workflow = readFileSync(resolve(ROOT, ".github/workflows/desktop.yml"), "utf8");
  assert.ok(workflow.includes("Android APK (arm64-v8a)"));
  assert.ok(workflow.includes("nexonic-ai-android-arm64"));
  assert.ok(workflow.includes("ANDROID_KEYSTORE_BASE64"));
});
