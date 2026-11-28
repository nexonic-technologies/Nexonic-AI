/** Sharee and Nexa speak their replies with the voices installed on this Mac
 *  (macOS speech synthesis through the web view; offline, nothing is sent
 *  anywhere). Replies are spoken sentence by sentence while they stream in.
 *  Nothing is spoken that the brain did not write. */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";

export type Agent = "Sharee" | "Nexa";

export interface VoicePrefs {
  /** Read replies aloud. */
  speak: boolean;
  /** Chosen system voice per agent (voiceURI); empty = picked automatically. */
  voice: Partial<Record<Agent, string>>;
  /** Speaking rate, 0.8–1.3. */
  rate: number;
  /** Language for listening (locale id from the listening helper); null = automatic. */
  listenLocale: string | null;
  /** Send what was heard as soon as the user stops talking. */
  autoSend: boolean;
}

export const DEFAULT_VOICE_PREFS: VoicePrefs = { speak: true, voice: {}, rate: 1, listenLocale: null, autoSend: true };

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

/**
 * Speaks streamed replies in order. `talking` is the agent whose voice is
 * actually playing (from the synthesiser's own start/end events), `onWord`
 * fires on every spoken word, `onMissing` when a sentence is in a language
 * this Mac has no voice for (it is then not read).
 */
export function useSpeaker(prefs: VoicePrefs, voices: SpeechSynthesisVoice[], onWord: (agent: Agent) => void, onMissing: (lang: string) => void) {
  const [talking, setTalking] = useState<Agent | null>(null);
  const replies = useRef(new Map<number, Reply>());
  const pending = useRef(0);
  const generation = useRef(0);
  const prefsRef = useRef(prefs);
  const voicesRef = useRef(voices);
  const cb = useRef({ onWord, onMissing });
  prefsRef.current = prefs;
  voicesRef.current = voices;
  cb.current = { onWord, onMissing };

  const lang = useMemo(() => (typeof navigator !== "undefined" ? navigator.language : "en-US") || "en-US", []);

  const say = useCallback((agent: Agent, sentence: string) => {
    const text = speakable(sentence);
    if (!text || !canSpeak()) return;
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
    u.onboundary = (e) => { if (gen === generation.current && e.name !== "sentence") cb.current.onWord(agent); };
    const done = () => {
      if (gen !== generation.current) return;
      pending.current = Math.max(0, pending.current - 1);
      if (pending.current === 0) setTalking(null);
    };
    u.onend = done;
    u.onerror = done;
    window.speechSynthesis.speak(u);
  }, [lang]);

  /** Feed the reply text so far; `done` when the reply is complete. */
  const feed = useCallback((agent: Agent, id: number, text: string, done: boolean) => {
    if (!prefsRef.current.speak || !canSpeak()) return;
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
    if (canSpeak()) window.speechSynthesis.cancel();
    setTalking(null);
  }, []);

  /** Plays a short sample of a voice (Voice settings). */
  const preview = useCallback((agent: Agent, voice: SpeechSynthesisVoice | null) => {
    if (!canSpeak()) return;
    stop();
    const u = new SpeechSynthesisUtterance(agent === "Sharee"
      ? "Hi, I'm Sharee. This is how I'll sound when I answer you."
      : "Hi, I'm Nexa. This is how I'll sound when I answer you.");
    if (voice) {
      u.voice = voice;
      u.lang = voice.lang;
    }
    u.rate = Math.min(1.3, Math.max(0.8, prefsRef.current.rate));
    const gen = generation.current;
    u.onstart = () => { if (gen === generation.current) setTalking(agent); };
    u.onboundary = () => { if (gen === generation.current) cb.current.onWord(agent); };
    u.onend = u.onerror = () => { if (gen === generation.current) setTalking(null); };
    window.speechSynthesis.speak(u);
  }, [stop]);

  useEffect(() => stop, [stop]);
  return { talking, feed, stop, preview, lang };
}
