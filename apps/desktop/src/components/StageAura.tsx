import { useEffect, useRef } from "react";
import { levels } from "../lib/levels";

/**
 * A living colour field behind Core. It reacts to real sound only: cyan-emerald
 * light swells from Core as it speaks, violet rises from the message bar while
 * you talk, and every loud syllable sends a soft ring across the stage. When
 * nobody speaks it only drifts slowly and leans toward the cursor; it never
 * pretends to talk.
 */
type Ring = { x: number; y: number; born: number; rgb: string; strength: number };

const CORE_LIGHT = ["0, 222, 198", "40, 170, 255", "255, 181, 104"];
const CORE_LIGHT_ON_WHITE = ["14, 165, 233", "79, 70, 229", "249, 115, 22"];
const USER = ["150, 110, 255", "200, 90, 255"];
const USER_ON_WHITE = ["124, 58, 237", "219, 39, 119"];

export function StageAura({ reduced }: { reduced: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const smooth = { core: 0, user: 0 };
    const last = { core: 0, user: 0 };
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
      for (const k of ["core", "user"] as const) {
        const target = levels[k];
        smooth[k] += (target - smooth[k]) * (target > smooth[k] ? 0.35 : 0.05);
      }
      pointer.x += (pointer.tx - pointer.x) * 0.04;
      pointer.y += (pointer.ty - pointer.y) * 0.04;
      const lx = (pointer.x - 0.5) * 0.06 * w;
      const ly = (pointer.y - 0.5) * 0.05 * h;
      const m = Math.max(w, h);

      const isLight = (canvas.closest<HTMLElement>("[data-theme]") ?? document.documentElement).dataset.theme === "light";
      const corePalette = isLight ? CORE_LIGHT_ON_WHITE : CORE_LIGHT;
      const userPalette = isLight ? USER_ON_WHITE : USER;
      const alphaScale = isLight ? 1.45 : 1;

      ctx.globalCompositeOperation = "source-over";
      ctx.clearRect(0, 0, w, h);
      ctx.globalCompositeOperation = isLight ? "source-over" : "lighter";

      // Ambient: Core's luminous nebula centred on the stage.
      const c = smooth.core;
      const u = smooth.user;
      const coreX = w * 0.5 + lx * 0.6;
      const coreY = h * 0.44 + ly * 0.6;
      corePalette.forEach((rgb, i) => {
        const a = t * (0.07 + i * 0.03) + i * 2.1;
        const x = coreX + w * 0.08 * Math.sin(a);
        const y = coreY + h * 0.08 * Math.cos(a * 1.3);
        blob(x, y, m * (0.24 + 0.05 * i + c * (0.28 - i * 0.04)), rgb, (0.045 + c * (0.4 - i * 0.08)) * alphaScale);
      });
      blob(coreX, coreY, m * (0.16 + 0.14 * Math.max(c, u)), isLight ? "99, 102, 241" : "130, 90, 255", (0.035 + 0.18 * Math.max(c, u)) * alphaScale);
      userPalette.forEach((rgb, i) => {
        const a = t * 0.11 + i * 3;
        blob(w * (0.5 + 0.18 * Math.sin(a)) + lx, h * (1.02 - u * 0.25), m * (0.16 + u * 0.3), rgb, u * (0.34 - i * 0.12) * alphaScale);
      });

      // A ring for every loud syllable.
      if (!reduced) {
        const spawn = (k: "core" | "user", x: number, y: number, rgb: string) => {
          const v = levels[k];
          if (v > 0.38 && v - last[k] > 0.12 && rings.length < 24) rings.push({ x, y, born: now, rgb, strength: v });
          last[k] = v;
        };
        spawn("core", w * 0.5, h * 0.44, CORE_LIGHT[0]!);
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
    let gone = false;
    let timer = 0;
    if (reduced) {
      // One still frame, redrawn only when they speak.
      const still = () => {
        if (gone) return;
        draw(performance.now());
        raf = requestAnimationFrame(() => {
          if (!gone) timer = window.setTimeout(still, 250);
        });
      };
      still();
    } else {
      raf = requestAnimationFrame(frame);
    }
    return () => {
      gone = true;
      cancelAnimationFrame(raf);
      window.clearTimeout(timer);
      ro.disconnect();
      window.removeEventListener("pointermove", onMove);
    };
  }, [reduced]);
  return <canvas ref={ref} className="stage-aura" aria-hidden="true" />;
}
