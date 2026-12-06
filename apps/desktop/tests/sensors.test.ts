import test from "node:test";
import assert from "node:assert/strict";
import {
  ALL_CAPABILITIES,
  READ_ONLY_CAPABILITIES,
  applyPreviewCapability,
  createPreviewPerms,
  detectAccessProfile,
} from "../src/lib/ipc.ts";
import { splitReply } from "../src/lib/conversation.ts";
import {
  analyzeFacialExpression,
  analyzeMotionGrid,
  classifyDeviceAcceleration,
  estimateForegroundPresenceRatio,
  mergeCameraDevices,
  trackHandClusters,
} from "../src/lib/sensors.ts";

function makeSolidRgba(w: number, h: number, r: number, g: number, b: number): Uint8ClampedArray {
  const out = new Uint8ClampedArray(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    const o = i * 4;
    out[o] = r;
    out[o + 1] = g;
    out[o + 2] = b;
    out[o + 3] = 255;
  }
  return out;
}

function paintBox(buf: Uint8ClampedArray, w: number, x0: number, y0: number, bw: number, bh: number, r: number, g: number, b: number) {
  for (let y = y0; y < y0 + bh; y++) {
    for (let x = x0; x < x0 + bw; x++) {
      const o = (y * w + x) * 4;
      buf[o] = r;
      buf[o + 1] = g;
      buf[o + 2] = b;
    }
  }
}

test("analyzeMotionGrid detects localized motion zones and global camera pan/shift", () => {
  const w = 18;
  const h = 12;
  const base = makeSolidRgba(w, h, 30, 30, 30);
  const frame0 = analyzeMotionGrid(null, base, w, h, "medium");
  assert.equal(frame0.motionPercent, 0);
  assert.equal(frame0.cameraMovement, "steady");

  // Paint top-left 4x3 block bright (~5.6% of grid)
  const moved = makeSolidRgba(w, h, 30, 30, 30);
  paintBox(moved, w, 0, 0, 4, 3, 210, 210, 210);
  const med = analyzeMotionGrid(frame0.nextBackground, moved, w, h, "medium");
  assert.equal(med.triggered, true);
  assert.equal(med.zone, "top-left");
  assert.equal(med.cameraMovement, "steady");

  // Simulate aperiodic vertical stripes moving +2px right in image -> camera panning left
  const texA = makeSolidRgba(w, h, 40, 40, 40);
  for (let y = 0; y < h; y++) {
    paintBox(texA, w, 4, y, 2, 1, 200, 200, 200);
    paintBox(texA, w, 11, y, 2, 1, 200, 200, 200);
  }
  const fA = analyzeMotionGrid(null, texA, w, h, "high");
  const texB = makeSolidRgba(w, h, 40, 40, 40);
  for (let y = 0; y < h; y++) {
    paintBox(texB, w, 6, y, 2, 1, 200, 200, 200);
    paintBox(texB, w, 13, y, 2, 1, 200, 200, 200);
  }
  const fB = analyzeMotionGrid(fA.nextBackground, texB, w, h, "high", 0.14, fA.nextFrameLuma);
  assert.equal(fB.cameraMovement, "pan-right");
  assert.equal(fB.globalShift.dx, 2);
});

test("trackHandClusters detects hand position, swipe, and wave oscillation", () => {
  const w = 32;
  const h = 24;
  const faceBox = { x: 0.35, y: 0.1, w: 0.3, h: 0.35 };
  const waveMap = new Map<number, number[]>();

  let prev: ReturnType<typeof trackHandClusters> = [];
  const xs = [4, 9, 4, 9, 4];
  for (const hx of xs) {
    const frame = makeSolidRgba(w, h, 20, 25, 35);
    paintBox(frame, w, hx, 13, 4, 6, 195, 138, 108);
    prev = trackHandClusters(frame, w, h, faceBox, prev, waveMap);
  }
  assert.equal(prev.length, 1);
  assert.equal(prev[0]?.waving, true);
  assert.equal(prev[0]?.gesture, "Waving");
});

test("analyzeFacialExpression distinguishes smiling, speaking, and head tilt", () => {
  const w = 32;
  const h = 24;
  const box = { x: 0.25, y: 0.125, w: 0.5, h: 0.75 }; // 16x18 portrait ROI

  // Neutral face with bright cheeks & subtle eye pupils
  const baseFace = makeSolidRgba(w, h, 20, 20, 20);
  paintBox(baseFace, w, 8, 3, 16, 18, 200, 145, 115);
  // Open eye regions with natural shadow contrast
  paintBox(baseFace, w, 12, 8, 2, 2, 135, 98, 78);
  paintBox(baseFace, w, 18, 8, 2, 2, 135, 98, 78);
  const calm = analyzeFacialExpression(baseFace, w, h, box);
  assert.equal(calm.detected, true);
  assert.equal(calm.eyes, "open");

  // Open mouth center dip -> Speaking / Open
  const openMouth = new Uint8ClampedArray(baseFace);
  paintBox(openMouth, w, 15, 15, 3, 3, 40, 25, 25);
  const speaking = analyzeFacialExpression(openMouth, w, h, box);
  assert.equal(speaking.expression, "Speaking / Open");

  // Smile corners dark while center slightly brighter than corners
  const smileFace = new Uint8ClampedArray(baseFace);
  paintBox(smileFace, w, 12, 15, 2, 2, 60, 35, 30);
  paintBox(smileFace, w, 19, 15, 2, 2, 60, 35, 30);
  const smiling = analyzeFacialExpression(smileFace, w, h, box);
  assert.equal(smiling.expression, "Happy / Smiling");
});

test("estimateForegroundPresenceRatio, classifyDeviceAcceleration, mergeCameraDevices and splitReply work", () => {
  const warm = makeSolidRgba(8, 8, 195, 138, 108);
  assert.ok(estimateForegroundPresenceRatio(warm) > 0.9);
  const shake = classifyDeviceAcceleration(10, 7, 4);
  assert.equal(shake.shake, true);

  const merged = mergeCameraDevices(
    [{ id: "cam-a", name: "MacBook Pro Camera", position: "front", connected: true }],
    [
      { id: "web-1", name: "MacBook Pro Camera", position: "front", connected: true },
      { id: "web-2", name: "OBS Virtual Camera", position: "external", connected: true },
    ],
  );
  assert.equal(merged.length, 2);
  assert.equal(splitReply("Inspecting.\nTOOL: see screen", true).tool?.kind, "see_screen");
  assert.equal(splitReply("Inspecting.\nTOOL: screen ui", true).tool?.kind, "screen_ui");
});

test("one-click permission profiles switch between read_write, read_only, custom, and off", () => {
  const rw = createPreviewPerms("read_write");
  assert.equal(detectAccessProfile(rw), "read_write");
  assert.equal(rw.items.length, ALL_CAPABILITIES.length);
  assert.ok(rw.items.every((i) => i.granted));

  const ro = createPreviewPerms("read_only");
  assert.equal(detectAccessProfile(ro), "read_only");
  assert.equal(
    ro.items.filter((i) => i.granted).length,
    READ_ONLY_CAPABILITIES.length,
  );
  assert.equal(ro.items.find((i) => i.capability === "ComputerAutomation")?.granted, false);

  const custom = applyPreviewCapability(ro, "ComputerAutomation", true);
  assert.equal(detectAccessProfile(custom), "custom");

  const off = createPreviewPerms("off");
  assert.equal(detectAccessProfile(off), "off");
  assert.ok(off.items.every((i) => !i.granted));
});
