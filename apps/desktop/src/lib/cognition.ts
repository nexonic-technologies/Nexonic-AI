import { useEffect, useRef, useState } from "react";
import { inDesktop, ipc, type CognitionPulse } from "./ipc";
import type { CognitiveNodeId } from "./telemetry";

/** Same order as the backend's FACULTIES. */
export const FACULTY_ORDER: CognitiveNodeId[] = ["Perception", "Reasoning", "Planning", "Action", "Memory", "Learning"];

export interface FacultyLive {
  /** Lifetime pulses. */
  count: number;
  /** The newest real pulse on this faculty, if any this session. */
  last: CognitionPulse | null;
}

export interface Cognition {
  faculties: Record<CognitiveNodeId, FacultyLive>;
  /** Newest first, this session. */
  recent: CognitionPulse[];
  coreMemories: number;
  /** Bumps on every real pulse: a packet to run down that faculty's line. */
  feed: { id: CognitiveNodeId; at: number; label: string } | null;
}

function empty(): Record<CognitiveNodeId, FacultyLive> {
  const out = {} as Record<CognitiveNodeId, FacultyLive>;
  for (const f of FACULTY_ORDER) out[f] = { count: 0, last: null };
  return out;
}

export function isFaculty(id: string): id is CognitiveNodeId {
  return (FACULTY_ORDER as string[]).includes(id);
}

/** Apply one pulse to the state (pure, for tests). */
export function applyPulse(c: Omit<Cognition, "feed">, p: CognitionPulse): Omit<Cognition, "feed"> {
  if (!isFaculty(p.faculty)) return c;
  const f = c.faculties[p.faculty];
  return {
    faculties: { ...c.faculties, [p.faculty]: { count: f.count + 1, last: p } },
    recent: [p, ...c.recent].slice(0, 40),
    coreMemories: c.coreMemories + (p.stored && p.faculty !== "Memory" ? 1 : 0),
  };
}

/** 0–1: how full the core feels, from the real number of memories (log scale). */
export function coreMass(memories: number): number {
  return Math.min(1, Math.log10(1 + Math.max(0, memories)) / 3.3);
}

/** Seconds since a pulse (backend `at` is in seconds). */
export function ageSecs(p: CognitionPulse | null, nowMs = Date.now()): number {
  return p ? Math.max(0, nowMs / 1000 - p.at) : Infinity;
}

/**
 * Live view of the six faculties. Every value comes from real work reported by
 * the app (`cognition` events); nothing here is simulated. In the browser
 * preview there is no backend, so everything stays at zero.
 */
export function useCognition(): Cognition {
  const [state, setState] = useState<Omit<Cognition, "feed">>({ faculties: empty(), recent: [], coreMemories: 0 });
  const [feed, setFeed] = useState<Cognition["feed"]>(null);
  const seq = useRef(0);
  useEffect(() => {
    if (!inDesktop()) return;
    let off: (() => void) | undefined;
    let alive = true;
    void ipc.cognitionState().then((s) => {
      if (!s || !alive) return;
      const faculties = empty();
      FACULTY_ORDER.forEach((f, i) => {
        faculties[f] = { count: s.counts[i] ?? 0, last: s.recent.find((p) => p.faculty === f) ?? null };
      });
      setState({ faculties, recent: s.recent, coreMemories: s.coreMemories });
    }).catch(() => undefined);
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<CognitionPulse>("cognition", (e) => {
        const p = e.payload;
        if (!isFaculty(p.faculty)) return;
        setState((c) => applyPulse(c, p));
        // a memory write or new lesson: read the real size of the core again
        if (p.faculty === "Memory" || p.faculty === "Learning") {
          void ipc.cognitionState().then((s) => s && alive && setState((c) => ({ ...c, coreMemories: s.coreMemories }))).catch(() => undefined);
        }
        seq.current += 1;
        setFeed({ id: p.faculty, at: performance.now() + seq.current * 1e-3, label: p.label });
      }).then((u) => { if (alive) off = u; else u(); }),
    ).catch(() => undefined);
    return () => { alive = false; off?.(); };
  }, []);
  return { ...state, feed };
}
