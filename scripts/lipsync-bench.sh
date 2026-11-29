#!/usr/bin/env bash
# Lip-sync test on this Mac (M15): makes Sharee and Nexa say a line with
# MuseTalk 1.5 MLX and reports how fast it runs here.
#
#   scripts/lipsync-bench.sh                 # speech from design-references/lipsync/<name>.(m4a|wav), else macOS `say`
#
# Everything it downloads (Python packages, ~1.7 GB of model weights) goes to
# ~/Library/Caches/NexonicAI/lipsync; results go to design-references/lipsync/out.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="$HOME/Library/Caches/NexonicAI/lipsync"
OUT="$ROOT/design-references/lipsync/out"
MUSETALK_COMMIT=c6eb30ebd1ed4d043983209813370153de9346bf
MUSETALK_REVISION=ad54104a0129121fe2ea67471250c0656c985284

[ "$(uname -s)/$(uname -m)" = "Darwin/arm64" ] || { echo "Needs a Mac with Apple Silicon."; exit 1; }
mkdir -p "$CACHE" "$OUT"

if ! command -v uv >/dev/null; then
  if command -v brew >/dev/null; then brew install uv; else
    echo "Please install uv first (https://docs.astral.sh/uv/) or Homebrew, then run this again."; exit 1; fi
fi

echo "== Python environment"
[ -x "$CACHE/venv/bin/python" ] || uv venv -q --python 3.12 "$CACHE/venv"
PY="$CACHE/venv/bin/python"
uv pip install -q --python "$PY" "mlx>=0.30" numpy opencv-python-headless librosa soundfile huggingface_hub imageio-ffmpeg \
  "musetalk-mlx @ git+https://github.com/xocialize/musetalk-mlx@$MUSETALK_COMMIT"

echo "== Model weights (MuseTalk 1.5, MLX fp16; first run only)"
WEIGHTS=$(HF_HUB_DISABLE_TELEMETRY=1 "$PY" -c "from huggingface_hub import snapshot_download as s; print(s('mlx-community/MuseTalk-1.5-fp16', revision='$MUSETALK_REVISION'))")
FFMPEG=$("$PY" -c "import imageio_ffmpeg as f; print(f.get_ffmpeg_exe())")

echo "== Face anchors helper (Apple Vision)"
swiftc -O "$ROOT/services/presence/anchors.swift" -o "$CACHE/anchors"

sysctl -n machdep.cpu.brand_string; echo "$(($(sysctl -n hw.memsize) / 1073741824)) GB memory"
for name in sharee nexa; do
  clip="$ROOT/apps/desktop/src/assets/clips/$name/idle.mp4"
  "$CACHE/anchors" "$clip" > "$CACHE/$name-anchors.json"
  src=""
  for ext in m4a wav mp3 aiff; do
    [ -f "$ROOT/design-references/lipsync/$name.$ext" ] && src="$ROOT/design-references/lipsync/$name.$ext" && break
  done
  if [ -z "$src" ]; then
    if [ "$name" = nexa ]; then voice=Samantha; who=Nexa; else voice=Daniel; who=Sharee; fi
    say -v "$voice" -o "$CACHE/$name.aiff" "Hi, I'm $who. This is a short test of my lip sync, so you can see my mouth follow every word I say." 2>/dev/null \
      || say -o "$CACHE/$name.aiff" "This is a short test of my lip sync, so you can see my mouth follow every word."
    src="$CACHE/$name.aiff"
  fi
  afconvert -f WAVE -d LEI16@16000 -c 1 "$src" "$CACHE/$name.wav"
  echo "== $name"
  (cd "$ROOT/services/presence" && "$PY" lipsync.py --clip "$clip" --anchors "$CACHE/$name-anchors.json" \
     --weights "$WEIGHTS" --audio "$CACHE/$name.wav" --out "$OUT/$name-talking.mp4" \
     --report "$OUT/$name-report.json" --ffmpeg "$FFMPEG")
done

echo
echo "Videos: $OUT/sharee-talking.mp4 and $OUT/nexa-talking.mp4"
echo "A realtime factor of 1 or more means it keeps up with speech on this Mac."
open "$OUT/sharee-talking.mp4" "$OUT/nexa-talking.mp4" 2>/dev/null || true
