/** The conversation with Nexo: real replies from the chosen brain,
 *  streamed into the panel. Nothing is generated here. */

import { useCallback, useRef, useState } from "react";
import { ipc, type ChatTurn, type ToolOutput } from "./ipc";
import { MAX_TOOLS_PER_REPLY } from "./agent";

export type Speaker = "You" | "Nexo";
export type Agent = "Nexo";

export interface PlanStep {
  text: string;
  checked?: boolean;
}

export type ToolKind =
  | "read_file"
  | "list_folder"
  | "find_file"
  | "fetch_web"
  | "web_search"
  | "web_find"
  | "browse_web"
  | "file_op"
  | "clipboard"
  | "calendar"
  | "see_screen"
  | "screen_ui"
  | "camera_detect"
  | "send_email"
  | "system_setting"
  | "mcp"
  | "search_files"
  | "browser"
  | "document"
  | "sheet"
  | "research"
  | "undo";

export interface TurnTool {
  kind: ToolKind;
  target: string;
  state: "ask" | "done" | "declined" | "failed";
  output?: ToolOutput;
  error?: string;
}

export interface Turn {
  id: number;
  who: Speaker;
  text: string;
  /** Step-by-step reasoning & self-check captured from `<think>...</think>` or reasoning models. */
  reasoning?: string;
  /** Multi-step plan & verification steps captured from `PLAN:` lines. */
  plan?: PlanStep[];
  /** Permission-gated tools Nexo asked for in this reply (up to `MAX_TOOLS_PER_REPLY`). */
  tools?: TurnTool[];
  /** An agent step written by Nexonic AI itself (tool results handed back), not typed by the user. */
  internal?: boolean;
  /** Which model answered, e.g. "Qwen3.5 2B · on this computer". */
  brain?: string;
  /** How many remembered items Nexo was given for this reply. */
  remembered?: number;
  /** Something the user attached for this message, e.g. text read from the screen. */
  context?: { label: string; text: string; image?: string };
  /** Set when the chosen brain failed and another one answered. */
  note?: string;
  error?: string;
  streaming?: boolean;
  /** Something Nexo offered to open on the Mac; runs only when the user confirms. */
  action?: TurnAction;
}

export type StepKind = "app" | "url" | "file" | "folder" | "settings" | "type" | "press" | "click" | "wait";

export interface WorkflowStepItem {
  kind: StepKind;
  target: string;
  state: "ask" | "done" | "declined" | "failed";
  result?: string;
}

export interface TurnAction {
  /** Single action or multi-step `"workflow"` proposed by Core; runs only when confirmed. */
  kind: StepKind | "workflow";
  target: string;
  state: "ask" | "done" | "declined" | "failed";
  result?: string;
  steps?: WorkflowStepItem[];
}

/** Pipe-separated tools (`send email`, `setting`, `web find`): models often copy the
 * `<placeholder>` brackets or quotes from the prompt into each part, e.g.
 * `<alex@x.com> | <Hi> | <Body>`. Strip them per part so the address stays valid. */
const PIPED_TOOLS = new Set<TurnTool["kind"]>(["send_email", "system_setting", "web_find", "browse_web", "file_op", "clipboard", "browser", "document", "sheet"]);

export function cleanToolTarget(kind: TurnTool["kind"], raw: string): string {
  // Connected-app tools carry JSON arguments: keep them exactly.
  if (kind === "mcp") return raw.trim();
  const strip = (v: string) => v.trim().replace(/^["'<“]+|["'>”]+$/g, "").trim();
  if (PIPED_TOOLS.has(kind)) {
    return raw.split("|").map(strip).join(" | ");
  }
  return strip(raw.trim().replace(/\.$/, ""));
}

/** Splits `<think>...</think>` reasoning, `PLAN:` steps, `TOOL:` calls, and `ACTION:` lines off a reply.
 *  Ensures raw tags and directives stay out of visible reply prose and TTS speech. */
export function splitReply(
  raw: string,
  done: boolean,
): {
  text: string;
  reasoning?: string;
  plan?: PlanStep[];
  /** First tool (kept for callers that handle one tool). */
  tool?: TurnTool;
  tools?: TurnTool[];
  action?: TurnAction;
} {
  const thinkParts: string[] = [];
  let body = raw.replace(/<think>([\s\S]*?)<\/think>/gi, (_m, inner: string) => {
    const trimmed = inner.trim();
    if (trimmed) thinkParts.push(trimmed);
    return "";
  });
  const orphanClose = body.search(/<\/think>/i);
  if (orphanClose !== -1) {
    const pre = body.slice(0, orphanClose).replace(/^<think>/i, "").trim();
    if (pre) thinkParts.push(pre);
    body = body.slice(orphanClose + "</think>".length);
  }
  const openIdx = body.search(/<think>/i);
  if (openIdx !== -1) {
    const partial = body.slice(openIdx + "<think>".length).trim();
    if (partial) thinkParts.push(partial);
    body = body.slice(0, openIdx);
  } else if (!done) {
    body = body.replace(/<\/?(?:t(?:h(?:i(?:n(?:k)?)?)?)?)?$/i, "");
  }

  const lines = body.split("\n");
  const plan: PlanStep[] = [];
  const tools: TurnTool[] = [];
  const steps: WorkflowStepItem[] = [];
  const kept: string[] = [];
  lines.forEach((line, i) => {
    const l = line.trim();
    const p = /^PLAN:\s*(.+)$/i.exec(l);
    if (p) {
      if (plan.length < 6) {
        const rawStep = p[1]!.trim();
        const chk = /^\[([ x✓])\]\s*(.+)$/i.exec(rawStep);
        if (chk) {
          plan.push({
            checked: chk[1] !== " ",
            text: chk[2]!.trim(),
          });
        } else if (rawStep) {
          plan.push({ text: rawStep });
        }
      }
      return;
    }
    const tl =
      /^TOOL:\s*mcp\s+(.+)$/i.exec(l)
        ? { kind: "mcp" as const, target: l.replace(/^TOOL:\s*mcp\s+/i, "") }
        : /^TOOL:\s*research\s+(.+)$/i.exec(l)
          ? { kind: "research" as const, target: l.replace(/^TOOL:\s*research\s+/i, "") }
        : /^TOOL:\s*undo(?:\s+(?:last|that|it))?\s*$/i.test(l)
          ? { kind: "undo" as const, target: "last" }
        : /^TOOL:\s*search\s+(?:my\s+)?(?:files|documents|docs)\s+(.+)$/i.exec(l)
          ? { kind: "search_files" as const, target: l.replace(/^TOOL:\s*search\s+(?:my\s+)?(?:files|documents|docs)\s+/i, "") }
        : /^TOOL:\s*(browser|document|sheet)\s+(.+)$/i.exec(l)
          ? { kind: (/^TOOL:\s*(browser|document|sheet)\s+/i.exec(l)![1]!.toLowerCase()) as "browser" | "document" | "sheet", target: l.replace(/^TOOL:\s*(browser|document|sheet)\s+/i, "") }
        : /^TOOL:\s*read\s+file\s+(.+)$/i.exec(l)
        ? { kind: "read_file" as const, target: l.replace(/^TOOL:\s*read\s+file\s+/i, "") }
        : /^TOOL:\s*list\s+folder\s+(.+)$/i.exec(l)
          ? { kind: "list_folder" as const, target: l.replace(/^TOOL:\s*list\s+folder\s+/i, "") }
          : /^TOOL:\s*find\s+file(?:s)?\s+(.+)$/i.exec(l)
            ? { kind: "find_file" as const, target: l.replace(/^TOOL:\s*find\s+file(?:s)?\s+/i, "") }
            : /^TOOL:\s*web\s+search\s+(.+)$/i.exec(l)
              ? { kind: "web_search" as const, target: l.replace(/^TOOL:\s*web\s+search\s+/i, "") }
              : /^TOOL:\s*web\s+find\s+(.+)$/i.exec(l)
                ? { kind: "web_find" as const, target: l.replace(/^TOOL:\s*web\s+find\s+/i, "") }
                : /^TOOL:\s*(?:browse(?:\s+web)?|open\s+browser)\s+(.+)$/i.exec(l)
                ? { kind: "browse_web" as const, target: l.replace(/^TOOL:\s*(?:browse(?:\s+web)?|open\s+browser)\s+/i, "") }
                : /^TOOL:\s*fetch\s+web\s+(.+)$/i.exec(l)
                  ? { kind: "fetch_web" as const, target: l.replace(/^TOOL:\s*fetch\s+web\s+/i, "") }
                  : /^TOOL:\s*calendar(?:\s+(today|upcoming))?$/i.exec(l)
                    ? { kind: "calendar" as const, target: (/^TOOL:\s*calendar(?:\s+(today|upcoming))?$/i.exec(l)?.[1] ?? "upcoming").toLowerCase() }
                    : /^TOOL:\s*see\s+screen$/i.test(l)
                      ? { kind: "see_screen" as const, target: "active window" }
                      : /^TOOL:\s*screen\s+ui$/i.test(l)
                        ? { kind: "screen_ui" as const, target: "accessibility tree" }
                        : /^TOOL:\s*camera\s+detect$/i.test(l)
                          ? { kind: "camera_detect" as const, target: "live frame" }
                          : /^TOOL:\s*send\s+email\s+(.+)$/i.exec(l)
                            ? { kind: "send_email" as const, target: l.replace(/^TOOL:\s*send\s+email\s+/i, "") }
                            : /^TOOL:\s*files?\s+(.+)$/i.exec(l)
                            ? { kind: "file_op" as const, target: l.replace(/^TOOL:\s*files?\s+/i, "") }
                            : /^TOOL:\s*clipboard(?:\s+(.+))?$/i.exec(l)
                            ? { kind: "clipboard" as const, target: l.replace(/^TOOL:\s*clipboard\s*/i, "") || "read" }
                            : /^TOOL:\s*(?:system\s+)?settings?\s+(.+)$/i.exec(l)
                              ? { kind: "system_setting" as const, target: l.replace(/^TOOL:\s*(?:system\s+)?settings?\s+/i, "") }
                              : null;
    if (tl) {
      if (done && tools.length < MAX_TOOLS_PER_REPLY) {
        const next: TurnTool = {
          kind: tl.kind,
          target: cleanToolTarget(tl.kind, tl.target),
          state: "ask",
        };
        if (!tools.some((t) => t.kind === next.kind && t.target === next.target)) tools.push(next);
      }
      return;
    }
    const m =
      /^ACTION:\s*open\s+(app|url|file|folder|settings)\s+(.+)$/i.exec(l) ??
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
    if (/^(?:ACTION|PLAN|TOOL):/i.test(l)) return;
    if (
      !done &&
      i === lines.length - 1 &&
      l &&
      (("ACTION:".startsWith(l.toUpperCase().slice(0, 7)) && l.length <= 7) ||
        ("PLAN:".startsWith(l.toUpperCase().slice(0, 5)) && l.length <= 5) ||
        ("TOOL:".startsWith(l.toUpperCase().slice(0, 5)) && l.length <= 5))
    ) {
      return;
    }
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
  const reasoning = thinkParts.join("\n\n").trim() || undefined;
  return {
    text: kept.join("\n").trim(),
    ...(reasoning ? { reasoning } : {}),
    ...(plan.length ? { plan } : {}),
    ...(tools.length ? { tool: tools[0], tools } : {}),
    ...(action ? { action } : {}),
  };
}

/** Splits consecutive `ACTION:` lines (1 to 8 confirmed steps) off a reply. */
export function splitAction(text: string, done: boolean): { text: string; action?: TurnAction } {
  const { text: clean, action } = splitReply(text, done);
  return { text: clean, action };
}

/** Nexo handles every user turn directly. */
export function responders(_text: string): Agent[] {
  return ["Nexo"];
}

/** History from Nexo's point of view: Nexo's own replies are "assistant",
 *  the user's messages (and attached context) are "user". */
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

/** `onSaved` runs after an exchange wrote something to memory; `onText` gets
 *  each reply's text as it streams (`done` once complete), e.g. to speak it. */
export function useConversation(
  onSaved?: (written: number) => void,
  onText?: (agent: Agent, id: number, text: string, done: boolean) => void,
) {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [speaking, setSpeaking] = useState<Agent | null>(null);
  const [waiting, setWaiting] = useState<Agent | null>(null);
  const [activeBrain, setActiveBrain] = useState<string | null>(null);
  const busy = useRef(false);
  const [sending, setSending] = useState(false);
  const textSink = useRef(onText);
  textSink.current = onText;
  const nextId = useRef(1);
  const log = useRef<Turn[]>([]);

  const commit = (next: Turn[]) => {
    log.current = next;
    setTurns(next);
  };
  const patch = (id: number, p: Partial<Turn>) =>
    commit(log.current.map((t) => (t.id === id ? { ...t, ...p } : t)));

  const send = useCallback(async (text: string, context?: Turn["context"], opts?: { internal?: boolean }) => {
    const msg = text.trim();
    if (!msg || busy.current) return;
    busy.current = true;
    setSending(true);
    const internal = opts?.internal === true;
    commit([
      ...log.current,
      { id: nextId.current++, who: "You", text: msg, context, ...(internal ? { internal: true } : {}) },
    ]);
    const replies: { agent: Agent; text: string }[] = [];
    const agent: Agent = "Nexo";
    try {
      const history = historyFor(agent, log.current);
      if (history.length) {
        const id = nextId.current++;
        commit([...log.current, { id, who: agent, text: "", streaming: true }]);
        setWaiting(agent);
        let acc = "";
        try {
          const full = await ipc.agentReply(agent, history, (e) => {
            if (e.kind === "start") {
              setActiveBrain(e.brain);
              patch(id, { brain: e.brain, remembered: e.remembered, note: e.note ?? undefined });
            } else {
              acc += e.text;
              setWaiting(null);
              setSpeaking(agent);
              const parsed = splitReply(acc, false);
              patch(id, { text: parsed.text, reasoning: parsed.reasoning, plan: parsed.plan });
              if (parsed.text) textSink.current?.(agent, id, parsed.text, false);
            }
          });
          if (full === null) {
            patch(id, { streaming: false, error: "Replies need the desktop app." });
          } else {
            const parsed = splitReply(full, true);
            patch(id, {
              text: parsed.text,
              reasoning: parsed.reasoning,
              plan: parsed.plan,
              tools: parsed.tools,
              streaming: false,
              action: parsed.action,
            });
            textSink.current?.(agent, id, parsed.text, true);
            if (parsed.text.trim()) replies.push({ agent, text: parsed.text });
          }
        } catch (err) {
          patch(id, { streaming: false, text: acc, error: String(err) });
          textSink.current?.(agent, id, acc, true);
        } finally {
          setWaiting(null);
          setSpeaking(null);
          setActiveBrain(null);
        }
      }
      // Agent steps (tool results handed back) are not the user's words: never
      // remember or learn from them.
      if (internal) return;
      // Explicit "remember that …" facts are kept always; the exchange only
      // unless the user turned off "Remember our conversations" (on by default, M99).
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
      setSending(false);
    }
  }, [onSaved]);

  const stop = useCallback(() => {
    void ipc.brainStop();
  }, []);

  const clear = useCallback(() => {
    if (!busy.current) commit([]);
  }, []);

  /** Records what happened to an offered action (shown in the conversation). */
  const settle = useCallback((id: number, action: TurnAction) => patch(id, { action }), []);
  const settleTool = useCallback(
    (id: number, index: number, tool: TurnTool) =>
      commit(
        log.current.map((t) =>
          t.id === id && t.tools ? { ...t, tools: t.tools.map((x, i) => (i === index ? tool : x)) } : t,
        ),
      ),
    [],
  );

  return { turns, send, stop, clear, settle, settleTool, speaking, waiting, activeBrain, busy: sending || speaking !== null || waiting !== null };
}
