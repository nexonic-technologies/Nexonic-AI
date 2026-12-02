import { useEffect } from "react";
import type { MotionLevel } from "@nexonic/design-system";

/** Surfaces that tilt in 3D toward the cursor and carry a spotlight. */
export const TILT_SELECTOR = ".panel, .card, .tile, .stat, .palette-opt, .sys-card";
/** Primary controls that lean magnetically toward the cursor. */
export const MAGNET_SELECTOR = ".session-btn, .primary-btn, .mic, .icon-btn, .agents-chip, [data-magnet]";
/** Controls that answer a press with an ink ripple. */
const RIPPLE_SELECTOR = "button:not(:disabled), [role='button'], .nav, .mode";

const MAX_TILT = { off: 0, minimal: 0, balanced: 5, cinematic: 8 } as const;
const MAX_PULL = { off: 0, minimal: 0, balanced: 4, cinematic: 7 } as const;

/** Clamped tilt in degrees for a pointer at (x, y) inside a w×h box. */
export function tiltFor(x: number, y: number, w: number, h: number, max: number): { rx: number; ry: number } {
  if (w <= 0 || h <= 0 || max <= 0) return { rx: 0, ry: 0 };
  const nx = Math.max(-1, Math.min(1, (x / w) * 2 - 1));
  const ny = Math.max(-1, Math.min(1, (y / h) * 2 - 1));
  return { rx: +(-ny * max).toFixed(2), ry: +(nx * max).toFixed(2) };
}

/**
 * One delegated pointer engine for the whole window (no per-component
 * listeners, one rAF per frame):
 *  - --cx/--cy (px) on .app for the cursor aurora,
 *  - --rx/--ry tilt and --mx/--my light on the hovered surface,
 *  - --tx/--ty pull on the hovered magnetic control,
 *  - an ink ripple on press.
 * Scales with the user's motion level and turns itself off for
 * "off", "minimal" and the system's reduced-motion setting.
 */
export function useInteractions(level: MotionLevel, reduced: boolean): void {
  useEffect(() => {
    const lvl: MotionLevel = reduced ? "off" : level;
    if (lvl === "off") return;
    const root = document.querySelector<HTMLElement>(".app");
    const rich = lvl === "balanced" || lvl === "cinematic";
    let raf = 0;
    let ev: PointerEvent | null = null;
    let tilted: HTMLElement | null = null;
    let pulled: HTMLElement | null = null;

    const release = (el: HTMLElement | null, props: string[]) => {
      if (!el) return;
      for (const p of props) el.style.removeProperty(p);
      el.removeAttribute("data-hot");
    };

    const apply = () => {
      raf = 0;
      if (!ev) return;
      const { clientX: x, clientY: y } = ev;
      root?.style.setProperty("--cx", `${x}px`);
      root?.style.setProperty("--cy", `${y}px`);
      const target = ev.target as Element | null;

      const surf = rich ? target?.closest?.<HTMLElement>(TILT_SELECTOR) ?? null : null;
      if (surf !== tilted) { release(tilted, ["--rx", "--ry"]); tilted = surf; }
      if (surf) {
        const r = surf.getBoundingClientRect();
        // Large surfaces tilt less so text stays readable.
        const scale = Math.min(1, 420 / Math.max(r.width, r.height));
        const { rx, ry } = tiltFor(x - r.left, y - r.top, r.width, r.height, MAX_TILT[lvl] * scale);
        surf.style.setProperty("--rx", `${rx}deg`);
        surf.style.setProperty("--ry", `${ry}deg`);
        surf.style.setProperty("--mx", `${x - r.left}px`);
        surf.style.setProperty("--my", `${y - r.top}px`);
        surf.setAttribute("data-hot", "");
      }

      const mag = rich ? target?.closest?.<HTMLElement>(MAGNET_SELECTOR) ?? null : null;
      if (mag !== pulled) { release(pulled, ["--tx", "--ty"]); pulled = mag; }
      if (mag) {
        const r = mag.getBoundingClientRect();
        const pull = MAX_PULL[lvl];
        const dx = ((x - r.left) / r.width - 0.5) * 2 * pull;
        const dy = ((y - r.top) / r.height - 0.5) * 2 * pull;
        mag.style.setProperty("--tx", `${dx.toFixed(1)}px`);
        mag.style.setProperty("--ty", `${dy.toFixed(1)}px`);
        mag.setAttribute("data-hot", "");
      }
    };

    const onMove = (e: PointerEvent) => { ev = e; if (!raf) raf = requestAnimationFrame(apply); };
    const onLeave = () => { release(tilted, ["--rx", "--ry"]); release(pulled, ["--tx", "--ty"]); tilted = pulled = null; };

    const onDown = (e: PointerEvent) => {
      if (e.button !== 0) return;
      const el = (e.target as Element | null)?.closest?.<HTMLElement>(RIPPLE_SELECTOR);
      if (!el || el.closest("[data-no-ripple]")) return;
      const r = el.getBoundingClientRect();
      const size = Math.hypot(r.width, r.height) * 2;
      // The holder clips the ink to the control's shape without clipping
      // the control's own badges or glows.
      const holder = document.createElement("span");
      holder.className = "ripple-box";
      holder.setAttribute("aria-hidden", "true");
      const ink = document.createElement("span");
      ink.className = "ripple";
      ink.style.cssText = `width:${size}px;height:${size}px;left:${e.clientX - r.left - size / 2}px;top:${e.clientY - r.top - size / 2}px`;
      holder.appendChild(ink);
      if (getComputedStyle(el).position === "static") el.style.position = "relative";
      el.appendChild(holder);
      const done = () => holder.remove();
      ink.addEventListener("animationend", done, { once: true });
      window.setTimeout(done, 900);
    };

    window.addEventListener("pointermove", onMove, { passive: true });
    document.documentElement.addEventListener("pointerleave", onLeave);
    window.addEventListener("pointerdown", onDown, { passive: true });
    return () => {
      window.removeEventListener("pointermove", onMove);
      document.documentElement.removeEventListener("pointerleave", onLeave);
      window.removeEventListener("pointerdown", onDown);
      cancelAnimationFrame(raf);
      onLeave();
    };
  }, [level, reduced]);
}
