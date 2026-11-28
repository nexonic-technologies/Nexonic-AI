#!/usr/bin/env bash
# Natural voices for Sharee and Nexa (services/voice): builds the nexonic-voice
# helper (sherpa-onnx + ONNX Runtime compiled from source with CMake, linked
# statically) and fetches the Kokoro-82M int8 voice model, pinned by SHA-256.
# Usage: scripts/build-voice.sh   → apps/desktop/src-tauri/helpers/nexonic-voice
#                                   apps/desktop/src-tauri/voice-model/kokoro/
set -euo pipefail
cd "$(dirname "$0")/.."
HELPERS=apps/desktop/src-tauri/helpers
MODEL=apps/desktop/src-tauri/voice-model/kokoro
MODEL_URL="https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2"
MODEL_SHA256="72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653"

(cd services/voice && cargo build --release --locked)
mkdir -p "$HELPERS"
cp services/voice/target/release/nexonic-voice "$HELPERS/nexonic-voice"
codesign --force --sign - --identifier com.nexonictechnologies.ai.voice "$HELPERS/nexonic-voice"

if [ ! -f "$MODEL/model.int8.onnx" ]; then
  tmp="$(mktemp -d)"
  curl -fL --retry 3 -o "$tmp/k.tar.bz2" "$MODEL_URL"
  echo "$MODEL_SHA256  $tmp/k.tar.bz2" | shasum -a 256 -c -
  tar xjf "$tmp/k.tar.bz2" -C "$tmp"
  rm -rf "$MODEL"; mkdir -p "$(dirname "$MODEL")"
  mv "$tmp/kokoro-int8-multi-lang-v1_0" "$MODEL"
  rm -rf "$tmp"
fi
echo "voice: $(du -sh "$HELPERS/nexonic-voice" | cut -f1) helper, $(du -sh "$MODEL" | cut -f1) model"
