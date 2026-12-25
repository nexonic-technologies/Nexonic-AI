/** Nexo speaks replies sentence by sentence while they stream in:
 *  - "local" (default): on-device Supertonic 3 CPU ONNX (Windows & Mac, English & Urdu);
 *  - "elevenlabs": Eleven v4 Turbo with the user's own key;
 *  - "openai": gpt-4o-mini-tts with the user's own key.
 *  Nothing is spoken that the brain did not write. */

import { useCallback, useEffect, useRef, useState } from "react";
import { inDesktop, ipc } from "./ipc";
import { ai } from "./assistant";

export type VoiceEngine = "local" | "elevenlabs" | "openai";
/** Default voice per engine for Nexo. */
export const ENGINE_DEFAULTS: Record<VoiceEngine, Record<"Nexo", string>> = {
  local: { Nexo: "M4" },
  elevenlabs: { Nexo: "" },
  openai: { Nexo: "ash" },
};

export type Agent = "Nexo";

export interface VoicePrefs {
  /** Read replies aloud. */
  speak: boolean;
  /** Which voices speak. */
  engine: VoiceEngine;
  /** Chosen voice per engine and agent (on-device preset id, ElevenLabs voice id, OpenAI voice name). */
  engineVoice: Partial<Record<VoiceEngine, Partial<Record<Agent, string>>>>;
  /** Speaking rate, 0.8–1.2. */
  rate: number;
  /** Language for listening (locale id from the listening helper); null = automatic. */
  listenLocale: string | null;
  /** Send what was heard as soon as the user stops talking. */
  autoSend: boolean;
}

export const DEFAULT_VOICE_PREFS: VoicePrefs = { speak: true, engine: "local", engineVoice: {}, rate: 1, listenLocale: null, autoSend: true };

/** Prefs saved by an older version get the new fields; the removed on-Mac
 *  voices ("kokoro", "system") upgrade to the on-device Supertonic 3 engine. */
export function withDefaults(p: Partial<VoicePrefs> | null | undefined): VoicePrefs {
  const engine: VoiceEngine =
    p?.engine === "openai"
      ? "openai"
      : p?.engine === "elevenlabs"
        ? "elevenlabs"
        : "local";
  const ev = (p?.engineVoice ?? {}) as VoicePrefs["engineVoice"];
  return {
    ...DEFAULT_VOICE_PREFS,
    ...(p ?? {}),
    engine,
    rate: Math.min(1.2, Math.max(0.8, p?.rate ?? 1)),
    engineVoice: {
      local: { Nexo: ev.local?.Nexo ?? (ev.local as Record<string, string> | undefined)?.Sharee },
      elevenlabs: { Nexo: ev.elevenlabs?.Nexo ?? (ev.elevenlabs as Record<string, string> | undefined)?.Sharee },
      openai: { Nexo: ev.openai?.Nexo ?? (ev.openai as Record<string, string> | undefined)?.Sharee },
    },
  };
}

/** The voice id an agent uses with an engine. */
export function engineVoiceFor(prefs: VoicePrefs, engine: VoiceEngine, agent: Agent): string {
  return prefs.engineVoice[engine]?.[agent] || ENGINE_DEFAULTS[engine][agent];
}

/** What is read aloud: no code, markdown marks, links or emoji. */
export function speakable(text: string): string {
  return text
    .replace(/```[\s\S]*?(```|$)/g, " ")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, " ")
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+[.)])\s+/gm, "")
    .replace(/(\*\*|__|\*|_|~~)(?=\S)([^*_~]+?)\1/g, "$2")
    .replace(/[\p{Extended_Pictographic}\u{FE0F}\u{200D}]/gu, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** Splits streamed text into finished sentences and the unfinished rest. */
export function takeSentences(buffer: string): [string[], string] {
  const out: string[] = [];
  let start = 0;
  // A sentence ends at . ! ? … ۔ ؟ or a line break, followed by space or the end of a line.
  const re = /([.!?…۔؟]+["')\]]*)(\s+)|\n+/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(buffer))) {
    const end = m.index + m[0].length;
    const s = buffer.slice(start, end).trim();
    // Keep "e.g." and "3.5" together: a sentence needs a few words.
    if (s.length >= 12 || m[0].includes("\n")) {
      if (s) out.push(s);
      start = end;
    }
  }
  return [out, buffer.slice(start)];
}

type Reply = { agent: Agent; consumed: number; rest: string };
type Clip = { agent: Agent; text: string; gen: number; audio?: Promise<ArrayBuffer | null> };

let audioCtx: AudioContext | null = null;
function analyserFor(el: HTMLAudioElement): AnalyserNode | null {
  try {
    audioCtx ??= new AudioContext();
    const src = audioCtx.createMediaElementSource(el);
    const an = audioCtx.createAnalyser();
    an.fftSize = 512;
    src.connect(an);
    an.connect(audioCtx.destination);
    void audioCtx.resume();
    return an;
  } catch {
    return null;
  }
}

/**
 * Speaks streamed replies in order. `talking` is the agent whose voice is
 * actually playing; `onLevel(agent, 0–1)` follows the real sound;
 * `onSilent(reason)` says why nothing can be spoken (no key or no voice
 * chosen); `onError` reports a provider problem (the sentence is skipped and
 * the reply stays as text).
 */
export function useSpeaker(
  prefs: VoicePrefs,
  onLevel: (agent: Agent, level: number) => void,
  onSilent: (reason: string) => void,
  onError?: (message: string) => void,
  engineReady?: (engine: VoiceEngine) => boolean,
) {
  const [talking, setTalking] = useState<Agent | null>(null);
  const replies = useRef(new Map<number, Reply>());
  const generation = useRef(0);
  const queue = useRef<Clip[]>([]);
  const playing = useRef<HTMLAudioElement | null>(null);
  const activeCleanup = useRef<(() => void) | null>(null);
  const prefsRef = useRef(prefs);
  const cb = useRef({ onLevel, onSilent, onError, engineReady });
  prefsRef.current = prefs;
  cb.current = { onLevel, onSilent, onError, engineReady };

  /** The engine that can speak now, or null (text only). */
  const engineNow = (): VoiceEngine | null => {
    const e = prefsRef.current.engine;
    if (!inDesktop() || cb.current.engineReady?.(e) === false) return null;
    return e;
  };

  const fetchAudio = (clip: Clip): Promise<ArrayBuffer | null> => {
    const engine = engineNow();
    if (!engine) return Promise.resolve(null);
    const voice = engineVoiceFor(prefsRef.current, engine, clip.agent);
    return ipc.voiceSay(engine, voice, clip.agent, clip.text, prefsRef.current.rate).catch((err) => {
      if (clip.gen === generation.current) cb.current.onError?.(String(err));
      return null;
    });
  };

  /** Plays queued sentences one after another, fetching the next while one plays. */
  const pump = useCallback(async () => {
    if (playing.current) return;
    const clip = queue.current[0];
    if (!clip) {
      setTalking(null);
      return;
    }
    clip.audio ??= fetchAudio(clip);
    const next = queue.current[1];
    if (next && !next.audio) next.audio = fetchAudio(next);
    const bytes = await clip.audio;
    // Another sentence may have started this too while the sound was being made:
    // only the first one plays it, or a sentence would be heard twice and the next skipped.
    if (clip.gen !== generation.current || playing.current || queue.current[0] !== clip) return;
    queue.current.shift();
    if (!bytes) { void pump(); return; }
    const header = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
    const isWav = header.length === 4 && header[0] === 0x52 && header[1] === 0x49 && header[2] === 0x46 && header[3] === 0x46;
    const url = URL.createObjectURL(new Blob([bytes], { type: isWav ? "audio/wav" : "audio/mpeg" }));
    const el = new Audio(url);
    playing.current = el;
    const an = analyserFor(el);
    const buf = an ? new Uint8Array(an.fftSize) : null;
    let raf = 0;
    const meter = () => {
      if (!an || !buf) return;
      an.getByteTimeDomainData(buf);
      let sum = 0;
      for (const b of buf) sum += ((b - 128) / 128) ** 2;
      const rms = Math.sqrt(sum / buf.length);
      cb.current.onLevel(clip.agent, Math.min(1, rms * 4));
      raf = requestAnimationFrame(meter);
    };
    const finish = (advance: boolean) => {
      cancelAnimationFrame(raf);
      URL.revokeObjectURL(url);
      if (playing.current === el) playing.current = null;
      if (activeCleanup.current === stopCurrent) activeCleanup.current = null;
      cb.current.onLevel(clip.agent, 0);
      if (advance && clip.gen === generation.current) void pump();
    };
    const stopCurrent = () => finish(false);
    activeCleanup.current = stopCurrent;
    el.onplay = () => { if (clip.gen === generation.current) setTalking(clip.agent); meter(); };
    el.onended = () => finish(true);
    el.onerror = () => finish(true);
    void el.play().catch(() => finish(true));
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const say = useCallback((agent: Agent, sentence: string) => {
    const text = speakable(sentence);
    if (!text) return;
    const engine = engineNow();
    if (!engine) {
      const e = prefsRef.current.engine;
      const hint =
        e === "local"
          ? `Download the compact on-device voice (~404 MB) in Voice Studio to hear ${ai()} offline.`
          : e === "openai"
            ? `Add your OpenAI key in Voice to hear ${ai()}.`
            : `Add your ElevenLabs key in Voice to hear ${ai()}.`;
      cb.current.onSilent(hint);
      return;
    }
    if (engine === "elevenlabs" && !engineVoiceFor(prefsRef.current, engine, agent)) {
      cb.current.onSilent(`Choose ${ai()}'s ElevenLabs voice in Voice.`);
      return;
    }
    queue.current.push({ agent, text, gen: generation.current });
    void pump();
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pump]);

  /** Feed the reply text so far; `done` when the reply is complete. */
  const feed = useCallback((agent: Agent, id: number, text: string, done: boolean) => {
    if (!prefsRef.current.speak) return;
    // Speech must never break the conversation: a failure here only skips the sentence.
    const sayOne = (s: string) => {
      try {
        say(agent, s);
      } catch {
        /* this sentence is not read aloud */
      }
    };
    const r = replies.current.get(id) ?? { agent, consumed: 0, rest: "" };
    r.rest += text.slice(r.consumed);
    r.consumed = text.length;
    const [sentences, rest] = takeSentences(r.rest);
    r.rest = rest;
    for (const s of sentences) sayOne(s);
    if (done) {
      if (r.rest.trim()) sayOne(r.rest);
      replies.current.delete(id);
    } else {
      replies.current.set(id, r);
    }
  }, [say]);

  const stop = useCallback(() => {
    generation.current += 1;
    replies.current.clear();
    queue.current = [];
    if (playing.current) {
      playing.current.pause();
      playing.current = null;
    }
    activeCleanup.current?.();
    activeCleanup.current = null;
    setTalking(null);
  }, []);

  /** Plays a short sample (Voice settings). */
  const preview = useCallback((agent: Agent, engine: VoiceEngine, voice: string) => {
    stop();
    const line = "Hey, take your time. Tell me what is on your mind, and we will walk through it calmly together.";
    const gen = generation.current;
    const clip: Clip = {
      agent,
      text: line,
      gen,
      audio: ipc.voiceSay(engine, voice, agent, line, prefsRef.current.rate).catch((err) => { cb.current.onError?.(String(err)); return null; }),
    };
    queue.current.push(clip);
    void pump();
  }, [stop, pump]);

  useEffect(() => stop, [stop]);
  return { talking, feed, stop, preview, engine: engineNow };
}
