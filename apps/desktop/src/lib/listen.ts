/** Talking to Sharee: speech is recognised on this Mac by the
 *  listening helper (Apple's Speech framework, on-device only). Listening runs
 *  only while the user has the microphone on; audio is never kept. */

import { useCallback, useEffect, useRef, useState } from "react";
import { inDesktop, ipc, type ListenEvent, type ListenStatus } from "./ipc";
import { ai } from "./assistant";

export type ListenPhase = "idle" | "starting" | "listening" | "finishing";

/** After this much quiet the phrase is finished (when "send when I stop talking" is on). */
const PAUSE_MS = 1700;
/** Nothing heard this long after starting: stop instead of listening forever. */
const NOTHING_MS = 9000;

/** The language to listen in: the user's choice, else the first preferred macOS
 *  language that can be recognised on this Mac, else English. Null when none. */
export function pickLocale(status: ListenStatus | null, chosen: string | null): string | null {
  const local = (status?.locales ?? []).filter((l) => l.onDevice);
  if (!local.length) return null;
  const norm = (s: string) => s.replace("-", "_").toLowerCase();
  if (chosen && local.some((l) => l.id === chosen)) return chosen;
  for (const pref of status?.preferred ?? []) {
    const exact = local.find((l) => norm(l.id) === norm(pref));
    if (exact) return exact.id;
    const sameLang = local.find((l) => norm(l.id).split("_")[0] === norm(pref).split(/[_-]/)[0]);
    if (sameLang) return sameLang.id;
  }
  return (local.find((l) => l.id === "en_US") ?? local[0])!.id;
}

export function useListening(opts: {
  locale: string | null;
  autoSend: boolean;
  onHeard: (text: string) => void;
  onFinal: (text: string) => void;
  onLevel: (value: number) => void;
}) {
  const [phase, setPhase] = useState<ListenPhase>("idle");
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<ListenStatus | null>(null);
  const o = useRef(opts);
  o.current = opts;
  const timer = useRef(0);
  const heard = useRef("");
  const active = useRef(false);

  const refresh = useCallback(async () => {
    const s: ListenStatus | null = inDesktop()
      ? await ipc.listenStatus().catch(() => null)
      : { available: false, reason: `Talking to ${ai()} works in the desktop app.`, speech: "", microphone: "", locales: [], preferred: [] };
    setStatus(s);
    return s;
  }, []);

  const clearTimer = () => window.clearTimeout(timer.current);

  const stop = useCallback(() => {
    clearTimer();
    if (!active.current) return;
    setPhase("finishing");
    void ipc.listenStop();
  }, []);

  const cancel = useCallback(() => {
    clearTimer();
    active.current = false;
    heard.current = "";
    setPhase("idle");
    void ipc.listenCancel();
  }, []);

  const start = useCallback(async () => {
    if (active.current) return;
    setError(null);
    if (!inDesktop()) {
      setError(`Talking to ${ai()} works in the desktop app.`);
      return;
    }
    const s = status ?? (await refresh());
    if (!s?.available) {
      setError(s?.reason ?? "Listening is not available.");
      return;
    }
    const locale = o.current.locale ?? pickLocale(s, null);
    if (!locale) {
      setError("No language can be recognised on this Mac. Turn on Dictation once in System Settings → Keyboard to download one.");
      return;
    }
    active.current = true;
    heard.current = "";
    setPhase("starting");
    const onEvent = (e: ListenEvent) => {
      switch (e.type) {
        case "ready":
          setPhase("listening");
          clearTimer();
          timer.current = window.setTimeout(() => { if (!heard.current) stop(); }, NOTHING_MS);
          break;
        case "level":
          o.current.onLevel(e.value);
          break;
        case "partial":
          heard.current = e.text;
          o.current.onHeard(e.text);
          clearTimer();
          if (o.current.autoSend && e.text.trim()) timer.current = window.setTimeout(stop, PAUSE_MS);
          break;
        case "final":
          heard.current = e.text;
          if (e.text.trim()) o.current.onFinal(e.text.trim());
          break;
        case "error":
          setError(e.message);
          break;
        case "end":
          clearTimer();
          active.current = false;
          o.current.onLevel(0);
          setPhase("idle");
          void refresh();
          break;
      }
    };
    try {
      await ipc.listenStart(locale, onEvent);
    } catch (err) {
      active.current = false;
      setPhase("idle");
      setError(String(err));
    }
  }, [status, refresh, stop]);

  useEffect(() => () => { clearTimer(); if (active.current) void ipc.listenCancel(); }, []);

  return { phase, error, status, refresh, start, stop, cancel, clearError: () => setError(null) };
}
