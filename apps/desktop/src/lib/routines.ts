/** Reminders and routines (Activity Center): kept encrypted on this Mac. In
 *  the Mac app they are checked by the app itself (background.rs), also with
 *  the window closed, and arrive here as events; the browser preview checks
 *  them here. A reminder is said by Sharee (or shown, without
 *  a voice); a routine asks Sharee something at its time, e.g. "plan my day". */

import { useCallback, useEffect, useRef, useState } from "react";
import { inDesktop, ipc } from "./ipc";

export type Repeat = "once" | "daily" | "weekdays" | "weekly";

export interface Routine {
  id: string;
  /** "remind": say the text; "ask": send the text to Sharee as a message. */
  kind: "remind" | "ask";
  text: string;
  /** Local time, "HH:MM". */
  time: string;
  repeat: Repeat;
  /** The day for "once", and the weekday (0 = Sunday) for "weekly". */
  date?: string;
  weekday?: number;
  enabled: boolean;
  /** The last local day (YYYY-MM-DD) it ran or was missed. */
  lastRun?: string;
  /** When true on "ask" routines, Sharee asks for quick approval before running. */
  requireApproval?: boolean;
}

export const KEY = "routines";
/** A routine more than this late (app was closed) is marked missed, not run. */
export const LATE_MS = 60 * 60 * 1000;

export const dayKey = (d: Date) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

/** When `r` is due on the day of `now` (or null if not that day). */
export function dueAt(r: Routine, now: Date): Date | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(r.time);
  if (!m) return null;
  const at = new Date(now);
  at.setHours(Number(m[1]), Number(m[2]), 0, 0);
  const wd = now.getDay();
  switch (r.repeat) {
    case "once": if (r.date !== dayKey(now)) return null; break;
    case "weekdays": if (wd === 0 || wd === 6) return null; break;
    case "weekly": if (r.weekday !== wd) return null; break;
    default: break;
  }
  return at;
}

/** What to do now: routines to run, and routines that were missed. */
export function check(list: Routine[], now: Date): { run: Routine[]; missed: Routine[] } {
  const run: Routine[] = [];
  const missed: Routine[] = [];
  const today = dayKey(now);
  for (const r of list) {
    if (!r.enabled || r.lastRun === today) continue;
    const at = dueAt(r, now);
    if (!at || now < at) continue;
    (now.getTime() - at.getTime() > LATE_MS ? missed : run).push(r);
  }
  return { run, missed };
}

/** After a run or a miss: remember the day; a one-time routine switches off. */
export const settled = (r: Routine, now: Date): Routine =>
  ({ ...r, lastRun: dayKey(now), enabled: r.repeat === "once" ? false : r.enabled });

export function describe(r: Routine): string {
  const days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  const when = r.repeat === "once" ? (r.date ?? "") : r.repeat === "daily" ? "Every day" : r.repeat === "weekdays" ? "Weekdays" : `Every ${days[r.weekday ?? 1]}`;
  return `${when} · ${r.time}`;
}

/** The saved list (encrypted key-value store on the Mac; memory only in the browser preview). */
export function useRoutines() {
  const [list, setList] = useState<Routine[] | null>(null);
  useEffect(() => {
    if (!inDesktop()) { setList([]); return; }
    void ipc.kvGet(KEY).then((raw) => {
      try { setList(raw ? (JSON.parse(raw) as Routine[]) : []); } catch { setList([]); }
    }).catch(() => setList([]));
  }, []);
  const ref = useRef(list);
  ref.current = list;
  const save = useCallback((next: Routine[]) => {
    ref.current = next;
    setList(next);
    if (inDesktop()) void ipc.kvSet(KEY, JSON.stringify(next));
  }, []);
  const update = useCallback((fn: (l: Routine[]) => Routine[]) => save(fn(ref.current ?? [])), [save]);
  /** Reads the list again (the app marks what ran). */
  const reload = useCallback(() => {
    if (!inDesktop()) return;
    void ipc.kvGet(KEY).then((raw) => {
      try { const l = raw ? (JSON.parse(raw) as Routine[]) : []; ref.current = l; setList(l); } catch { /* keep the list */ }
    });
  }, []);
  return { list, update, reload };
}

/** In the Mac app: due and missed routines come from the app as events; a
 *  routine that cannot run yet (Sharee is busy) is tried again shortly.
 *  In the browser preview: checks here every 20 s. */
export function useRoutineEvents(
  list: Routine[] | null,
  update: (fn: (l: Routine[]) => Routine[]) => void,
  reload: () => void,
  fire: (r: Routine) => boolean,
  onMissed: (r: Routine) => void,
) {
  const cb = useRef({ fire, onMissed, reload });
  cb.current = { fire, onMissed, reload };
  const desktop = inDesktop();
  useEffect(() => {
    if (!desktop) return;
    const waiting: Routine[] = [];
    const retry = window.setInterval(() => {
      for (let i = waiting.length - 1; i >= 0; i--) if (cb.current.fire(waiting[i]!)) waiting.splice(i, 1);
    }, 15_000);
    let stop: (() => void)[] = [];
    let gone = false;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const subs = await Promise.all([
        listen<Routine>("routine-due", (e) => { if (!cb.current.fire(e.payload)) waiting.push(e.payload); }),
        listen<Routine>("routine-missed", (e) => cb.current.onMissed(e.payload)),
        listen("routines-changed", () => cb.current.reload()),
      ]);
      if (gone) subs.forEach((u) => u()); else stop = subs;
    });
    return () => { gone = true; window.clearInterval(retry); stop.forEach((u) => u()); };
  }, [desktop]);
  useScheduler(desktop ? null : list, update, fire, onMissed);
}

/** Checks every 20 s while the page runs, and calls `fire` for each due routine. */
export function useScheduler(
  list: Routine[] | null,
  update: (fn: (l: Routine[]) => Routine[]) => void,
  fire: (r: Routine) => boolean,
  onMissed: (r: Routine) => void,
) {
  const cb = useRef({ fire, onMissed });
  cb.current = { fire, onMissed };
  useEffect(() => {
    if (!list) return;
    const tick = () => {
      const now = new Date();
      const { run, missed } = check(list, now);
      if (!run.length && !missed.length) return;
      // A routine that could not run now (e.g. Sharee is busy) is tried again next tick.
      const done = new Set<string>();
      for (const r of run) if (cb.current.fire(r)) done.add(r.id);
      for (const r of missed) { cb.current.onMissed(r); done.add(r.id); }
      if (done.size) update((l) => l.map((r) => (done.has(r.id) ? settled(r, now) : r)));
    };
    tick();
    const t = window.setInterval(tick, 20_000);
    return () => window.clearInterval(t);
  }, [list, update]);
}
