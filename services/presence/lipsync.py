"""Lip sync for Sharee's and Nexa's video faces (M15), on the Mac with MuseTalk 1.5 MLX.

Two steps, so the slow part happens once per clip and speaking stays fast:

  prepare  the resting clip (colour | alpha packed side by side) + Apple Vision
           face anchors (anchors.swift) -> per frame: an upright 256x256 face
           crop and its 8-channel VAE latent, kept in memory (or saved).
  render   speech audio -> Whisper features per video frame -> one UNet pass
           per frame -> new mouth pasted back with a soft lower-face mask.
           The clip plays forward and back (ping-pong) for as long as the
           speech lasts, so the head keeps its natural motion.

    python lipsync.py --clip idle.mp4 --anchors anchors.json --weights DIR \
        --audio speech.wav --out talking.mp4 --report report.json

The report says how fast each part ran, so we know whether it keeps up with
speech on this Mac (realtime factor >= 1 means faster than the audio).
"""

from __future__ import annotations

import argparse
import json
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path

import cv2
import numpy as np

from mouth_sync import (
    MUSETALK_SIZE,
    build_mouth_blend_mask,
    match_skin_tone,
    similarity_matrix_to_canonical,
    smooth_anchors,
)


@dataclass
class Clip:
    fps: float
    colour: list[np.ndarray]  # BGR, colour half
    alpha: list[np.ndarray]  # uint8 matte
    matrices: list[np.ndarray]  # 2x3 frame -> upright crop
    crops: list[np.ndarray]  # 256x256 BGR
    latents: object  # mx.array (N, 8, 32, 32)


def read_packed(path: Path) -> tuple[float, list[np.ndarray], list[np.ndarray]]:
    cap = cv2.VideoCapture(str(path))
    if not cap.isOpened():
        raise SystemExit(f"cannot open {path}")
    fps = cap.get(cv2.CAP_PROP_FPS) or 24.0
    colour, alpha = [], []
    while True:
        ok, f = cap.read()
        if not ok:
            break
        w = f.shape[1] // 2
        colour.append(np.ascontiguousarray(f[:, :w]))
        alpha.append(np.ascontiguousarray(f[:, w:, 0]))
    cap.release()
    if not colour:
        raise SystemExit(f"{path} has no frames")
    return fps, colour, alpha


def anchors_from(json_path: Path, n: int) -> list[np.ndarray | None]:
    data = json.loads(Path(json_path).read_text())
    out: list[np.ndarray | None] = []
    for a in data["anchors"][:n]:
        out.append(None if a is None else np.array([[a[0], a[1]], [a[2], a[3]]], dtype=np.float32))
    out += [None] * (n - len(out))
    if all(a is None for a in out):
        raise SystemExit("no face found in the clip")
    return smooth_anchors(out)


def ping_pong(i: int, n: int) -> int:
    """Frame index for step i when the clip plays forward then backward."""
    if n <= 1:
        return 0
    period = 2 * n - 2
    k = i % period
    return k if k < n else period - k


def prepare(pipe, clip_path: Path, anchors_path: Path) -> Clip:
    import mlx.core as mx

    fps, colour, alpha = read_packed(clip_path)
    anchors = anchors_from(anchors_path, len(colour))
    matrices, crops, lats = [], [], []
    for frame, anc in zip(colour, anchors):
        m = similarity_matrix_to_canonical(anc)
        crop = cv2.warpAffine(frame, m, (MUSETALK_SIZE, MUSETALK_SIZE), flags=cv2.INTER_LANCZOS4, borderMode=cv2.BORDER_REPLICATE)
        matrices.append(m)
        crops.append(crop)
        lats.append(pipe.get_latents_for_unet(crop))
    latents = mx.concatenate(lats, axis=0)
    mx.eval(latents)
    return Clip(fps, colour, alpha, matrices, crops, latents)


def paste(clip: Clip, idx: int, face: np.ndarray, mask: np.ndarray) -> np.ndarray:
    frame = clip.colour[idx]
    h, w = frame.shape[:2]
    inv = cv2.invertAffineTransform(clip.matrices[idx])
    face = match_skin_tone(face, clip.crops[idx], mask)
    patch = cv2.warpAffine(face, inv, (w, h), flags=cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE)
    m = cv2.warpAffine(mask[..., 0], inv, (w, h), flags=cv2.INTER_LINEAR, borderMode=cv2.BORDER_CONSTANT, borderValue=0.0)[..., None]
    return np.clip(patch.astype(np.float32) * m + frame.astype(np.float32) * (1.0 - m), 0, 255).astype(np.uint8)


def render(pipe, clip: Clip, audio: Path, batch: int = 8):
    """Yields (frame_index_in_clip, talking BGR frame) and fills `stats`."""
    import mlx.core as mx

    stats: dict = {}
    t = time.perf_counter()
    chunks = pipe.encode_audio_from_wav(str(audio), fps=int(round(clip.fps)))
    mx.eval(chunks)
    stats["audio_features_s"] = round(time.perf_counter() - t, 3)
    n = int(chunks.shape[0])
    order = [ping_pong(i, len(clip.colour)) for i in range(n)]
    mask = build_mouth_blend_mask()
    gen = pst = 0.0
    first = None
    frames = []
    for s in range(0, n, batch):
        idx = order[s : s + batch]
        t = time.perf_counter()
        faces = pipe.run_batched(clip.latents[mx.array(idx)], chunks[s : s + batch], batch_size=batch)
        gen += time.perf_counter() - t
        t = time.perf_counter()
        for k, i in enumerate(idx):
            frames.append((i, paste(clip, i, faces[k], mask)))
        pst += time.perf_counter() - t
        if first is None:
            first = stats["audio_features_s"] + gen + pst
    stats.update(
        frames=n,
        generate_s=round(gen, 3),
        paste_s=round(pst, 3),
        generate_fps=round(n / gen, 1) if gen else None,
        frames_per_second_total=round(n / (gen + pst + stats["audio_features_s"]), 1),
        first_frames_after_s=round(first or 0, 3),
    )
    return frames, stats


def write_preview(clip: Clip, frames, audio: Path, out: Path, ffmpeg: str) -> None:
    """A normal video to watch: the character over a dark stage, with the speech."""
    h, w = clip.colour[0].shape[:2]
    bg = np.full((h, w, 3), (24, 17, 13), np.float32)
    proc = subprocess.Popen(
        [ffmpeg, "-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", f"{w}x{h}", "-r", f"{clip.fps}",
         "-i", "-", "-i", str(audio), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18",
         "-c:a", "aac", "-b:a", "160k", "-shortest", str(out)],
        stdin=subprocess.PIPE,
    )
    assert proc.stdin
    for i, f in frames:
        a = (clip.alpha[i].astype(np.float32) / 255.0)[..., None]
        proc.stdin.write((f.astype(np.float32) * a + bg * (1 - a)).astype(np.uint8).tobytes())
    proc.stdin.close()
    if proc.wait() != 0:
        raise SystemExit("ffmpeg failed")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--clip", type=Path, required=True)
    ap.add_argument("--anchors", type=Path, required=True)
    ap.add_argument("--weights", type=Path, required=True, help="mlx-community/MuseTalk-1.5-fp16 snapshot")
    ap.add_argument("--audio", type=Path, required=True, help="16 kHz mono WAV")
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--report", type=Path)
    ap.add_argument("--batch", type=int, default=8)
    ap.add_argument("--ffmpeg", default="ffmpeg")
    args = ap.parse_args()

    import mlx.core as mx
    from musetalk_mlx.pipeline_mlx import MuseTalkPipeline

    mx.set_default_device(mx.gpu)
    t = time.perf_counter()
    pipe = MuseTalkPipeline.from_pretrained_mlx(args.weights)
    load_s = time.perf_counter() - t
    t = time.perf_counter()
    clip = prepare(pipe, args.clip, args.anchors)
    prep_s = time.perf_counter() - t
    # Warm up the GPU kernels once (the app does this at start, not while speaking).
    b = min(args.batch, len(clip.colour))
    pipe.run_batched(clip.latents[:b], mx.zeros((b, 50, 384)), batch_size=b)
    frames, stats = render(pipe, clip, args.audio, args.batch)
    speech_s = len(frames) / clip.fps
    work = stats["audio_features_s"] + stats["generate_s"] + stats["paste_s"]
    report = {
        "clip": str(args.clip.name),
        "device": str(mx.default_device()),
        "model_load_s": round(load_s, 2),
        "prepare_s": round(prep_s, 2),
        "prepared_frames": len(clip.colour),
        "speech_s": round(speech_s, 2),
        **stats,
        "realtime_factor": round(speech_s / work, 2) if work else None,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    write_preview(clip, frames, args.audio, args.out, args.ffmpeg)
    text = json.dumps(report, indent=2)
    print(text)
    if args.report:
        args.report.write_text(text)


if __name__ == "__main__":
    main()
