/** Pure state, physics, hit-zone, and activity helpers for Nexo Mascot (M69). */

import { inDesktop, ipc, type MascotPrefs } from "./ipc";

export const DEFAULT_MASCOT_PREFS: MascotPrefs = {
  enabled: true,
  autoOnMinimize: true,
  alwaysOnTop: true,
  screenAccess: "ask",
  cameraGaze: false,
  proactiveTips: true,
  funActivities: true,
  soundFx: true,
  side: "right",
};

const WEB_PREFS_KEY = "nexonic:mascot:prefs";

export function sanitizeMascotPrefs(raw?: Partial<MascotPrefs> | null): MascotPrefs {
  const screenAccess = raw?.screenAccess === "off" || raw?.screenAccess === "read_only" || raw?.screenAccess === "ask"
    ? raw.screenAccess
    : "ask";
  const side = raw?.side === "left" || raw?.side === "right" ? raw.side : "right";
  return {
    enabled: raw?.enabled ?? true,
    autoOnMinimize: raw?.autoOnMinimize ?? true,
    alwaysOnTop: raw?.alwaysOnTop ?? true,
    screenAccess,
    cameraGaze: raw?.cameraGaze ?? false,
    proactiveTips: raw?.proactiveTips ?? true,
    funActivities: raw?.funActivities ?? true,
    soundFx: raw?.soundFx ?? true,
    side,
  };
}

export async function loadMascotPrefs(): Promise<MascotPrefs> {
  if (inDesktop()) {
    const remote = await ipc.mascotPrefsGet().catch(() => null);
    if (remote) return sanitizeMascotPrefs(remote);
  }
  try {
    const raw = localStorage.getItem(WEB_PREFS_KEY);
    if (raw) return sanitizeMascotPrefs(JSON.parse(raw) as Partial<MascotPrefs>);
  } catch { /* ignore storage errors in tests/headless */ }
  return { ...DEFAULT_MASCOT_PREFS };
}

export async function saveMascotPrefs(next: MascotPrefs): Promise<MascotPrefs> {
  const clean = sanitizeMascotPrefs(next);
  try { localStorage.setItem(WEB_PREFS_KEY, JSON.stringify(clean)); } catch { /* ignore */ }
  if (inDesktop()) {
    const remote = await ipc.mascotPrefsSet(clean).catch(() => null);
    if (remote) return sanitizeMascotPrefs(remote);
  }
  try { window.dispatchEvent(new CustomEvent("nexo-mascot-prefs", { detail: clean })); } catch { /* ignore */ }
  return clean;
}

export type MascotFace = "normal" | "happy" | "thinking" | "speaking" | "listening" | "sleep" | "wink" | "love" | "shy" | "dizzy";
export type MascotZone = "antenna" | "visor" | "head" | "chest" | "armL" | "armR" | "feet";
export type MascotActivity = "idle" | "cookie" | "bubbles" | "dance" | "ride" | "wave" | "sulk";

export const HIT_ZONE_REACTIONS: Record<MascotZone, { label: string; face: MascotFace; freq: number }> = {
  antenna: { label: "BOING!", face: "wink", freq: 680 },
  visor: { label: "POKE!", face: "dizzy", freq: 520 },
  head: { label: "BOOP!", face: "happy", freq: 590 },
  chest: { label: "HEHE!", face: "love", freq: 620 },
  armL: { label: "HIGH FIVE!", face: "happy", freq: 720 },
  armR: { label: "HIGH FIVE!", face: "happy", freq: 740 },
  feet: { label: "HOP!", face: "wink", freq: 480 },
};

/** Computes clamped eye translation (px) and head tilt (deg) toward target point. */
export function computeGaze(dx: number, dy: number): { ex: number; ey: number; tilt: number } {
  const dist = Math.hypot(dx, dy) || 1;
  const k = Math.min(1, dist / 260);
  const ex = Math.max(-6, Math.min(6, (dx / dist) * 6 * k));
  const ey = Math.max(-4.5, Math.min(4.5, (dy / dist) * 4.5 * k));
  const tilt = Math.max(-6, Math.min(6, dx / 48));
  return {
    ex: Number(ex.toFixed(2)),
    ey: Number(ey.toFixed(2)),
    tilt: Number(tilt.toFixed(2)),
  };
}

export const MASCOT_TIPS = [
  "Click any part of me or tap Fun to test my moves — or ask me anything!",
  "Need help on your active screen? Switch Screen Access in Privacy or click Ask Nexo.",
  "Every rule you set in Custom Rules applies right here too.",
  "Minimize Nexonic AI anytime and I'll stay right on your desktop corner.",
  "Why did the developer go broke? He used up all his cache.",
  "Fun fact: Your encrypted memories stay on this device — zero external servers.",
];

export function timeGreeting(name = "Nexo", hour = new Date().getHours()): string {
  const hi = hour < 5
    ? "Working late?"
    : hour < 12
      ? "Good morning!"
      : hour < 17
        ? "Good afternoon!"
        : "Good evening!";
  return `${hi} I'm ${name} — minimized or active, right here beside your work.`;
}
