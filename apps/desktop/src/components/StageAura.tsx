import { useEffect, useRef } from "react";
import { levels } from "../lib/levels";

/**
 * A living colour field behind Sharee, the core and Nexa. It reacts to real
 * sound only: cyan light swells from Sharee's side as he speaks, amber from
 * Nexa's, violet rises from the message bar while you talk, and every loud
 * syllable sends a soft ring across the stage. When nobody speaks it only
 * drifts slowly and leans toward the cursor; it never pretends to talk.
 */
type Ring = { x: number; y: number; born: number; rgb: string; strength: number };

const SHAREE = ["0, 222, 198", "40, 170, 255", "0, 255, 170"];
const NEXA = ["255, 181, 104", "255, 110, 140", "255, 210, 90"];
const USER = ["150, 110, 255", "200, 90, 255"];

export function StageAura({ reduced }: { reduced: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const smooth = { sharee: 0, nexa: 0, user: 0 };
    const last = { sharee: 0, nexa: 0, user: 0 };
    const rings: Ring[] = [];
    const pointer = { x: 0.5, y: 0.45, tx: 0.5, ty: 0.45 };
    let raf = 0;
    let prev = 0;
    let w = 0;
    let h = 0;

    const fit = () => {
      const r = canvas.getBoundingClientRect();
      // Half resolution: the field is soft by nature, and this keeps it cheap.
      const s = Math.min(window.devicePixelRatio || 1, 2) * 0.5;
      w = Math.max(1, Math.round(r.width * s));
      h = Math.max(1, Math.round(r.height * s));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
    };
    const ro = new ResizeObserver(fit);
    ro.observe(canvas);
    fit();

    const onMove = (e: PointerEvent) => {
      const r = canvas.getBoundingClientRect();
      pointer.tx = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
      pointer.ty = Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
    };
    window.addEventListener("pointermove", onMove, { passive: true });

    const blob = (x: number, y: number, radius: number, rgb: string, alpha: number) => {
      if (alpha <= 0.002 || radius <= 1) return;
      const g = ctx.createRadialGradient(x, y, 0, x, y, radius);
      g.addColorStop(0, `rgba(${rgb}, ${alpha})`);
      g.addColorStop(0.45, `rgba(${rgb}, ${alpha * 0.45})`);
      g.addColorStop(1, `rgba(${rgb}, 0)`);
      ctx.fillStyle = g;
      ctx.fillRect(x - radius, y - radius, radius * 2, radius * 2);
    };

    const draw = (now: number) => {
      const t = now / 1000;
      // Attack fast, release slowly: the light follows the voice, then settles.
      for (const k of ["sharee", "nexa", "user"] as const) {
        const target = levels[k];
        smooth[k] += (target - smooth[k]) * (target > smooth[k] ? 0.35 : 0.05);
      }
      pointer.x += (pointer.tx - pointer.x) * 0.04;
      pointer.y += (pointer.ty - pointer.y) * 0.04;
      const lx = (pointer.x - 0.5) * 0.06 * w;
      const ly = (pointer.y - 0.5) * 0.05 * h;
      const m = Math.max(w, h);

      ctx.globalCompositeOperation = "source-over";
      ctx.clearRect(0, 0, w, h);
      ctx.globalCompositeOperation = "lighter";

      // Ambient: two slow, faint colour clouds that are always there.
      const s = smooth.sharee;
      const n = smooth.nexa;
      const u = smooth.user;
      SHAREE.forEach((rgb, i) => {
        const a = t * (0.07 + i * 0.03) + i * 2.1;
        const x = w * (0.17 + 0.07 * Math.sin(a)) + lx;
        const y = h * (0.42 + 0.12 * Math.cos(a * 1.3)) + ly;
        blob(x, y, m * (0.22 + 0.05 * i + s * (0.26 - i * 0.04)), rgb, 0.05 + s * (0.42 - i * 0.09));
      });
      NEXA.forEach((rgb, i) => {
        const a = t * (0.06 + i * 0.035) + i * 1.7 + 1;
        const x = w * (0.83 + 0.07 * Math.cos(a)) + lx;
        const y = h * (0.42 + 0.12 * Math.sin(a * 1.2)) + ly;
        blob(x, y, m * (0.22 + 0.05 * i + n * (0.26 - i * 0.04)), rgb, 0.05 + n * (0.42 - i * 0.09));
      });
      // The core glows in both colours while they speak, violet while you talk.
      const coreX = w * 0.5 + lx * 0.6;
      const coreY = h * 0.44 + ly * 0.6;
      blob(coreX, coreY, m * (0.16 + 0.12 * Math.max(s, n, u)), "130, 90, 255", 0.035 + 0.16 * Math.max(s, n, u));
      USER.forEach((rgb, i) => {
        const a = t * 0.11 + i * 3;
        blob(w * (0.5 + 0.18 * Math.sin(a)) + lx, h * (1.02 - u * 0.25), m * (0.16 + u * 0.3), rgb, u * (0.34 - i * 0.12));
      });

      // A ring for every loud syllable.
      if (!reduced) {
        const spawn = (k: "sharee" | "nexa" | "user", x: number, y: number, rgb: string) => {
          const v = levels[k];
          if (v > 0.38 && v - last[k] > 0.12 && rings.length < 24) rings.push({ x, y, born: now, rgb, strength: v });
          last[k] = v;
        };
        spawn("sharee", w * 0.17, h * 0.42, SHAREE[0]!);
        spawn("nexa", w * 0.83, h * 0.42, NEXA[0]!);
        spawn("user", w * 0.5, h * 0.98, USER[0]!);
        ctx.lineWidth = Math.max(1, w / 520);
        for (let i = rings.length - 1; i >= 0; i--) {
          const r = rings[i]!;
          const age = (now - r.born) / 1600;
          if (age >= 1) { rings.splice(i, 1); continue; }
          ctx.strokeStyle = `rgba(${r.rgb}, ${(1 - age) * 0.32 * r.strength})`;
          ctx.beginPath();
          ctx.arc(r.x + lx, r.y + ly, m * (0.04 + age * 0.42), 0, Math.PI * 2);
          ctx.stroke();
        }
      }
      ctx.globalCompositeOperation = "source-over";
    };

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (document.visibilityState !== "visible") return;
      if (now - prev < 32) return; // ~30 fps is plenty for light
      prev = now;
      draw(now);
    };
    if (reduced) {
      // One still frame, redrawn only when they speak.
      const still = () => { draw(performance.now()); raf = requestAnimationFrame(() => window.setTimeout(still, 250)); };
      still();
    } else {
      raf = requestAnimationFrame(frame);
    }
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      window.removeEventListener("pointermove", onMove);
    };
  }, [reduced]);
  return <canvas ref={ref} className="stage-aura" aria-hidden="true" />;
}
