#!/usr/bin/env bash
# Ensures both bundled on-device GGUF models exist and match pinned SHA-256 digests:
#   - apps/desktop/src-tauri/models/qwen3.5-2b-q4_k_m.gguf
#   - apps/desktop/src-tauri/models-embed/multilingual-e5-small-q8_0.gguf
# Works on macOS, Linux, and Windows (Git Bash).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

QWEN_PATH="apps/desktop/src-tauri/models/qwen3.5-2b-q4_k_m.gguf"
QWEN_SHA="aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223"
QWEN_URL="https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/main/Qwen3.5-2B-Q4_K_M.gguf"

EMBED_PATH="apps/desktop/src-tauri/models-embed/multilingual-e5-small-q8_0.gguf"
EMBED_SHA="64e9d486b70249537ee391c10bed279e975284006fd574bb0aadd01392cf945f"

sha256_check() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -c -
  else
    sha256sum -c -
  fi
}

ensure_uv() {
  if command -v uv >/dev/null 2>&1; then
    return
  fi
  if command -v brew >/dev/null 2>&1; then
    brew install uv >/dev/null
  else
    PY_BIN="$(command -v python3 || command -v python)"
    "$PY_BIN" -m pip install -q uv
    export PATH="$HOME/.local/bin:$(dirname "$PY_BIN")/Scripts:$PATH"
  fi
}

if [ ! -f "$QWEN_PATH" ] || ! echo "$QWEN_SHA  $QWEN_PATH" | sha256_check >/dev/null 2>&1; then
  mkdir -p "$(dirname "$QWEN_PATH")"
  curl -fL --retry 3 -o "$QWEN_PATH" "$QWEN_URL"
fi
echo "$QWEN_SHA  $QWEN_PATH" | sha256_check

if [ ! -f "$EMBED_PATH" ] || ! echo "$EMBED_SHA  $EMBED_PATH" | sha256_check >/dev/null 2>&1; then
  ensure_uv
  bash scripts/build-embed-model.sh "$EMBED_PATH"
fi
echo "$EMBED_SHA  $EMBED_PATH" | sha256_check
