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
  context?: { label: string; text: string; image?: string };
  /** Set when the chosen brain failed and another one answered. */
  note?: string;
  error?: string;
  streaming?: boolean;
  /** Something Sharee or Nexa offered to open on the Mac; runs only when the user confirms. */
  action?: TurnAction;
}

export type StepKind = "app" | "url" | "file" | "folder" | "type" | "press" | "click" | "wait";

export interface WorkflowStepItem {
  kind: StepKind;
  target: string;
  state: "ask" | "done" | "declined" | "failed";
  result?: string;
}

export interface TurnAction {
  /** Single action or multi-step `"workflow"` proposed by Sharee or Nexa; runs only when confirmed. */
  kind: StepKind | "workflow";
  target: string;
  state: "ask" | "done" | "declined" | "failed";
  result?: string;
  steps?: WorkflowStepItem[];
}

/** Splits consecutive `ACTION:` lines (1 to 8 confirmed steps) off a reply.
 *  Multiple steps become one `"workflow"` TurnAction so the user can step through
 *  or run the sequence cleanly; single steps behave identically to before. */
export function splitAction(text: string, done: boolean): { text: string; action?: TurnAction } {
  const lines = text.split("\n");
  const steps: WorkflowStepItem[] = [];
  const kept: string[] = [];
  lines.forEach((line, i) => {
    const l = line.trim();
    const m =
      /^ACTION:\s*open\s+(app|url|file|folder)\s+(.+)$/i.exec(l) ??
      /^ACTION:\s*(type|press|click|wait)\s+(.+)$/i.exec(l);
    if (m) {
      if (steps.length < 8) {
        const kind = m[1]!.toLowerCase() as StepKind;
        const target =
          kind === "type"
            ? m[2]!.trim().replace(/^["“](.*)["”]$/s, "$1")
            : m[2]!.trim().replace(/^["'<“]|["'>.”]$/g, "");
        steps.push({ kind, target, state: "ask" });
      }
      return;
    }
    if (/^ACTION:/i.test(l)) return;
    if (!done && i === lines.length - 1 && l && "ACTION:".startsWith(l.toUpperCase().slice(0, 7)) && l.length <= 7) return;
    kept.push(line);
  });
  let action: TurnAction | undefined;
  if (done && steps.length === 1) {
    const only = steps[0]!;
    action = { kind: only.kind, target: only.target, state: "ask" };
  } else if (done && steps.length > 1) {
    action = {
      kind: "workflow",
      target: `${steps.length} steps`,
      state: "ask",
      steps,
    };
  }
  return { text: kept.join("\n").trimEnd(), action };
}

/** Sharee answers by default. Name Nexa to talk to her; name both (or say
 *  "both" / "dono") to hear both, Sharee first. */
export function responders(text: string): Agent[] {
  const s = /\bsharee\b/i.test(text);
  const n = /\bnexa\b/i.test(text);
  const both = /\b(both|dono|donon|you two)\b/i.test(text);
  if (both || (s && n)) return ["Sharee", "Nexa"];
  if (n) return ["Nexa"];
  return ["Sharee"];
}

/** History from one agent's point of view: its own replies are "assistant",
 *  the user's and the partner's lines are "user" (the partner's are labelled). */
export function historyFor(agent: Agent, turns: Turn[]): ChatTurn[] {
  // A picture goes only with the newest message that has one (it is large).
  const lastPic = [...turns].reverse().find((t) => t.who === "You" && t.context?.image)?.id;
  return turns
    .filter((t) => !t.error && (t.text.trim() || t.context?.image))
    .slice(-16)
    .map((t): ChatTurn =>
      t.who === agent
        ? { role: "assistant", content: t.text }
        : t.who === "You" && t.id === lastPic && t.context?.image
          ? { role: "user", content: withContext(t), images: [t.context.image] }
          : { role: "user", content: t.who === "You" ? withContext(t) : `[${t.who}]: ${t.text}` },
    );
}

/** The user's words plus what they attached, as the brain reads it. */
export function withContext(t: Pick<Turn, "text" | "context">): string {
  if (!t.context?.text.trim()) return t.context?.image ? `${t.text}\n\n[${t.context.label}: picture attached]` : t.text;
  return `${t.text}\n\n[${t.context.label}]\n${t.context.text.trim()}`;
}

/** Nexa has been listening while Sharee answered. She speaks only when she has
 *  her own point of view, a caring thought or something Sharee missed;
 *  otherwise she answers PASS and stays quiet. */
export function interjectionHistory(turns: Turn[]): ChatTurn[] {
  const h = historyFor("Nexa", turns);
  const last = h[h.length - 1];
  if (!last || last.role !== "user" || !last.content.startsWith("[Sharee]:")) return [];
  return [
    ...h.slice(0, -1),
    {
      role: "user",
      content: `${last.content}\n\n(You have been listening while Sharee answered. Join in only if you have your own point of view, a warm or caring thought, or something important Sharee missed. If so, speak to the user in one or two short, natural sentences, without repeating Sharee. If not, reply with exactly: PASS)`,
    },
  ];
}

/** True for Nexa's "nothing to add" answer (PASS, with any punctuation). */
export const isPass = (text: string): boolean => /^\s*\(?pass\)?[.!]?\s*$/i.test(text);
/** While it streams, a reply that may still turn out to be PASS stays hidden. */
const maybePass = (text: string): boolean => "pass".startsWith(text.trim().replace(/^\(/, "").toLowerCase());

/** `onSaved` runs after an exchange wrote something to memory; `onText` gets
 *  each reply's text as it streams (`done` once complete), e.g. to speak it;
 *  `banter` says whether Nexa may join in after Sharee (Agent-to-agent talk). */
export function useConversation(
  onSaved?: (written: number) => void,
  onText?: (agent: Agent, id: number, text: string, done: boolean) => void,
  banter?: () => boolean,
) {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [speaking, setSpeaking] = useState<Agent | null>(null);
  const [waiting, setWaiting] = useState<Agent | null>(null);
  const [activeBrain, setActiveBrain] = useState<string | null>(null);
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
      // Sharee answers (or whoever was named); then, with Agent-to-agent talk
      // allowed, Nexa (who has been listening) may join in with her own view.
      const plan: { agent: Agent; interject: boolean }[] = order.map((agent) => ({ agent, interject: false }));
      for (let step = 0; step < plan.length; step++) {
        const { agent, interject } = plan[step]!;
        const history = interject ? interjectionHistory(log.current) : historyFor(agent, log.current);
        if (!history.length) break;
        const id = nextId.current++;
        // An interjection appears only once it is clearly not PASS.
        let shown = !interject;
        let meta: Partial<Turn> = {};
        if (shown) commit([...log.current, { id, who: agent, text: "", streaming: true }]);
        else setWaiting(agent);
        if (shown) setWaiting(agent);
        let acc = "";
        try {
          const full = await ipc.agentReply(agent, history, (e) => {
            if (e.kind === "start") {
              setActiveBrain(e.brain);
              meta = { brain: e.brain, remembered: e.remembered, note: e.note ?? undefined };
              if (shown) patch(id, meta);
            } else {
              acc += e.text;
              if (!shown) {
                if (maybePass(acc)) return;
                shown = true;
                commit([...log.current, { id, who: agent, text: "", streaming: true, ...meta }]);
              }
              setWaiting(null);
              setSpeaking(agent);
              const shownText = splitAction(acc, false).text;
              patch(id, { text: shownText });
              textSink.current?.(agent, id, shownText, false);
            }
          });
          if (full === null) {
            if (shown) patch(id, { streaming: false, error: "Replies need the desktop app." });
            break;
          }
          if (interject && isPass(full)) {
            // Nexa listened and had nothing to add.
            if (shown) commit(log.current.filter((t) => t.id !== id));
            continue;
          }
          const { text: said, action } = splitAction(full, true);
          if (!shown) commit([...log.current, { id, who: agent, text: said, streaming: false, action, ...meta }]);
          else patch(id, { text: said, streaming: false, action });
          textSink.current?.(agent, id, said, true);
          if (said.trim()) replies.push({ agent, text: said });
          if (step === plan.length - 1 && !interject && order.length === 1 && order[0] === "Sharee" && !stopped.current && banterOk.current?.()) {
            plan.push({ agent: "Nexa", interject: true });
          }
        } catch (err) {
          if (shown) {
            patch(id, { streaming: false, text: acc, error: String(err) });
            textSink.current?.(agent, id, acc, true);
          }
          break;
        } finally {
          setWaiting(null);
          setSpeaking(null);
          setActiveBrain(null);
        }
      }
      // Explicit "remember that …" facts are kept always; the exchange only
      // when the user turned on "Remember our conversations".
      const written = await ipc.rememberExchange(msg, replies).catch(() => 0);
      // Learning (only with its switch on; on this Mac, in the background).
      void ipc.learnNote(msg).catch(() => 0);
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

  /** Records what happened to an offered action (shown in the conversation). */
  const settle = useCallback((id: number, action: TurnAction) => patch(id, { action }), []);

  return { turns, send, stop, clear, settle, speaking, waiting, activeBrain, busy: speaking !== null || waiting !== null };
}
