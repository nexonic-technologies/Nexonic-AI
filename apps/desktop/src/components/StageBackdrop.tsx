import { useEffect, useRef } from "react";
import type { MotionLevel, Theme } from "@nexonic/design-system";
import { levels } from "../lib/levels";

/**
 * Interactive visual intelligence backdrop strictly behind Sharee, the Core,
 * and Nexa. Renders rotating orbital gyro arcs, flowing synaptic Bezier data
 * splines with gliding light packets, a pointer-reactive geometric
 * constellation mesh (nodes, orbital rings, micro-diamonds, plus markers),
 * subtle horizon spectrum ticks, and minimal edge telemetry tags.
 * Never reports fake activity: real speech/thinking accelerates photon flow.
 */

type ShapeKind = "dot" | "ring" | "diamond" | "cross";

interface LatticeNode {
  bx: number;
  by: number;
  vx: number;
  vy: number;
  depth: number;
  phase: number;
  size: number;
  kind: ShapeKind;
  side: "sharee" | "core" | "nexa";
}

interface Ripple {
  x: number;
  y: number;
  born: number;
}

const NODE_RGB: Record<string, string> = {
  Reasoning: "157, 123, 255",
  Perception: "63, 200, 255",
  Memory: "255, 95, 168",
  Planning: "158, 240, 90",
  Learning: "255, 210, 74",
  Action: "255, 122, 69",
};

const MICRO_HUD: readonly { label: string; x: number; y: number; side: "sharee" | "core" | "nexa" }[] = [
  { label: "NEXONIC // CORE", x: 0.5, y: 0.065, side: "core" },
  { label: "SHAREE · SYNC", x: 0.14, y: 0.08, side: "sharee" },
  { label: "NEXA · SYNC", x: 0.86, y: 0.08, side: "nexa" },
];

const SPEED_SCALE: Record<MotionLevel, number> = {
  off: 0,
  minimal: 0.35,
  balanced: 1,
  cinematic: 1.55,
};

function clamp01(n: number): number {
  return Math.min(1, Math.max(0, n));
}

function cubicPoint(
  t: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  x3: number,
  y3: number,
): [number, number] {
  const u = 1 - t;
  const tt = t * t;
  const uu = u * u;
  const uuu = uu * u;
  const ttt = tt * t;
  return [
    uuu * x0 + 3 * uu * t * x1 + 3 * u * tt * x2 + ttt * x3,
    uuu * y0 + 3 * uu * t * y1 + 3 * u * tt * y2 + ttt * y3,
  ];
}

export function StageBackdrop({
  motion = "balanced",
  reduced = false,
  activity = 0,
  focus = null,
  theme = "dark",
}: {
  motion?: MotionLevel;
  reduced?: boolean;
  activity?: number;
  focus?: string | null;
  theme?: Theme;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const activityRef = useRef(activity);
  const focusRef = useRef<string | null>(focus);
  const themeRef = useRef<Theme>(theme);
  activityRef.current = activity;
  focusRef.current = focus;
  themeRef.current = theme;

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    const speed = reduced && motion !== "off" ? SPEED_SCALE.minimal : SPEED_SCALE[motion];
    const pointer = { x: 0.5, y: 0.45, tx: 0.5, ty: 0.45, active: false };
    const ripples: Ripple[] = [];

    const shapes: ShapeKind[] = ["dot", "ring", "diamond", "cross"];
    const nodes: LatticeNode[] = Array.from({ length: 44 }, (_, i) => {
      const bx = ((i * 67 + 13) % 96) / 100 + 0.02;
      const by = ((i * 43 + 17) % 88) / 100 + 0.06;
      const depth = 0.45 + ((i * 29) % 55) / 100;
      const angle = (i * 2.39996) % (Math.PI * 2);
      const drift = 0.004 + depth * 0.006;
      return {
        bx,
        by,
        vx: Math.cos(angle) * drift,
        vy: Math.sin(angle) * drift * 0.7,
        depth,
        phase: i * 0.85,
        size: 1.6 + (i % 4) * 0.8,
        kind: shapes[i % shapes.length]!,
        side: bx < 0.36 ? "sharee" : bx > 0.64 ? "nexa" : "core",
      };
    });

    let w = 0;
    let h = 0;
    let dpr = 1;
    let raf = 0;
    let prev = 0;
    let lastDraw = performance.now();

    const fit = () => {
      const rect = canvas.getBoundingClientRect();
      dpr = Math.min(window.devicePixelRatio || 1, motion === "minimal" ? 1.5 : 2);
      w = Math.max(1, Math.round(rect.width * dpr));
      h = Math.max(1, Math.round(rect.height * dpr));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
    };
    const ro = new ResizeObserver(fit);
    ro.observe(canvas);
    fit();

    const onMove = (e: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const nx = (e.clientX - rect.left) / rect.width;
      const ny = (e.clientY - rect.top) / rect.height;
      pointer.tx = clamp01(nx);
      pointer.ty = clamp01(ny);
      pointer.active = nx >= -0.05 && nx <= 1.05 && ny >= -0.05 && ny <= 1.05;
    };
    const onDown = (e: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) return;
      if (ripples.length >= 6) ripples.shift();
      ripples.push({
        x: clamp01((e.clientX - rect.left) / Math.max(1, rect.width)),
        y: clamp01((e.clientY - rect.top) / Math.max(1, rect.height)),
        born: performance.now(),
      });
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });

    const draw = (now: number) => {
      const dt = Math.min(0.08, Math.max(0, (now - lastDraw) / 1000));
      lastDraw = now;
      const t = now / 1000;
      const isLight = themeRef.current === "light";
      const liveLevel = Math.min(1, Math.max(levels.sharee, levels.nexa, levels.user));
      const act = liveLevel > 0 ? Math.max(activityRef.current, liveLevel) : 0;
      const focusedNode = focusRef.current;

      pointer.x += (pointer.tx - pointer.x) * 0.08;
      pointer.y += (pointer.ty - pointer.y) * 0.08;

      ctx.clearRect(0, 0, w, h);

      const baseRgb = isLight ? "51, 65, 85" : "148, 163, 184";
      const shareeRgb = isLight ? "14, 165, 233" : "0, 222, 198";
      const nexaRgb = isLight ? "217, 119, 6" : "255, 181, 104";
      const coreRgb = isLight ? "99, 102, 241" : "167, 139, 250";
      const focusRgb = focusedNode ? NODE_RGB[focusedNode] ?? shareeRgb : null;
      const px = pointer.x * w;
      const py = pointer.y * h;
      const maxR = Math.max(1, Math.min(w, h) * 0.34);

      for (let i = ripples.length - 1; i >= 0; i--) {
        if (now - ripples[i]!.born > 1800) ripples.splice(i, 1);
      }

      // Soft exclusion around Sharee, Core, and Nexa so foreground stays bold
      const foregroundFade = (nx: number, ny: number): number => {
        const coreClear = Math.min(1, Math.hypot((nx - 0.5) / 0.15, (ny - 0.45) / 0.24));
        const leftClear = Math.min(1, Math.hypot((nx - 0.16) / 0.13, (ny - 0.45) / 0.28));
        const rightClear = Math.min(1, Math.hypot((nx - 0.84) / 0.13, (ny - 0.45) / 0.28));
        return 0.34 + 0.66 * Math.min(coreClear, leftClear, rightClear);
      };

      const rippleBoostAt = (nx: number, ny: number): number => {
        let boost = 0;
        for (const r of ripples) {
          const age = Math.max(0, (now - r.born) / 1800);
          if (age >= 1) continue;
          const radius = age * 0.75;
          const dist = Math.hypot(nx - r.x, ny - r.y);
          const band = Math.max(0, 1 - Math.abs(dist - radius) / 0.08);
          boost = Math.max(boost, band * (1 - age));
        }
        return boost;
      };

      const parX = (pointer.x - 0.5) * w * 0.032;
      const parY = (pointer.y - 0.5) * h * 0.024;
      const cx = w * 0.5 + parX * 0.6;
      const cy = h * 0.44 + parY * 0.6;
      const minDim = Math.min(w, h);

      // 1. Orbital gyroscopic telemetry rings & rotating arc segments behind the Core
      const ringSpecs = [
        { r: minDim * 0.34, rot: t * 0.07 * speed, dash: [14, 10], w: 1, col: focusRgb ?? coreRgb, a: isLight ? 0.13 : 0.14 },
        { r: minDim * 0.46, rot: -t * 0.045 * speed, dash: [24, 14, 5, 14], w: 1.1, col: shareeRgb, a: isLight ? 0.11 : 0.12 },
        { r: minDim * 0.58, rot: t * 0.03 * speed, dash: [4, 18], w: 1.2, col: nexaRgb, a: isLight ? 0.09 : 0.1 },
      ];
      for (const spec of ringSpecs) {
        if (spec.r <= 2) continue;
        ctx.save();
        ctx.translate(cx, cy);
        ctx.rotate(spec.rot);
        ctx.strokeStyle = `rgba(${spec.col}, ${spec.a * (1 + act * 0.6)})`;
        ctx.lineWidth = spec.w * dpr;
        ctx.setLineDash(spec.dash.map((v) => v * dpr));
        ctx.beginPath();
        ctx.arc(0, 0, spec.r, 0, Math.PI * 2);
        ctx.stroke();
        ctx.restore();
      }
      ctx.setLineDash([]);

      // 2. Flowing neural Bezier data splines & gliding energy packets (Sharee <-> Core <-> Nexa)
      const flowMul = speed * (1 + act * 1.15);
      const waveOffsets = [-0.18, 0.02, 0.2];
      waveOffsets.forEach((off, idx) => {
        const yMid = h * (0.44 + off) + parY * (0.5 + idx * 0.2);
        const amp = h * (idx === 1 ? 0.07 : 0.12) * Math.sin(t * 0.4 * speed + idx * 1.9);
        const x0 = w * 0.04;
        const y0 = yMid + (idx - 1) * h * 0.05;
        const x1 = w * 0.34;
        const y1 = yMid - amp;
        const x2 = w * 0.66;
        const y2 = yMid + amp;
        const x3 = w * 0.96;
        const y3 = yMid - (idx - 1) * h * 0.05;

        const grad = ctx.createLinearGradient(x0, y0, x3, y3);
        grad.addColorStop(0, `rgba(${shareeRgb}, 0)`);
        grad.addColorStop(0.28, `rgba(${shareeRgb}, ${isLight ? 0.12 : 0.13})`);
        grad.addColorStop(0.5, `rgba(${focusRgb ?? coreRgb}, ${isLight ? 0.12 : 0.14})`);
        grad.addColorStop(0.72, `rgba(${nexaRgb}, ${isLight ? 0.12 : 0.13})`);
        grad.addColorStop(1, `rgba(${nexaRgb}, 0)`);

        ctx.strokeStyle = grad;
        ctx.lineWidth = Math.max(1, dpr * (idx === 1 ? 1.2 : 0.9));
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.bezierCurveTo(x1, y1, x2, y2, x3, y3);
        ctx.stroke();

        // Gliding energy photon packets along each spline
        if (speed > 0 || act > 0) {
          for (let p = 0; p < 2; p++) {
            const rawPhase = ((t * (0.07 + idx * 0.018) * flowMul + p * 0.5 + idx * 0.23) % 1 + 1) % 1;
            const prog = idx % 2 === 0 ? rawPhase : 1 - rawPhase;
            const [pxPt, pyPt] = cubicPoint(prog, x0, y0, x1, y1, x2, y2, x3, y3);
            const packetRgb = prog < 0.45 ? shareeRgb : prog > 0.55 ? nexaRgb : focusRgb ?? coreRgb;
            const edgeFade = Math.sin(prog * Math.PI);
            const packetAlpha = edgeFade * (isLight ? 0.36 : 0.48) * foregroundFade(pxPt / w, pyPt / h);

            ctx.fillStyle = `rgba(${packetRgb}, ${packetAlpha})`;
            ctx.beginPath();
            ctx.arc(pxPt, pyPt, 2.3 * dpr, 0, Math.PI * 2);
            ctx.fill();

            const halo = ctx.createRadialGradient(pxPt, pyPt, 0, pxPt, pyPt, 12 * dpr);
            halo.addColorStop(0, `rgba(${packetRgb}, ${packetAlpha * 0.55})`);
            halo.addColorStop(1, `rgba(${packetRgb}, 0)`);
            ctx.fillStyle = halo;
            ctx.beginPath();
            ctx.arc(pxPt, pyPt, 12 * dpr, 0, Math.PI * 2);
            ctx.fill();
          }
        }
      });

      // 3. Animated interactive geometric constellation elements (nodes, orbital rings, diamonds, crosses)
      const projected: { x: number; y: number; near: number; rgb: string }[] = [];
      for (const n of nodes) {
        if (speed > 0) {
          n.bx += n.vx * speed * dt;
          n.by += n.vy * speed * dt;
          if (n.bx > 0.98) n.bx = 0.02;
          if (n.bx < 0.02) n.bx = 0.98;
          if (n.by > 0.95) n.by = 0.05;
          if (n.by < 0.05) n.by = 0.95;
        }
        const wobX = speed > 0 ? Math.sin(t * 0.55 * speed + n.phase) * 0.008 : 0;
        const wobY = speed > 0 ? Math.cos(t * 0.45 * speed + n.phase) * 0.008 : 0;
        const nx = clamp01(n.bx + wobX + (pointer.x - 0.5) * 0.045 * n.depth);
        const ny = clamp01(n.by + wobY + (pointer.y - 0.5) * 0.036 * n.depth);
        const sx = nx * w;
        const sy = ny * h;

        const dist = pointer.active ? Math.hypot(sx - px, sy - py) : maxR * 2;
        const near = clamp01(1 - dist / maxR);
        const rip = rippleBoostAt(nx, ny);
        const baseColor = n.side === "sharee" ? shareeRgb : n.side === "nexa" ? nexaRgb : coreRgb;
        const rgb = focusRgb && near > 0.15 ? focusRgb : near > 0.1 || rip > 0.15 ? baseColor : baseRgb;
        const mask = foregroundFade(nx, ny);
        const alpha = Math.min(0.65, (0.14 + near * 0.36 + rip * 0.32 + act * 0.12) * mask * (isLight ? 1.05 : 1));
        const rSize = (n.size + near * 1.8 + rip * 1.5) * dpr;

        projected.push({ x: sx, y: sy, near, rgb });

        ctx.save();
        ctx.translate(sx, sy);
        if (n.kind === "dot") {
          ctx.fillStyle = `rgba(${rgb}, ${alpha})`;
          ctx.beginPath();
          ctx.arc(0, 0, rSize * 0.85, 0, Math.PI * 2);
          ctx.fill();
        } else if (n.kind === "ring") {
          ctx.strokeStyle = `rgba(${rgb}, ${alpha})`;
          ctx.lineWidth = Math.max(0.9, dpr);
          ctx.beginPath();
          ctx.arc(0, 0, rSize * 1.45, 0, Math.PI * 2);
          ctx.stroke();
        } else if (n.kind === "diamond") {
          ctx.rotate(t * 0.4 * speed + n.phase);
          ctx.strokeStyle = `rgba(${rgb}, ${alpha})`;
          ctx.lineWidth = Math.max(0.9, dpr);
          ctx.strokeRect(-rSize, -rSize, rSize * 2, rSize * 2);
        } else {
          ctx.strokeStyle = `rgba(${rgb}, ${alpha})`;
          ctx.lineWidth = Math.max(0.9, dpr);
          const arm = rSize * 1.4;
          ctx.beginPath();
          ctx.moveTo(-arm, 0);
          ctx.lineTo(arm, 0);
          ctx.moveTo(0, -arm);
          ctx.lineTo(0, arm);
          ctx.stroke();
        }
        ctx.restore();
      }

      // Synaptic constellation connections (ambient weak links + vivid interactive links around pointer)
      ctx.lineWidth = Math.max(0.8, 0.9 * dpr);
      const linkDist = maxR * 0.62;
      for (let i = 0; i < projected.length; i++) {
        const a = projected[i]!;
        if (pointer.active) {
          const pd = Math.hypot(a.x - px, a.y - py);
          if (pd < maxR * 0.68) {
            const pa = (1 - pd / (maxR * 0.68)) * (isLight ? 0.24 : 0.28);
            ctx.strokeStyle = `rgba(${a.rgb}, ${pa})`;
            ctx.beginPath();
            ctx.moveTo(a.x, a.y);
            ctx.lineTo(px, py);
            ctx.stroke();
          }
        }
        for (let j = i + 1; j < projected.length; j++) {
          const b = projected[j]!;
          const d = Math.hypot(a.x - b.x, a.y - b.y);
          if (d > linkDist) continue;
          const activeBoost = Math.max(a.near, b.near);
          const lineAlpha = (1 - d / linkDist) * (0.045 + activeBoost * 0.22) * (isLight ? 0.9 : 1);
          if (lineAlpha <= 0.015) continue;
          ctx.strokeStyle = `rgba(${a.rgb}, ${lineAlpha})`;
          ctx.beginPath();
          ctx.moveTo(a.x, a.y);
          ctx.lineTo(b.x, b.y);
          ctx.stroke();
        }
      }

      // 4. Subtle animated harmonic bar pulse clusters on lower left/right horizon
      const barCount = 14;
      for (let side = 0; side < 2; side++) {
        const baseCol = side === 0 ? shareeRgb : nexaRgb;
        const startX = side === 0 ? w * 0.29 : w * 0.71 - barCount * 7 * dpr;
        const baseY = h * 0.89;
        for (let b = 0; b < barCount; b++) {
          const waveH = (4 + 8 * Math.abs(Math.sin(t * (1.2 + act * 1.4) * Math.max(0.25, speed) + b * 0.45 + side * 2))) * dpr;
          const bx = startX + b * 7 * dpr;
          ctx.fillStyle = `rgba(${baseCol}, ${isLight ? 0.14 : 0.15})`;
          ctx.fillRect(bx, baseY - waveH, 2.2 * dpr, waveH);
        }
      }

      // 5. Minimal corner micro-telemetry markers (clean, zero word clutter)
      const fontSize = Math.round(Math.max(9.5, Math.min(11, w / (128 * dpr))) * dpr);
      ctx.font = `500 ${fontSize}px "Geist Mono Variable", "SF Mono", ui-monospace, monospace`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      for (const hud of MICRO_HUD) {
        const hx = hud.x * w + parX * 0.35;
        const hy = hud.y * h + parY * 0.35;
        const col = hud.side === "sharee" ? shareeRgb : hud.side === "nexa" ? nexaRgb : focusRgb ?? coreRgb;
        ctx.fillStyle = `rgba(${col}, ${isLight ? 0.22 : 0.2})`;
        ctx.fillText(hud.label, hx, hy);
      }
      ctx.textAlign = "start";

      // 6. Expanding pointer-click ripples
      for (const r of ripples) {
        const age = Math.max(0, Math.min(1, (now - r.born) / 1800));
        const radius = age * Math.max(w, h) * 0.55;
        if (radius <= 0.5 || age >= 1) continue;
        const alpha = (1 - age) * (isLight ? 0.2 : 0.24);
        const col = r.x < 0.5 ? shareeRgb : nexaRgb;
        ctx.strokeStyle = `rgba(${col}, ${alpha})`;
        ctx.lineWidth = Math.max(1, 1.3 * dpr);
        ctx.beginPath();
        ctx.arc(r.x * w, r.y * h, radius, 0, Math.PI * 2);
        ctx.stroke();
      }
    };

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (document.visibilityState !== "visible") return;
      if (now - prev < 32) return;
      prev = now;
      draw(now);
    };

    if (motion === "off") {
      draw(performance.now());
    } else {
      raf = requestAnimationFrame(frame);
    }

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
    };
  }, [motion, reduced]);

  return <canvas ref={ref} className="stage-backdrop" aria-hidden="true" />;
}
