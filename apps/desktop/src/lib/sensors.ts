import type {
  BarcodeHit,
  CameraDetection,
  CameraDevice,
  HandDetection,
  MotionSensitivity,
  SensorPrefs,
} from "./ipc";

export type MotionActivityLevel = "still" | "subtle" | "active" | "alert";
export type LightCondition = "dark" | "dim" | "balanced" | "bright";
export type CameraMovementType =
  | "steady"
  | "pan-left"
  | "pan-right"
  | "tilt-up"
  | "tilt-down"
  | "shake";

export interface Box2D {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface TrackedHand extends HandDetection {
  id: number;
  vx: number;
  vy: number;
  waving: boolean;
  box: Box2D;
}

export interface FacialExpressionState {
  detected: boolean;
  expression: string;
  eyes: "open" | "blinking" | "wide" | "unknown";
  headMovement: string;
  smileScore: number;
  mouthOpenScore: number;
  box: Box2D | null;
}

export interface MotionAnalysis {
  motionPercent: number;
  triggered: boolean;
  activity: MotionActivityLevel;
  avgLuma: number;
  lightCondition: LightCondition;
  zone: string;
  bbox: Box2D | null;
  cameraMovement: CameraMovementType;
  globalShift: { dx: number; dy: number };
  sectorActivity: number[];
  nextBackground: Float32Array;
  nextFrameLuma: Float32Array;
}

export const DEFAULT_SENSOR_PREFS: SensorPrefs = {
  cameraMotionEnabled: false,
  motionSensitivity: "medium",
  motionCooldownSecs: 10,
  deviceMotionEnabled: false,
  screenAutoReadEnabled: false,
  visionDetectEnabled: true,
};

const SENSITIVITY_CFG: Record<
  MotionSensitivity,
  { pixelDelta: number; triggerPct: number }
> = {
  high: { pixelDelta: 14, triggerPct: 2.2 },
  medium: { pixelDelta: 22, triggerPct: 4.5 },
  low: { pixelDelta: 34, triggerPct: 9.0 },
};

export function classifyLightCondition(avgLuma: number): LightCondition {
  if (avgLuma < 45) return "dark";
  if (avgLuma < 95) return "dim";
  if (avgLuma < 200) return "balanced";
  return "bright";
}

function zoneLabelFor(cx: number, cy: number, spreadW: number, spreadH: number): string {
  if (spreadW > 0.72 && spreadH > 0.72) return "wide";
  const h = cx < 0.36 ? "left" : cx > 0.64 ? "right" : "center";
  const v = cy < 0.36 ? "top" : cy > 0.64 ? "bottom" : "mid";
  if (v === "mid" && h === "center") return "center";
  if (v === "mid") return h;
  if (h === "center") return v;
  return `${v}-${h}`;
}

export function isSkinPixel(r: number, g: number, b: number): boolean {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  return r > 95 && g > 40 && b > 20 && max - min > 15 && Math.abs(r - g) > 15 && r > g && r > b;
}

/**
 * Computes global camera shift (pan left/right, tilt up/down, shake) vs
 * localized subject motion across a 3x3 spatial lattice on `width x height`.
 */
export function analyzeMotionGrid(
  prevBg: Float32Array | null,
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
  sensitivity: MotionSensitivity = "medium",
  alpha = 0.14,
  prevFrameLuma: Float32Array | null = null,
): MotionAnalysis {
  const count = Math.max(1, width * height);
  const nextBackground = new Float32Array(count);
  const nextFrameLuma = new Float32Array(count);
  const cfg = SENSITIVITY_CFG[sensitivity] ?? SENSITIVITY_CFG.medium;

  const sectorCounts = new Array<number>(9).fill(0);
  const sectorTotals = new Array<number>(9).fill(0);

  let totalLuma = 0;
  let changed = 0;
  let minX = width;
  let maxX = -1;
  let minY = height;
  let maxY = -1;
  let sumX = 0;
  let sumY = 0;

  for (let i = 0; i < count; i++) {
    const off = i * 4;
    const r = rgba[off] ?? 0;
    const g = rgba[off + 1] ?? 0;
    const b = rgba[off + 2] ?? 0;
    const luma = 0.299 * r + 0.587 * g + 0.114 * b;
    nextFrameLuma[i] = luma;
    totalLuma += luma;

    const x = i % width;
    const y = Math.floor(i / width);
    const sx = Math.min(2, Math.floor((x * 3) / width));
    const sy = Math.min(2, Math.floor((y * 3) / height));
    const sIdx = sy * 3 + sx;
    sectorTotals[sIdx]! += 1;

    if (prevBg && prevBg.length === count) {
      const ref = prevBg[i]!;
      const diff = Math.abs(luma - ref);
      nextBackground[i] = ref * (1 - alpha) + luma * alpha;
      if (diff >= cfg.pixelDelta) {
        changed += 1;
        sectorCounts[sIdx]! += 1;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        sumX += x;
        sumY += y;
      }
    } else {
      nextBackground[i] = luma;
    }
  }

  const sectorActivity = sectorCounts.map((c, idx) =>
    sectorTotals[idx] ? Number(((c / sectorTotals[idx]!) * 100).toFixed(1)) : 0,
  );

  // Coarse block-matching optical flow for global camera pan / tilt / shake
  let globalDx = 0;
  let globalDy = 0;
  let cameraMovement: CameraMovementType = "steady";
  if (prevFrameLuma && prevFrameLuma.length === count && width >= 12 && height >= 8) {
    let bestDx = 0;
    let bestDy = 0;
    let bestErr = Number.POSITIVE_INFINITY;
    let zeroErr = 0;
    const margin = 3;
    for (let dy = -2; dy <= 2; dy++) {
      for (let dx = -2; dx <= 2; dx++) {
        let err = 0;
        let samples = 0;
        for (let y = margin; y < height - margin; y += 2) {
          for (let x = margin; x < width - margin; x += 2) {
            err += Math.abs(nextFrameLuma[y * width + x]! - prevFrameLuma[(y - dy) * width + (x - dx)]!);
            samples += 1;
          }
        }
        const meanErr = samples > 0 ? err / samples : 0;
        if (dx === 0 && dy === 0) zeroErr = meanErr;
        if (meanErr < bestErr) {
          bestErr = meanErr;
          bestDx = dx;
          bestDy = dy;
        }
      }
    }
    const activeSectors = sectorActivity.filter((pct) => pct >= cfg.triggerPct * 0.9).length;
    if ((bestDx !== 0 || bestDy !== 0) && bestErr + 1.5 < zeroErr && activeSectors >= 6) {
      globalDx = bestDx;
      globalDy = bestDy;
      if (Math.abs(bestDx) >= Math.abs(bestDy)) {
        cameraMovement = bestDx > 0 ? "pan-right" : "pan-left";
      } else {
        cameraMovement = bestDy > 0 ? "tilt-down" : "tilt-up";
      }
    } else if (activeSectors >= 8 && (changed / count) * 100 >= Math.max(24, cfg.triggerPct * 4)) {
      cameraMovement = "shake";
    }
  }

  const avgLuma = Math.round(totalLuma / count);
  const lightCondition = classifyLightCondition(avgLuma);
  const motionPercent = prevBg
    ? Number(((changed / count) * 100).toFixed(1))
    : 0;
  const triggered = motionPercent >= cfg.triggerPct;
  const activity: MotionActivityLevel = triggered
    ? motionPercent >= cfg.triggerPct * 2.4
      ? "alert"
      : "active"
    : motionPercent >= cfg.triggerPct * 0.4
      ? "subtle"
      : "still";

  let bbox: Box2D | null = null;
  let zone = "center";
  if (changed > 0 && maxX >= minX && maxY >= minY) {
    const x = minX / width;
    const y = minY / height;
    const w = Math.max(1 / width, (maxX - minX + 1) / width);
    const h = Math.max(1 / height, (maxY - minY + 1) / height);
    bbox = {
      x: Number(x.toFixed(3)),
      y: Number(y.toFixed(3)),
      w: Number(w.toFixed(3)),
      h: Number(h.toFixed(3)),
    };
    const cx = sumX / changed / width;
    const cy = sumY / changed / height;
    zone = zoneLabelFor(cx, cy, w, h);
  }

  return {
    motionPercent,
    triggered,
    activity,
    avgLuma,
    lightCondition,
    zone,
    bbox,
    cameraMovement,
    globalShift: { dx: globalDx, dy: globalDy },
    sectorActivity,
    nextBackground,
    nextFrameLuma,
  };
}

/**
 * Connected-components skin + foreground cluster tracker for live hand
 * movement & gesture estimation across platforms (up to 2 hands).
 */
export function trackHandClusters(
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
  faceBox: Box2D | null,
  prevHands: TrackedHand[] = [],
  waveHistoryMap?: Map<number, number[]>,
): TrackedHand[] {
  const count = width * height;
  const mask = new Uint8Array(count);

  const fx0 = faceBox ? Math.max(0, Math.floor((faceBox.x - 0.04) * width)) : -1;
  const fx1 = faceBox ? Math.min(width, Math.ceil((faceBox.x + faceBox.w + 0.04) * width)) : -1;
  const fy0 = faceBox ? Math.max(0, Math.floor((faceBox.y - 0.04) * height)) : -1;
  const fy1 = faceBox ? Math.min(height, Math.ceil((faceBox.y + faceBox.h + 0.04) * height)) : -1;

  for (let i = 0; i < count; i++) {
    const x = i % width;
    const y = Math.floor(i / width);
    if (faceBox && x >= fx0 && x <= fx1 && y >= fy0 && y <= fy1) continue;
    const off = i * 4;
    if (isSkinPixel(rgba[off] ?? 0, rgba[off + 1] ?? 0, rgba[off + 2] ?? 0)) {
      mask[i] = 1;
    }
  }

  const visited = new Uint8Array(count);
  const clusters: { area: number; minX: number; maxX: number; minY: number; maxY: number }[] = [];
  const queue = new Int32Array(count);
  const minClusterCells = Math.max(4, Math.floor(count * 0.003));

  for (let i = 0; i < count; i++) {
    if (mask[i] !== 1 || visited[i] === 1) continue;
    let head = 0;
    let tail = 0;
    queue[tail++] = i;
    visited[i] = 1;
    let area = 0;
    let minX = width;
    let maxX = -1;
    let minY = height;
    let maxY = -1;

    while (head < tail) {
      const idx = queue[head++]!;
      const x = idx % width;
      const y = Math.floor(idx / width);
      area += 1;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;

      const neighbors = [
        x > 0 ? idx - 1 : -1,
        x + 1 < width ? idx + 1 : -1,
        y > 0 ? idx - width : -1,
        y + 1 < height ? idx + width : -1,
      ];
      for (const n of neighbors) {
        if (n >= 0 && mask[n] === 1 && visited[n] === 0) {
          visited[n] = 1;
          queue[tail++] = n;
        }
      }
    }

    if (area >= minClusterCells && area <= count * 0.4) {
      clusters.push({ area, minX, maxX, minY, maxY });
    }
  }

  clusters.sort((a, b) => b.area - a.area);
  const top = clusters.slice(0, 2);

  return top.map((c, idx) => {
    const bw = (c.maxX - c.minX + 1) / width;
    const bh = (c.maxY - c.minY + 1) / height;
    const bx = c.minX / width;
    const by = c.minY / height;
    const cx = bx + bw / 2;
    const cy = by + bh / 2;
    const bboxArea = Math.max(1, (c.maxX - c.minX + 1) * (c.maxY - c.minY + 1));
    const fillRatio = c.area / bboxArea;
    const aspect = bh / Math.max(0.02, bw);

    const prev = prevHands.reduce<TrackedHand | null>((best, cand) => {
      const d = Math.hypot(cand.x - cx, cand.y - cy);
      if (d > 0.28) return best;
      if (!best || d < Math.hypot(best.x - cx, best.y - cy)) return cand;
      return best;
    }, null);

    const id = prev?.id ?? idx + 1;
    const vx = prev ? Number((cx - prev.x).toFixed(3)) : 0;
    const vy = prev ? Number((cy - prev.y).toFixed(3)) : 0;

    let waving = false;
    if (waveHistoryMap) {
      const hist = [...(waveHistoryMap.get(id) ?? []), vx].slice(-7);
      waveHistoryMap.set(id, hist);
      let flips = 0;
      let lastSign = 0;
      for (const v of hist) {
        if (Math.abs(v) < 0.014) continue;
        const s = v > 0 ? 1 : -1;
        if (lastSign !== 0 && s !== lastSign) flips += 1;
        lastSign = s;
      }
      waving = flips >= 2;
    }

    let gesture = "Hand Present";
    if (waving) gesture = "Waving";
    else if (vy < -0.045) gesture = "Raising Hand";
    else if (Math.abs(vx) > 0.055) gesture = vx > 0 ? "Swipe Right" : "Swipe Left";
    else if (aspect >= 1.55 && fillRatio < 0.65) gesture = "Pointing";
    else if (fillRatio >= 0.68 && bw * bh < 0.045) gesture = "Closed Fist";
    else if (fillRatio < 0.56 && bw * bh >= 0.02) gesture = "Open Palm";
    else if (Math.hypot(vx, vy) > 0.02) gesture = "Moving";

    const fingers =
      gesture === "Closed Fist"
        ? 0
        : gesture === "Pointing"
          ? 1
          : gesture === "Open Palm" || gesture === "Waving"
            ? 5
            : 3;

    return {
      id,
      side: cx < 0.5 ? "left" : "right",
      gesture,
      fingers,
      x: Number(cx.toFixed(3)),
      y: Number(cy.toFixed(3)),
      vx,
      vy,
      waving,
      confidence: Math.min(98, Math.round(62 + (c.area / count) * 600)),
      box: {
        x: Number(bx.toFixed(3)),
        y: Number(by.toFixed(3)),
        w: Number(bw.toFixed(3)),
        h: Number(bh.toFixed(3)),
      },
    };
  });
}

/**
 * Estimates facial expression, eye blink/open state, smile curvature ratio, and
 * head movement from a grayscale RGBA crop inside a face ROI (native `FaceDetector`
 * box or estimated upper-frame portrait skin ROI).
 */
export function analyzeFacialExpression(
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
  detectedFaceBox: Box2D | null,
  prevFaceBox: Box2D | null = null,
): FacialExpressionState {
  let faceBox = detectedFaceBox;
  if (!faceBox) {
    // Infer largest portrait skin cluster in upper 75% of frame when ShapeDetection isn't available
    const visited = new Uint8Array(width * height);
    let best: { area: number; minX: number; maxX: number; minY: number; maxY: number } | null = null;
    const queue = new Int32Array(width * height);
    for (let y = 0; y < Math.floor(height * 0.78); y++) {
      for (let x = 0; x < width; x++) {
        const i = y * width + x;
        if (visited[i]) continue;
        const o = i * 4;
        if (!isSkinPixel(rgba[o] ?? 0, rgba[o + 1] ?? 0, rgba[o + 2] ?? 0)) continue;
        let head = 0;
        let tail = 0;
        queue[tail++] = i;
        visited[i] = 1;
        let area = 0;
        let minX = x;
        let maxX = x;
        let minY = y;
        let maxY = y;
        while (head < tail) {
          const idx = queue[head++]!;
          const px = idx % width;
          const py = Math.floor(idx / width);
          area += 1;
          if (px < minX) minX = px;
          if (px > maxX) maxX = px;
          if (py < minY) minY = py;
          if (py > maxY) maxY = py;
          for (const n of [
            px > 0 ? idx - 1 : -1,
            px + 1 < width ? idx + 1 : -1,
            py > 0 ? idx - width : -1,
            py + 1 < height ? idx + width : -1,
          ]) {
            if (n >= 0 && !visited[n]) {
              const no = n * 4;
              if (isSkinPixel(rgba[no] ?? 0, rgba[no + 1] ?? 0, rgba[no + 2] ?? 0)) {
                visited[n] = 1;
                queue[tail++] = n;
              }
            }
          }
        }
        if (area >= Math.max(10, width * height * 0.015) && (!best || area > best.area)) {
          best = { area, minX, maxX, minY, maxY };
        }
      }
    }
    if (best) {
      faceBox = {
        x: Number((best.minX / width).toFixed(3)),
        y: Number((best.minY / height).toFixed(3)),
        w: Number(((best.maxX - best.minX + 1) / width).toFixed(3)),
        h: Number(((best.maxY - best.minY + 1) / height).toFixed(3)),
      };
    }
  }

  if (!faceBox) {
    return {
      detected: false,
      expression: "No face in frame",
      eyes: "unknown",
      headMovement: "Steady",
      smileScore: 0,
      mouthOpenScore: 0,
      box: null,
    };
  }

  const lumaAt = (nx: number, ny: number): number => {
    const px = Math.min(width - 1, Math.max(0, Math.floor((faceBox!.x + nx * faceBox!.w) * width)));
    const py = Math.min(height - 1, Math.max(0, Math.floor((faceBox!.y + ny * faceBox!.h) * height)));
    const o = (py * width + px) * 4;
    return 0.299 * (rgba[o] ?? 0) + 0.587 * (rgba[o + 1] ?? 0) + 0.114 * (rgba[o + 2] ?? 0);
  };

  // Sample cheek luma vs eye-band luma vs mouth-center dark ratio
  const cheekLuma = (lumaAt(0.28, 0.56) + lumaAt(0.72, 0.56)) * 0.5;
  const eyeDarkness =
    Math.max(0, cheekLuma - (lumaAt(0.32, 0.34) + lumaAt(0.68, 0.34)) * 0.5) /
    Math.max(25, cheekLuma);
  const mouthCenterDip = Math.max(0, cheekLuma - lumaAt(0.5, 0.76)) / Math.max(25, cheekLuma);
  const mouthCornersDip =
    Math.max(0, cheekLuma - (lumaAt(0.32, 0.72) + lumaAt(0.68, 0.72)) * 0.5) /
    Math.max(25, cheekLuma);

  const mouthOpenScore = Number(Math.min(1, mouthCenterDip * 1.9).toFixed(2));
  const smileScore = Number(Math.min(1, mouthCornersDip * 2.1).toFixed(2));
  const eyes: FacialExpressionState["eyes"] =
    eyeDarkness < 0.08 ? "blinking" : eyeDarkness > 0.46 ? "wide" : "open";

  let headMovement = "Steady";
  if (prevFaceBox) {
    const dx = faceBox.x + faceBox.w / 2 - (prevFaceBox.x + prevFaceBox.w / 2);
    const dy = faceBox.y + faceBox.h / 2 - (prevFaceBox.y + prevFaceBox.h / 2);
    const dw = faceBox.w - prevFaceBox.w;
    if (dw > 0.028) headMovement = "Leaning Closer";
    else if (dw < -0.028) headMovement = "Moving Back";
    else if (Math.abs(dx) > 0.035) headMovement = dx > 0 ? "Turning Right" : "Turning Left";
    else if (Math.abs(dy) > 0.03) headMovement = dy > 0 ? "Nodding Down" : "Tilting Up";
  }

  let expression = "Calm / Neutral";
  if (mouthOpenScore > 0.52 && eyes === "wide") expression = "Surprised";
  else if (mouthOpenScore > 0.45) expression = "Speaking / Open";
  else if (smileScore > 0.34 && smileScore > mouthOpenScore * 0.85) expression = "Happy / Smiling";
  else if (eyes === "blinking") expression = "Blinking / Relaxed";
  else if (headMovement !== "Steady") expression = headMovement;

  return {
    detected: true,
    expression,
    eyes,
    headMovement,
    smileScore,
    mouthOpenScore,
    box: faceBox,
  };
}

export function drawPerceptionHud(
  canvas: HTMLCanvasElement,
  analysis: MotionAnalysis | null,
  face: FacialExpressionState | null,
  hands: TrackedHand[],
) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  // Mirror X coordinates to match mirrored selfie video (`scaleX(-1)`)
  const mapX = (nx: number, nw: number) => (1 - nx - nw) * w;

  if (analysis?.bbox && analysis.motionPercent >= 1.5) {
    const bx = mapX(analysis.bbox.x, analysis.bbox.w);
    const by = analysis.bbox.y * h;
    ctx.strokeStyle = analysis.triggered ? "#f97316" : "#34d399";
    ctx.lineWidth = 2;
    ctx.strokeRect(bx, by, analysis.bbox.w * w, analysis.bbox.h * h);
  }

  if (face?.detected && face.box) {
    const fx = mapX(face.box.x, face.box.w);
    const fy = face.box.y * h;
    const fw = face.box.w * w;
    const fh = face.box.h * h;
    ctx.strokeStyle = "#a78bfa";
    ctx.lineWidth = 2;
    ctx.strokeRect(fx, fy, fw, fh);
    ctx.fillStyle = "rgba(17, 24, 39, 0.78)";
    ctx.fillRect(fx, Math.max(0, fy - 18), Math.min(w - fx, 158), 16);
    ctx.fillStyle = "#f5f3ff";
    ctx.font = "600 10px sans-serif";
    ctx.fillText(face.expression, fx + 4, Math.max(11, fy - 6));
  }

  for (const hand of hands) {
    const hx = mapX(hand.box.x, hand.box.w);
    const hy = hand.box.y * h;
    const hw = hand.box.w * w;
    const hh = hand.box.h * h;
    ctx.strokeStyle = hand.waving ? "#f43f5e" : "#38bdf8";
    ctx.lineWidth = 2;
    ctx.strokeRect(hx, hy, hw, hh);
    ctx.fillStyle = "rgba(12, 18, 30, 0.78)";
    ctx.fillRect(hx, Math.max(0, hy - 18), Math.min(w - hx, 128), 16);
    ctx.fillStyle = "#e0f2fe";
    ctx.font = "600 10px sans-serif";
    ctx.fillText(`${hand.gesture}`, hx + 4, Math.max(11, hy - 6));
  }

  if (analysis && analysis.cameraMovement !== "steady") {
    ctx.fillStyle = "rgba(234, 88, 12, 0.88)";
    ctx.fillRect(8, 8, 146, 20);
    ctx.fillStyle = "#ffffff";
    ctx.font = "700 10px monospace";
    ctx.fillText(`CAM: ${analysis.cameraMovement.toUpperCase()}`, 14, 21);
  }
}

export function estimateForegroundPresenceRatio(rgba: Uint8ClampedArray): number {
  const count = Math.floor(rgba.length / 4);
  if (count === 0) return 0;
  let skinHits = 0;
  for (let i = 0; i < count; i++) {
    const off = i * 4;
    if (isSkinPixel(rgba[off] ?? 0, rgba[off + 1] ?? 0, rgba[off + 2] ?? 0)) {
      skinHits += 1;
    }
  }
  return Number((skinHits / count).toFixed(3));
}

export async function listWebMediaCameras(): Promise<CameraDevice[]> {
  if (typeof navigator === "undefined" || !navigator.mediaDevices?.enumerateDevices) {
    return [];
  }
  try {
    const devs = await navigator.mediaDevices.enumerateDevices();
    return devs
      .filter((d) => d.kind === "videoinput")
      .map((d, idx) => ({
        id: d.deviceId || `cam-${idx}`,
        name: d.label || `Camera ${idx + 1}`,
        position: /front|facetime|user/i.test(d.label)
          ? "front"
          : /back|rear|environment/i.test(d.label)
            ? "back"
            : "external",
        connected: true,
      }));
  } catch {
    return [];
  }
}

export function mergeCameraDevices(
  nativeDevices: CameraDevice[],
  webDevices: CameraDevice[],
): CameraDevice[] {
  const merged = new Map<string, CameraDevice>();
  for (const d of nativeDevices) merged.set(d.id, d);
  for (const d of webDevices) {
    const exists = Array.from(merged.values()).some(
      (x) => x.id === d.id || (x.name && d.name && x.name.toLowerCase() === d.name.toLowerCase()),
    );
    if (!exists) merged.set(d.id, d);
  }
  return Array.from(merged.values());
}

/**
 * Cross-platform WebView snapshot analyzer for Camera Vision detection
 * (faces + expression + hands + barcodes/QR + scene light) when macOS helper
 * isn't attached.
 */
export async function detectCameraSnapshotWeb(deviceId?: string): Promise<CameraDetection> {
  if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
    throw new Error("Camera access is not available in this WebView.");
  }
  const constraints: MediaStreamConstraints = {
    video: deviceId
      ? { deviceId: { exact: deviceId }, width: { ideal: 960 }, height: { ideal: 540 } }
      : { width: { ideal: 960 }, height: { ideal: 540 }, facingMode: "user" },
    audio: false,
  };
  const stream = await navigator.mediaDevices.getUserMedia(constraints);
  try {
    const video = document.createElement("video");
    video.playsInline = true;
    video.muted = true;
    video.srcObject = stream;
    await video.play();
    await new Promise((r) => window.setTimeout(r, 420));

    const w = Math.max(320, video.videoWidth || 640);
    const h = Math.max(240, video.videoHeight || 480);
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) throw new Error("Canvas 2D context unavailable.");
    ctx.drawImage(video, 0, 0, w, h);

    const preview = canvas.toDataURL("image/jpeg", 0.78);
    const gridW = 64;
    const gridH = 48;
    const small = document.createElement("canvas");
    small.width = gridW;
    small.height = gridH;
    const sctx = small.getContext("2d", { willReadFrequently: true });
    let avgLuma = 0;
    let presenceRatio = 0;
    let smallRgba: Uint8ClampedArray | null = null;
    if (sctx) {
      sctx.drawImage(canvas, 0, 0, gridW, gridH);
      smallRgba = sctx.getImageData(0, 0, gridW, gridH).data;
      const mot = analyzeMotionGrid(null, smallRgba, gridW, gridH);
      avgLuma = mot.avgLuma;
      presenceRatio = estimateForegroundPresenceRatio(smallRgba);
    }

    let faces = 0;
    let faceBox: Box2D | null = null;
    const FaceDet = (window as unknown as {
      FaceDetector?: new (opts?: object) => {
        detect: (img: HTMLCanvasElement) => Promise<{ boundingBox?: DOMRectReadOnly }[]>;
      };
    }).FaceDetector;
    if (FaceDet) {
      try {
        const res = await new FaceDet({ fastMode: true, maxDetectedFaces: 6 }).detect(canvas);
        faces = res.length;
        const bb = res[0]?.boundingBox;
        if (bb) {
          faceBox = { x: bb.x / w, y: bb.y / h, w: bb.width / w, h: bb.height / h };
        }
      } catch {
        faces = 0;
      }
    }

    const faceExpr = smallRgba
      ? analyzeFacialExpression(smallRgba, gridW, gridH, faceBox)
      : null;
    const hands = smallRgba
      ? trackHandClusters(smallRgba, gridW, gridH, faceExpr?.box ?? null)
      : [];
    const humans = faces > 0 || faceExpr?.detected ? Math.max(1, faces) : presenceRatio >= 0.06 ? 1 : 0;

    const barcodes: BarcodeHit[] = [];
    const BarcodeDet = (window as unknown as {
      BarcodeDetector?: new () => { detect: (img: HTMLCanvasElement) => Promise<{ format?: string; rawValue?: string }[]> };
    }).BarcodeDetector;
    if (BarcodeDet) {
      try {
        const res = await new BarcodeDet().detect(canvas);
        for (const b of res) {
          if (b.rawValue) {
            barcodes.push({
              symbology: b.format ?? "barcode",
              payload: b.rawValue.slice(0, 512),
            });
          }
        }
      } catch {
        /* BarcodeDetector unsupported in this runtime */
      }
    }

    const summaryLines: string[] = [
      `Scene light: ${classifyLightCondition(avgLuma)} (luma ${avgLuma}/255)`,
      `Expression: ${faceExpr?.expression ?? "Unknown"} (eyes: ${faceExpr?.eyes ?? "unknown"})`,
      `Hands detected: ${hands.length ? hands.map((hd) => `${hd.side} ${hd.gesture}`).join(", ") : "None"}`,
    ];
    if (barcodes.length > 0) {
      summaryLines.push(`Barcodes: ${barcodes.map((b) => `${b.symbology}: ${b.payload}`).join("; ")}`);
    }

    return {
      text: summaryLines.join("\n"),
      lines: summaryLines.length,
      truncated: false,
      faces: Math.max(faces, faceExpr?.detected ? 1 : 0),
      humans,
      expression: faceExpr?.expression ?? "Calm / Neutral",
      eyes: faceExpr?.eyes ?? "unknown",
      hands: hands.map(({ side, gesture, fingers, x, y, confidence }) => ({
        side,
        gesture,
        fingers,
        x,
        y,
        confidence,
      })),
      barcodes,
      luma: avgLuma,
      preview,
    };
  } finally {
    stream.getTracks().forEach((t) => t.stop());
  }
}

export interface DeviceMotionReading {
  acceleration: number;
  moving: boolean;
  shake: boolean;
}

export function classifyDeviceAcceleration(ax: number, ay: number, az: number): DeviceMotionReading {
  const mag = Math.hypot(ax, ay, az);
  return {
    acceleration: Number(mag.toFixed(2)),
    moving: mag >= 1.15,
    shake: mag >= 11.5,
  };
}
