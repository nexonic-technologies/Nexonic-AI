/** The conversation with Sharee and Nexa: real replies from the chosen brain,
 *  streamed into the panel. Nothing is generated here. */

import { useCallback, useRef, useState } from "react";
import { ipc, type ChatTurn } from "./ipc";

export type Speaker = "You" | "Sharee" | "Nexa";
export type Agent = "Sharee" | "Nexa";

export interface Turn {
  id: number;
  who: Speaker;
  text: string;
  /** Which model answered, e.g. "Qwen3.5 2B · on this Mac". */
  brain?: string;
  /** How many remembered items the agent was given for this reply. */
  remembered?: number;
  /** Something the user attached for this message, e.g. text read from the screen. */
  context?: { label: string; text: string };
  /** Set when the chosen brain failed and another one answered. */
  note?: string;
  error?: string;
  streaming?: boolean;
}

/** Name one of them to talk to just that agent; otherwise both answer, Sharee first. */
export function responders(text: string): Agent[] {
  const s = /\bsharee\b/i.test(text);
  const n = /\bnexa\b/i.test(text);
  if (s && !n) return ["Sharee"];
  if (n && !s) return ["Nexa"];
  return ["Sharee", "Nexa"];
}

/** History from one agent's point of view: its own replies are "assistant",
 *  the user's and the partner's lines are "user" (the partner's are labelled). */
export function historyFor(agent: Agent, turns: Turn[]): ChatTurn[] {
  return turns
    .filter((t) => !t.error && t.text.trim())
    .slice(-16)
    .map((t) =>
      t.who === agent
        ? { role: "assistant", content: t.text }
        : { role: "user", content: t.who === "You" ? withContext(t) : `[${t.who}]: ${t.text}` },
    );
}

/** The user's words plus what they attached, as the brain reads it. */
export function withContext(t: Pick<Turn, "text" | "context">): string {
  if (!t.context?.text.trim()) return t.text;
  return `${t.text}\n\n[${t.context.label}]\n${t.context.text.trim()}`;
}

/** After both answered, Sharee may react to Nexa once. The partner's last line
 *  carries a short instruction so the reaction stays brief. */
export function reactionHistory(turns: Turn[]): ChatTurn[] {
  const h = historyFor("Sharee", turns);
  const last = h[h.length - 1];
  if (!last || last.role !== "user" || !last.content.startsWith("[Nexa]:")) return [];
  return [
    ...h.slice(0, -1),
    { role: "user", content: `${last.content}\n\n(Nexa said this just now. React to Nexa in one or two short sentences: add, agree or gently disagree. Do not repeat your earlier answer.)` },
  ];
}

/** `onSaved` runs after an exchange wrote something to memory; `onText` gets
 *  each reply's text as it streams (`done` once complete), e.g. to speak it;
 *  `banter` says whether they may answer each other (Agent-to-agent talk). */
export function useConversation(
  onSaved?: (written: number) => void,
  onText?: (agent: Agent, id: number, text: string, done: boolean) => void,
  banter?: () => boolean,
) {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [speaking, setSpeaking] = useState<Agent | null>(null);
  const [waiting, setWaiting] = useState<Agent | null>(null);
  const busy = useRef(false);
  const textSink = useRef(onText);
  textSink.current = onText;
  const stopped = useRef(false);
  const banterOk = useRef(banter);
  banterOk.current = banter;
  const nextId = useRef(1);
  const log = useRef<Turn[]>([]);

  const commit = (next: Turn[]) => {
    log.current = next;
    setTurns(next);
  };
  const patch = (id: number, p: Partial<Turn>) =>
    commit(log.current.map((t) => (t.id === id ? { ...t, ...p } : t)));

  const send = useCallback(async (text: string, context?: Turn["context"]) => {
    const msg = text.trim();
    if (!msg || busy.current) return;
    busy.current = true;
    commit([...log.current, { id: nextId.current++, who: "You", text: msg, context }]);
    const replies: { agent: Agent; text: string }[] = [];
    const order = responders(msg);
    stopped.current = false;
    try {
      // Both answer; then, with Agent-to-agent talk allowed, Sharee reacts to Nexa once.
      const plan: { agent: Agent; react: boolean }[] = order.map((agent) => ({ agent, react: false }));
      for (let step = 0; step < plan.length; step++) {
        const { agent, react } = plan[step]!;
        const history = react ? reactionHistory(log.current) : historyFor(agent, log.current);
        if (!history.length) break;
        const id = nextId.current++;
        commit([...log.current, { id, who: agent, text: "", streaming: true }]);
        setWaiting(agent);
        let acc = "";
        try {
          const full = await ipc.agentReply(agent, history, (e) => {
            if (e.kind === "start") patch(id, { brain: e.brain, remembered: e.remembered, note: e.note ?? undefined });
            else {
              acc += e.text;
              setWaiting(null);
              setSpeaking(agent);
              patch(id, { text: acc });
              textSink.current?.(agent, id, acc, false);
            }
          });
          if (full === null) {
            patch(id, { streaming: false, error: "Replies need the desktop app." });
            break;
          }
          patch(id, { text: full, streaming: false });
          textSink.current?.(agent, id, full, true);
          if (full.trim() && !react) replies.push({ agent, text: full });
          if (step === plan.length - 1 && !react && order.length === 2 && !stopped.current && banterOk.current?.()) {
            plan.push({ agent: "Sharee", react: true });
          }
        } catch (err) {
          patch(id, { streaming: false, text: acc, error: String(err) });
          textSink.current?.(agent, id, acc, true);
          break;
        } finally {
          setWaiting(null);
          setSpeaking(null);
        }
      }
      // Explicit "remember that …" facts are kept always; the exchange only
      // when the user turned on "Remember our conversations".
      const written = await ipc.rememberExchange(msg, replies).catch(() => 0);
      if (written) {
        onSaved?.(written);
        // In the background: tidy old notes once an area is full (on this Mac).
        void ipc.memoryConsolidate().then((n) => { if (n) onSaved?.(n); }).catch(() => undefined);
      }
    } finally {
      busy.current = false;
    }
  }, [onSaved]);

  const stop = useCallback(() => {
    stopped.current = true;
    void ipc.brainStop();
  }, []);

  const clear = useCallback(() => {
    if (!busy.current) commit([]);
  }, []);

  return { turns, send, stop, clear, speaking, waiting, busy: speaking !== null || waiting !== null };
}
