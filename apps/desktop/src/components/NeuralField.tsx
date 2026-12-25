import { drawNow, elsewhere } from "../lib/pace";
import { useEffect, useRef } from "react";
import type { MotionLevel } from "@nexonic/design-system";

/** Node count per 100k px² of canvas, by motion level. */
const DENSITY: Record<MotionLevel, number> = { off: 0.9, minimal: 1.4, balanced: 2.1, cinematic: 2.8 };
const LINK = 132; // px: max distance for a synapse link
const REACH = 190; // px: cursor influence radius

type P = { x: number; y: number; vx: number; vy: number; z: number; e: number };
type Wave = { x: number; y: number; r: number; a: number };
/** A signal travelling along a synapse from node a to node b (t: 0→1). */
type Signal = { a: P; b: P; t: number; v: number };

function rgbVar(name: string, fallback: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v || fallback;
}

/**
 * Interactive synapse field behind every page: nodes drift on a slow
 * current, link to neighbours, light up and lean toward the cursor, and
 * a click sends a pulse wave through the network. A page change (`pulse`
 * prop) fires one wave from the centre. Colours follow the accent
 * palette; density follows the motion level; nothing animates when
 * motion is off or Reduce Motion is on (a single still frame is drawn).
 */
export function NeuralField({ motion, reduced, pulse }: { motion: MotionLevel; reduced: boolean; pulse: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const waves = useRef<Wave[]>([]);
  const size = useRef({ w: 0, h: 0 });

  // A page change sends one wave out from the centre.
  useEffect(() => {
    const { w, h } = size.current;
    if (w && !reduced && motion !== "off") waves.current.push({ x: w / 2, y: h * 0.42, r: 0, a: 1 });
  }, [pulse, motion, reduced]);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const still = reduced || motion === "off";
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    let pts: P[] = [];
    let core = rgbVar("--core-rgb", "0 222 198");
    let glow = rgbVar("--core-glow-rgb", "255 181 104");
    let light = document.documentElement.dataset.theme === "light";
    const mouse = { x: -9999, y: -9999, on: false };
    let raf = 0;
    let last = performance.now();
    let signals: Signal[] = [];
    let spawnClock = 0;
    const ambientEvery = motion === "cinematic" ? 700 : motion === "balanced" ? 1400 : 3200;

    /** Fire a signal from `from` (or a random node) to a linked neighbour. */
    const fire = (from?: P) => {
      if (!pts.length || signals.length > 24) return;
      const a = from ?? pts[(Math.random() * pts.length) | 0];
      if (!a) return;
      const near = pts.filter((b) => b !== a && Math.hypot(a.x - b.x, a.y - b.y) < LINK);
      if (!near.length) return;
      const b = near[(Math.random() * near.length) | 0];
      if (!b) return;
      signals.push({ a, b, t: 0, v: 0.0009 + Math.random() * 0.0008 });
    };

    const seed = () => {
      const r = canvas.getBoundingClientRect();
      size.current = { w: r.width, h: r.height };
      canvas.width = Math.round(r.width * dpr);
      canvas.height = Math.round(r.height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const n = Math.round((r.width * r.height) / 100000 * DENSITY[motion]);
      pts = Array.from({ length: Math.min(n, 160) }, () => ({
        x: Math.random() * r.width,
        y: Math.random() * r.height,
        vx: (Math.random() - 0.5) * 0.12,
        vy: (Math.random() - 0.5) * 0.12,
        z: 0.35 + Math.random() * 0.65,
        e: 0,
      }));
    };

    const draw = (dt: number) => {
      const { w, h } = size.current;
      ctx.clearRect(0, 0, w, h);
      const k = light ? 0.55 : 1;
      // Waves.
      for (const wv of waves.current) {
        wv.r = Math.max(0, wv.r + Math.max(0, dt) * 0.55);
        wv.a = Math.max(0, 1 - wv.r / Math.max(1, w, h));
        ctx.beginPath();
        ctx.arc(wv.x, wv.y, Math.max(0.1, wv.r), 0, Math.PI * 2);
        ctx.strokeStyle = `rgb(${core} / ${0.18 * wv.a * k})`;
        ctx.lineWidth = 1.2;
        ctx.stroke();
      }
      waves.current = waves.current.filter((wv) => wv.a > 0.02);
      // Signals: brand-orange sparks travelling along links.
      if (!still) {
        spawnClock += dt;
        const lit = mouse.on ? pts.filter((p) => p.e > 0.45) : [];
        const every = lit.length ? 160 : ambientEvery;
        if (spawnClock > every) { spawnClock = 0; fire(lit.length ? lit[(Math.random() * lit.length) | 0] : undefined); }
        for (const sg of signals) {
          sg.t += sg.v * dt;
          if (sg.t >= 1) { sg.b.e = Math.min(1, sg.b.e + 0.55); if (Math.random() < 0.45) fire(sg.b); }
        }
        signals = signals.filter((sg) => sg.t < 1 && Math.hypot(sg.a.x - sg.b.x, sg.a.y - sg.b.y) < LINK * 1.2);
      }
      for (const sg of signals) {
        const x = sg.a.x + (sg.b.x - sg.a.x) * sg.t, y = sg.a.y + (sg.b.y - sg.a.y) * sg.t;
        const tx = sg.a.x + (sg.b.x - sg.a.x) * Math.max(0, sg.t - 0.18), ty = sg.a.y + (sg.b.y - sg.a.y) * Math.max(0, sg.t - 0.18);
        const g = ctx.createLinearGradient(tx, ty, x, y);
        g.addColorStop(0, `rgb(${glow} / 0)`); g.addColorStop(1, `rgb(${glow} / ${0.85 * k})`);
        ctx.strokeStyle = g; ctx.lineWidth = 1.6;
        ctx.beginPath(); ctx.moveTo(tx, ty); ctx.lineTo(x, y); ctx.stroke();
        ctx.beginPath(); ctx.arc(x, y, 2, 0, Math.PI * 2); ctx.fillStyle = `rgb(${glow} / ${0.95 * k})`; ctx.fill();
        ctx.beginPath(); ctx.arc(x, y, 7, 0, Math.PI * 2); ctx.fillStyle = `rgb(${glow} / ${0.12 * k})`; ctx.fill();
      }
      // Nodes.
      for (const p of pts) {
        if (!still) {
          p.x += p.vx * dt * p.z;
          p.y += p.vy * dt * p.z;
          if (p.x < -20) p.x = w + 20; else if (p.x > w + 20) p.x = -20;
          if (p.y < -20) p.y = h + 20; else if (p.y > h + 20) p.y = -20;
        }
        let target = 0;
        if (mouse.on) {
          const d = Math.hypot(p.x - mouse.x, p.y - mouse.y);
          if (d < REACH) {
            target = 1 - d / REACH;
            if (!still) { p.x += (mouse.x - p.x) * 0.0016 * dt * target; p.y += (mouse.y - p.y) * 0.0016 * dt * target; }
          }
        }
        for (const wv of waves.current) {
          const d = Math.abs(Math.hypot(p.x - wv.x, p.y - wv.y) - wv.r);
          if (d < 26) target = Math.max(target, (1 - d / 26) * wv.a);
        }
        p.e += (target - p.e) * Math.min(1, dt * 0.012);
      }
      // Links.
      ctx.lineWidth = 0.8;
      for (let i = 0; i < pts.length; i++) {
        const a = pts[i]!;
        for (let j = i + 1; j < pts.length; j++) {
          const b = pts[j]!;
          const dx = a.x - b.x, dy = a.y - b.y;
          if (Math.abs(dx) > LINK || Math.abs(dy) > LINK) continue;
          const d = Math.hypot(dx, dy);
          if (d > LINK) continue;
          const e = Math.max(a.e, b.e);
          const alpha = (1 - d / LINK) * (0.13 + e * 0.42) * Math.min(a.z, b.z) * k;
          ctx.strokeStyle = e > 0.15 ? `rgb(${core} / ${alpha})` : `rgb(150 160 210 / ${alpha})`;
          ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke();
        }
      }
      for (const p of pts) {
        const r = 0.8 + p.z * 1.2 + p.e * 2.2;
        ctx.beginPath(); ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
        ctx.fillStyle = p.e > 0.15 ? `rgb(${p.e > 0.6 ? glow : core} / ${(0.35 + p.e * 0.6) * k})` : `rgb(170 178 220 / ${0.42 * p.z * k})`;
        ctx.fill();
        if (p.e > 0.4) {
          ctx.beginPath(); ctx.arc(p.x, p.y, r * 4, 0, Math.PI * 2);
          ctx.fillStyle = `rgb(${core} / ${0.06 * p.e * k})`;
          ctx.fill();
        }
      }
    };

    const loop = (t: number) => {
      if (!drawNow(t, elsewhere())) { raf = requestAnimationFrame(loop); return; }
      const dt = Math.max(0, Math.min(48, t - last));
      last = t;
      draw(dt);
      raf = requestAnimationFrame(loop);
    };
    const start = () => { if (!raf && !still && !document.hidden) { last = performance.now(); raf = requestAnimationFrame(loop); } };
    const stop = () => { cancelAnimationFrame(raf); raf = 0; };

    const onMove = (e: PointerEvent) => {
      const r = canvas.getBoundingClientRect();
      mouse.x = e.clientX - r.left; mouse.y = e.clientY - r.top;
      mouse.on = mouse.x >= 0 && mouse.y >= 0 && mouse.x <= r.width && mouse.y <= r.height;
      if (still) draw(16);
    };
    const onDown = (e: PointerEvent) => {
      if (still) return;
      const r = canvas.getBoundingClientRect();
      const x = e.clientX - r.left, y = e.clientY - r.top;
      if (x >= 0 && y >= 0 && x <= r.width && y <= r.height) {
        waves.current.push({ x, y, r: 0, a: 1 });
        const close = pts.filter((p) => Math.hypot(p.x - x, p.y - y) < REACH * 0.6);
        for (const p of close.slice(0, 4)) fire(p);
      }
    };
    const onVis = () => (document.hidden ? stop() : start());
    const ro = new ResizeObserver(() => { seed(); draw(16); });
    // Accent or theme changes re-read the palette.
    const mo = new MutationObserver(() => {
      core = rgbVar("--core-rgb", core); glow = rgbVar("--core-glow-rgb", glow);
      light = document.documentElement.dataset.theme === "light";
      if (still) draw(16);
    });

    seed();
    draw(16);
    ro.observe(canvas);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-accent", "style", "class"] });
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });
    document.addEventListener("visibilitychange", onVis);
    start();
    return () => {
      stop(); ro.disconnect(); mo.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, [motion, reduced]);

  return <canvas ref={ref} className="neural-field" aria-hidden="true" />;
}
