/** M101: talk with Nexo like a conversation.
 *
 * After a voice question, once Nexo has finished replying (and finished speaking),
 * the microphone opens again for a follow-up — no need to say "Hey Nexo" or tap
 * the mic each time. The conversation ends when you stay quiet (the listener stops
 * by itself after a few seconds of silence), say a closing phrase ("thanks",
 * "that's all", "stop", "bye", "shukriya" …), tap Stop, or turn it off.
 * Listening stays on this Mac (on-device recognition), as before.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { ListenPhase } from "./listen";

/** Words that can make up a closing phrase ("thanks, that's all", "ok bye", "shukriya bas"). */
const CLOSING = new Set([
  "thanks", "thank", "you", "thats", "that's", "that", "is", "it", "all", "stop", "listening", "bye", "goodbye",
  "good", "never", "mind", "nevermind", "nothing", "no", "im", "i'm", "we're", "were", "done", "cancel", "go", "to",
  "sleep", "for", "now", "shukriya", "shukria", "bas", "karo", "theek", "hai", "allah", "khuda", "hafiz",
  "nexo", "nexa", "ok", "okay", "alright", "great", "cool", "perfect", "so",
]);
/** At least one of these must be said: "ok" alone is not a goodbye. */
const STRONG = new Set(["thanks", "thank", "all", "stop", "bye", "goodbye", "nevermind", "never", "nothing", "done", "cancel", "sleep", "shukriya", "shukria", "bas", "hafiz"]);

/** True when what was said only closes the conversation ("thanks, that's all"). */
export function isConversationEnd(text: string): boolean {
  const words = text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}' ]+/gu, " ")
    .split(/\s+/)
    .filter(Boolean);
  if (!words.length || words.length > 8) return false;
  return words.every((w) => CLOSING.has(w)) && words.some((w) => STRONG.has(w));
}

/** Words that interrupt Nexo while it is talking. */
export function isInterruption(text: string): boolean {
  return /^(stop|wait|hold on|hang on|quiet|shh+|enough|no no|cancel|ruk|ruko|bas|رک|رکو|رکیں|بس)(?![\p{L}\p{N}])/iu.test(text.trim());
}

/** True when what was said is only "stop" (and not "stop the music"). */
export function isStop(text: string): boolean {
  return isConversationEnd(text) || (isInterruption(text) && text.trim().split(/\s+/).length <= 2);
}

export function useVoiceConversation(o: {
  /** Nexo is thinking about the reply. While it works in your apps it keeps listening. */
  busy: boolean;
  /** Nexo's voice is playing. */
  talking: boolean;
  phase: ListenPhase;
  start: () => void;
  enabled: boolean;
}) {
  const [active, setActive] = useState(false);
  const heard = useRef(false);
  const live = useRef(o);
  live.current = o;
  const prevPhase = useRef<ListenPhase>(o.phase);

  /** A voice exchange started (wake word, mic button, or a spoken question). */
  const begin = useCallback(() => {
    heard.current = false;
    setActive(true);
  }, []);
  /** The user said something (a question was sent). */
  const heardSomething = useCallback(() => {
    heard.current = true;
  }, []);
  const end = useCallback(() => {
    heard.current = false;
    setActive(false);
  }, []);

  // Silence: the listener ended without hearing anything, so the conversation is over.
  useEffect(() => {
    const was = prevPhase.current;
    prevPhase.current = o.phase;
    if (!active) return;
    if (o.phase === "idle" && (was === "listening" || was === "finishing") && !heard.current) setActive(false);
  }, [o.phase, active]);

  // Nexo finished replying and speaking: open the microphone for a follow-up.
  useEffect(() => {
    if (!active || !o.enabled || o.busy || o.talking || o.phase !== "idle" || !heard.current) return;
    const t = window.setTimeout(() => {
      const n = live.current;
      if (n.busy || n.talking || n.phase !== "idle" || !n.enabled) return;
      heard.current = false;
      n.start();
    }, 600);
    return () => window.clearTimeout(t);
  }, [active, o.enabled, o.busy, o.talking, o.phase]);

  return { active, begin, heardSomething, end };
}
