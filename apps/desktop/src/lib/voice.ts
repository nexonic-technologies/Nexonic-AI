/** Sharee and Nexa speak their replies, sentence by sentence while they
 *  stream in. Engines:
 *  - "kokoro": natural voices on this Mac (Kokoro-82M via the bundled helper; default);
 *  - "elevenlabs" / "openai": the most human voices, with the user's own key
 *    (only the reply's text goes to that provider);
 *  - "system": the voices built into macOS.
 *  Nothing is spoken that the brain did not write. */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { inDesktop, ipc } from "./ipc";

export type VoiceEngine = "kokoro" | "elevenlabs" | "openai" | "system";
/** Default voices per engine: Sharee a man's voice, Nexa a woman's (personas.json). */
export const ENGINE_DEFAULTS: Record<Exclude<VoiceEngine, "system">, Record<"Sharee" | "Nexa", string>> = {
  kokoro: { Sharee: "16", Nexa: "3" },
  openai: { Sharee: "ash", Nexa: "coral" },
  elevenlabs: { Sharee: "", Nexa: "" },
};

export type Agent = "Sharee" | "Nexa";

export interface VoicePrefs {
  /** Read replies aloud. */
  speak: boolean;
  /** Which voices speak. */
  engine: VoiceEngine;
  /** Chosen voice per engine and agent (Kokoro speaker id, ElevenLabs voice id, OpenAI voice name). */
  engineVoice: Partial<Record<VoiceEngine, Partial<Record<Agent, string>>>>;
  /** Chosen system voice per agent (voiceURI); empty = picked automatically. */
  voice: Partial<Record<Agent, string>>;
  /** Speaking rate, 0.8–1.3. */
  rate: number;
  /** Language for listening (locale id from the listening helper); null = automatic. */
  listenLocale: string | null;
  /** Send what was heard as soon as the user stops talking. */
  autoSend: boolean;
}

export const DEFAULT_VOICE_PREFS: VoicePrefs = { speak: true, engine: "kokoro", engineVoice: {}, voice: {}, rate: 1, listenLocale: null, autoSend: true };

/** Prefs saved by an older version get the new fields. */
export function withDefaults(p: Partial<VoicePrefs> | null | undefined): VoicePrefs {
  return { ...DEFAULT_VOICE_PREFS, ...(p ?? {}), engineVoice: { ...(p?.engineVoice ?? {}) } };
}

/** The voice id an agent uses with a cloud or on-Mac engine. */
export function engineVoiceFor(prefs: VoicePrefs, engine: Exclude<VoiceEngine, "system">, agent: Agent): string {
  return prefs.engineVoice[engine]?.[agent] || ENGINE_DEFAULTS[engine][agent];
}

export const canSpeak = (): boolean =>
  typeof window !== "undefined" && "speechSynthesis" in window && typeof SpeechSynthesisUtterance !== "undefined";

/** Voices installed on this Mac, kept current when macOS loads or adds voices. */
export function useSystemVoices(): SpeechSynthesisVoice[] {
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  useEffect(() => {
    if (!canSpeak()) return;
    const load = () => setVoices(window.speechSynthesis.getVoices());
    load();
    window.speechSynthesis.addEventListener("voiceschanged", load);
    // WebKit sometimes fills the list a moment after start without an event.
    const t = window.setTimeout(load, 800);
    return () => {
      window.speechSynthesis.removeEventListener("voiceschanged", load);
      window.clearTimeout(t);
    };
  }, []);
  return voices;
}

// Sharee's voice is a man's, Nexa's a woman's (services/presence/personas.json).
// macOS voice names, best first; anything installed is still selectable.
const PREFERRED: Record<Agent, string[]> = {
  Sharee: ["Evan", "Nathan", "Aaron", "Tom", "Reed", "Daniel", "Oliver", "Arthur", "Alex", "Rishi", "Lee", "Gordon", "Fred"],
  Nexa: ["Ava", "Zoe", "Allison", "Samantha", "Serena", "Susan", "Joelle", "Nicky", "Kate", "Karen", "Tessa", "Moira", "Veena", "Fiona", "Shelley", "Sandy", "Flo"],
};

/** Premium and Enhanced macOS voices sound far more natural than the compact ones. */
export function voiceQuality(v: SpeechSynthesisVoice): number {
  const n = v.name.toLowerCase();
  return (n.includes("premium") ? 3 : n.includes("enhanced") ? 2 : 0) + (v.localService ? 1 : 0);
}

const baseName = (v: SpeechSynthesisVoice) => v.name.replace(/\s*\(.*\)\s*$/, "").trim();
const primary = (lang: string) => lang.toLowerCase().split(/[-_]/)[0] ?? "";

/** Best installed voice for an agent in a language, or null. */
export function defaultVoice(agent: Agent, voices: SpeechSynthesisVoice[], lang: string, avoid?: string): SpeechSynthesisVoice | null {
  const inLang = voices.filter((v) => primary(v.lang) === primary(lang) && v.voiceURI !== avoid);
  if (!inLang.length) return null;
  const rank = (v: SpeechSynthesisVoice) => {
    const i = PREFERRED[agent].indexOf(baseName(v));
    // A preferred name beats everything; then quality; the other agent's names come last.
    const other = PREFERRED[agent === "Sharee" ? "Nexa" : "Sharee"].includes(baseName(v));
    return (i >= 0 ? 100 - i : other ? -50 : 0) + voiceQuality(v) * 10 + (v.lang.replace("_", "-") === lang ? 1 : 0);
  };
  return [...inLang].sort((a, b) => rank(b) - rank(a))[0] ?? null;
}

/** The voice an agent uses: the user's choice if it is still installed, otherwise automatic. */
export function resolveVoice(agent: Agent, prefs: VoicePrefs, voices: SpeechSynthesisVoice[], lang: string): SpeechSynthesisVoice | null {
  const chosen = voices.find((v) => v.voiceURI === prefs.voice[agent]);
  if (chosen) return chosen;
  const otherAgent: Agent = agent === "Sharee" ? "Nexa" : "Sharee";
  const other = voices.find((v) => v.voiceURI === prefs.voice[otherAgent])?.voiceURI;
  return defaultVoice(agent, voices, lang, other);
}

/** Script of a sentence, for choosing a voice that can read it. */
export function scriptLang(text: string): "ur" | "hi" | null {
  if (/[؀-ۿ]/.test(text)) return "ur";
  if (/[ऀ-ॿ]/.test(text)) return "hi";
  return null;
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
 * actually playing; `onLevel(agent, 0–1)` follows the real sound (or each
 * spoken word with the Mac's voices); `onMissing` reports a sentence in a
 * language no available voice can read; `onError` reports an engine problem
 * (the sentence is then skipped).
 */
export function useSpeaker(
  prefs: VoicePrefs,
  voices: SpeechSynthesisVoice[],
  onLevel: (agent: Agent, level: number) => void,
  onMissing: (lang: string) => void,
  onError?: (message: string) => void,
  engineReady?: (engine: VoiceEngine) => boolean,
) {
  const [talking, setTalking] = useState<Agent | null>(null);
  const replies = useRef(new Map<number, Reply>());
  const pending = useRef(0);
  const generation = useRef(0);
  const queue = useRef<Clip[]>([]);
  const playing = useRef<HTMLAudioElement | null>(null);
  const prefsRef = useRef(prefs);
  const voicesRef = useRef(voices);
  const cb = useRef({ onLevel, onMissing, onError, engineReady });
  prefsRef.current = prefs;
  voicesRef.current = voices;
  cb.current = { onLevel, onMissing, onError, engineReady };

  const lang = useMemo(() => (typeof navigator !== "undefined" ? navigator.language : "en-US") || "en-US", []);

  /** The engine in use: the chosen one if this build/key has it, else the Mac's voices. */
  const engineNow = (): VoiceEngine => {
    const e = prefsRef.current.engine;
    if (e === "system" || !inDesktop()) return "system";
    return cb.current.engineReady?.(e) === false ? "system" : e;
  };

  const sayMac = useCallback((agent: Agent, text: string) => {
    if (!canSpeak()) return;
    const p = prefsRef.current;
    const script = scriptLang(text);
    let voice = resolveVoice(agent, p, voicesRef.current, lang);
    if (script && (!voice || primary(voice.lang) !== script)) {
      const own = voicesRef.current.find((v) => v.voiceURI === p.voice[agent]);
      voice = own && primary(own.lang) === script ? own : defaultVoice(agent, voicesRef.current, script);
      if (!voice) {
        cb.current.onMissing(script);
        return;
      }
    }
    const u = new SpeechSynthesisUtterance(text);
    if (voice) {
      u.voice = voice;
      u.lang = voice.lang;
    }
    u.rate = Math.min(1.3, Math.max(0.8, p.rate));
    const gen = generation.current;
    pending.current += 1;
    u.onstart = () => { if (gen === generation.current) setTalking(agent); };
    u.onboundary = (e) => {
      if (gen !== generation.current || e.name === "sentence") return;
      cb.current.onLevel(agent, 1);
      window.setTimeout(() => cb.current.onLevel(agent, 0.35), 140);
    };
    const done = () => {
      if (gen !== generation.current) return;
      pending.current = Math.max(0, pending.current - 1);
      if (pending.current === 0) setTalking(null);
    };
    u.onend = done;
    u.onerror = done;
    window.speechSynthesis.speak(u);
  }, [lang]);

  const fetchAudio = (clip: Clip): Promise<ArrayBuffer | null> => {
    const engine = engineNow() as Exclude<VoiceEngine, "system">;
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
    if (clip.gen !== generation.current) return;
    queue.current.shift();
    if (!bytes) { void pump(); return; }
    const url = URL.createObjectURL(new Blob([bytes]));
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
    const finish = () => {
      cancelAnimationFrame(raf);
      URL.revokeObjectURL(url);
      if (playing.current === el) playing.current = null;
      cb.current.onLevel(clip.agent, 0);
      if (clip.gen === generation.current) void pump();
    };
    el.onplay = () => { if (clip.gen === generation.current) setTalking(clip.agent); meter(); };
    el.onended = finish;
    el.onerror = finish;
    void el.play().catch(finish);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const say = useCallback((agent: Agent, sentence: string) => {
    const text = speakable(sentence);
    if (!text) return;
    const engine = engineNow();
    // Kokoro reads English; other scripts go to the Mac's voice for that language.
    if (engine === "system" || (engine === "kokoro" && scriptLang(text))) {
      sayMac(agent, text);
      return;
    }
    queue.current.push({ agent, text, gen: generation.current });
    void pump();
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sayMac, pump]);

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
    pending.current = 0;
    replies.current.clear();
    queue.current = [];
    if (playing.current) {
      playing.current.pause();
      playing.current = null;
    }
    if (canSpeak()) window.speechSynthesis.cancel();
    setTalking(null);
  }, []);

  /** Plays a short sample (Voice settings). `voice`: a Mac voice, or an engine voice id. */
  const preview = useCallback((agent: Agent, engine: VoiceEngine, voice: SpeechSynthesisVoice | string | null) => {
    stop();
    const line = agent === "Sharee"
      ? "Hi, I'm Sharee. This is how I'll sound when I answer you."
      : "Hi, I'm Nexa. This is how I'll sound when I answer you.";
    if (engine === "system" || typeof voice !== "string") {
      if (!canSpeak()) return;
      const u = new SpeechSynthesisUtterance(line);
      if (voice && typeof voice !== "string") {
        u.voice = voice;
        u.lang = voice.lang;
      }
      u.rate = Math.min(1.3, Math.max(0.8, prefsRef.current.rate));
      const gen = generation.current;
      u.onstart = () => { if (gen === generation.current) setTalking(agent); };
      u.onend = u.onerror = () => { if (gen === generation.current) setTalking(null); };
      window.speechSynthesis.speak(u);
      return;
    }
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
  return { talking, feed, stop, preview, lang, engine: engineNow };
}
