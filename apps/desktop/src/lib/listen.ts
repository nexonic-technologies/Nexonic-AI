/** Talking to Nexo: speech is recognised on this Mac by the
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

interface AndroidVoiceBridge {
  isAvailable?: () => boolean;
  startListening?: (locale: string) => void;
  stopListening?: () => void;
  cancelListening?: () => void;
  speakText?: (text: string, locale: string) => void;
}

function androidBridge(): AndroidVoiceBridge | undefined {
  return (window as unknown as { NexoAndroidVoice?: AndroidVoiceBridge }).NexoAndroidVoice;
}

interface SpeechRecLike {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onstart: (() => void) | null;
  onresult: ((ev: { results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal?: boolean }> }) => void) | null;
  onerror: ((ev: { error?: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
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
  /** Each start gets a number: words that arrive late from an earlier one are ignored. */
  const session = useRef(0);
  const bridgeStop = useRef<{ stop: () => void; cancel: () => void } | null>(null);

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
    if (bridgeStop.current) bridgeStop.current.stop();
    else void ipc.listenStop();
  }, []);

  const cancel = useCallback(() => {
    clearTimer();
    session.current += 1;
    active.current = false;
    heard.current = "";
    o.current.onLevel(0);
    setPhase("idle");
    if (bridgeStop.current) {
      bridgeStop.current.cancel();
      bridgeStop.current = null;
    } else {
      void ipc.listenCancel();
    }
  }, []);

  const start = useCallback(async () => {
    if (active.current) return;
    setError(null);
    if (!inDesktop()) {
      setError(`Talking to ${ai()} works in the desktop app.`);
      return;
    }
    // A "not available" answer may be old: the user can have allowed it since.
    const s = status?.available ? status : await refresh();
    if (!s?.available) {
      setError(s?.reason ?? "Listening is not available.");
      return;
    }
    const locale = o.current.locale ?? pickLocale(s, null);
    if (!locale) {
      setError("No language can be recognised on this device. Enable on-device dictation or speech packs in system settings to download one.");
      return;
    }
    if (active.current) return;
    active.current = true;
    heard.current = "";
    setPhase("starting");
    const mine = ++session.current;
    const onEvent = (e: ListenEvent) => {
      if (mine !== session.current) return;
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
      if (s.speech === "bridge") {
        const android = androidBridge();
        if (android?.startListening) {
          const handler = (ev: Event) => {
            const detail = (ev as CustomEvent<ListenEvent>).detail;
            if (detail) onEvent(detail);
            if (detail?.type === "end") {
              window.removeEventListener("nexo-android-voice", handler);
              bridgeStop.current = null;
            }
          };
          window.addEventListener("nexo-android-voice", handler);
          bridgeStop.current = {
            stop: () => android.stopListening?.(),
            cancel: () => {
              window.removeEventListener("nexo-android-voice", handler);
              android.cancelListening?.();
            },
          };
          android.startListening(locale);
          return;
        }

        const win = window as unknown as {
          SpeechRecognition?: new () => SpeechRecLike;
          webkitSpeechRecognition?: new () => SpeechRecLike;
        };
        const Rec = win.SpeechRecognition ?? win.webkitSpeechRecognition;
        if (!Rec) {
          throw new Error("Speech recognition bridge is unavailable in this webview.");
        }
        const rec = new Rec();
        rec.lang = locale.replace("_", "-");
        rec.interimResults = true;
        rec.continuous = false;
        rec.onstart = () => onEvent({ type: "ready", locale });
        rec.onresult = (ev) => {
          let partialText = "";
          let finalText = "";
          for (let i = 0; i < ev.results.length; i++) {
            const item = ev.results[i];
            const t = item?.[0]?.transcript ?? "";
            if (item?.isFinal) finalText += t;
            else partialText += t;
          }
          if (partialText) onEvent({ type: "partial", text: partialText });
          if (finalText) onEvent({ type: "final", text: finalText });
        };
        rec.onerror = (ev) => onEvent({ type: "error", message: `Speech error: ${ev.error ?? "unknown"}`, code: ev.error ?? null });
        rec.onend = () => {
          if (mine === session.current) bridgeStop.current = null;
          onEvent({ type: "end" });
        };
        bridgeStop.current = { stop: () => rec.stop(), cancel: () => rec.abort() };
        rec.start();
        return;
      }
      await ipc.listenStart(locale, onEvent);
    } catch (err) {
      if (mine !== session.current) return;
      active.current = false;
      bridgeStop.current = null;
      setPhase("idle");
      setError(String(err));
    }
  }, [status, refresh, stop]);

  useEffect(() => () => {
    clearTimer();
    if (active.current) {
      if (bridgeStop.current) bridgeStop.current.cancel();
      else void ipc.listenCancel();
    }
  }, []);

  return { phase, error, status, refresh, start, stop, cancel, clearError: () => setError(null) };
}
