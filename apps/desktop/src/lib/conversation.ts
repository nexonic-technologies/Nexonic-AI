/** The conversation with Nexo: real replies from the chosen brain,
 *  streamed into the panel. Nothing is generated here. */

import { useCallback, useRef, useState } from "react";
import { ipc, type AfterLook, type ChatTurn, type ToolOutput } from "./ipc";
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
  | "undo"
  | "show"
  | "email"
  | "page"
  | "goal"
  | "remind"
  | "schedule"
  | "reminders"
  | "watch";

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
  /** The answer ended at the length limit, not because it was finished. */
  cut?: boolean;
  /** The TOOL: and ACTION: lines of the reply, so Nexo sees later what it did. */
  steps?: string;
  error?: string;
  streaming?: boolean;
  /** Something Nexo offered to open on the Mac; runs only when the user confirms. */
  action?: TurnAction;
}

export type StepKind = "app" | "url" | "file" | "folder" | "settings" | "type" | "press" | "click" | "double" | "right" | "scroll" | "wait";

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
  /** The app as it looked once the steps were done (while Nexo is operating). */
  after?: AfterLook;
}

/** How many `|` parts come before the free text of a tool that takes one: an email, a file, the
 *  clipboard. That text may have several lines and may contain `|` itself. */
function beforeText(kind: ToolKind, raw: string): number | null {
  const verb = raw.split("|")[0]!.trim().toLowerCase().replace(/[ -]/g, "_");
  if (kind === "send_email") return 2;
  if (kind === "file_op") return /^(write_file|create_file|new_file|write|append_file|append)$/.test(verb) ? 2 : null;
  if (kind === "clipboard") return /^(write|set|copy)$/.test(verb) ? 1 : null;
  return null;
}

/** A text as it was meant: without the code fence or the quotes around the whole of it. */
function freeText(raw: string): string {
  const t = raw.replace(/^[ \t]+/, "").replace(/\s+$/, "").replace(/^\n/, "");
  if (t.startsWith("```")) return t.replace(/^```.*(?:\n|$)/, "").replace(/```$/, "").replace(/\s+$/, "");
  const whole = /^(?:<([^<>]*)>|"([^"]*)"|“([^“”]*)”)$/s.exec(t);
  return whole ? (whole[1] ?? whole[2] ?? whole[3] ?? "").trim() : t;
}

/** Tools that take one thing: a question, a path or an address. */
const ONE_PART = new Set<ToolKind>(["read_file", "list_folder", "find_file", "fetch_web", "web_search", "search_files", "research", "email"]);

/** Models often copy the `<placeholder>` brackets or quotes from the prompt into each part, e.g.
 * `<alex@x.com> | <Hi> | <Body>`. They are taken off per part; free text stays as it is. */
export function cleanToolTarget(kind: TurnTool["kind"], raw: string): string {
  // Connected-app tools carry JSON arguments: keep them exactly.
  if (kind === "mcp") return raw.trim();
  const strip = (v: string) => v.trim().replace(/^["'<“]+|["'>”]+$/g, "").trim();
  const heads = beforeText(kind, raw);
  // "web search routers." is a sentence; in "remind … | Call Ali." the dot belongs to the text.
  if (ONE_PART.has(kind)) return strip(raw.trim().replace(/\.$/, ""));
  if (heads === null) return raw.split("|").map(strip).join(" | ");
  const parts = raw.split("|");
  const text = parts.slice(heads).join("|");
  return [...parts.slice(0, heads).map(strip), ...(text.trim() ? [freeText(text)] : [])].join(" | ");
}

/** What may follow `TOOL:` and which tool it is; the first match wins. `target` stands in when the
 *  words after it carry nothing (or are not used). */
const TOOL_LINES: [RegExp, ToolKind, string?][] = [
  [/^mcp\s+(.+)$/i, "mcp"],
  [/^research\s+(.+)$/i, "research"],
  [/^undo(?:\s+(?:last|that|it))?$/i, "undo", "last"],
  [/^show\s+(.+)$/i, "show"],
  [/^search\s+(?:my\s+)?(?:files|documents|docs)\s+(.+)$/i, "search_files"],
  [/^browser\s+(.+)$/i, "browser"],
  [/^document\s+(.+)$/i, "document"],
  [/^sheet\s+(.+)$/i, "sheet"],
  [/^read\s+file\s+(.+)$/i, "read_file"],
  [/^list\s+folder\s+(.+)$/i, "list_folder"],
  [/^find\s+files?\s+(.+)$/i, "find_file"],
  [/^web\s+search\s+(.+)$/i, "web_search"],
  [/^web\s+find\s+(.+)$/i, "web_find"],
  [/^(?:browse(?:\s+web)?|open\s+browser)\s+(.+)$/i, "browse_web"],
  [/^fetch\s+web\s+(.+)$/i, "fetch_web"],
  [/^email(?:\s+(.+))?$/i, "email", "inbox"],
  [/^page(?:\s+(.+))?$/i, "page", "read"],
  [/^goal\s+(.+)$/i, "goal"],
  [/^reminders(?:\s+(.+))?$/i, "reminders", "list"],
  [/^remind(?:er|\s+me)?\s+(.+)$/i, "remind"],
  [/^schedule\s+(.+)$/i, "schedule"],
  [/^watch\s+(.+)$/i, "watch"],
  [/^calendar(?:\s+(today|upcoming))?$/i, "calendar", "upcoming"],
  [/^see\s+screen$/i, "see_screen", "active window"],
  [/^screen\s+ui$/i, "screen_ui", "accessibility tree"],
  [/^camera\s+detect$/i, "camera_detect", "live frame"],
  [/^send\s+email\s+(.+)$/i, "send_email"],
  [/^files?\s+(.+)$/i, "file_op"],
  [/^clipboard(?:\s+(.+))?$/i, "clipboard", "read"],
  [/^(?:system\s+)?settings?\s+(.+)$/i, "system_setting"],
];

/** A line without the list marks, bold or code marks some models put around a step. `dressed`: there
 *  were any; then only capital `TOOL:` counts, as "- Tool: a hammer" is prose. */
function plainLine(line: string): { l: string; dressed: boolean } {
  const full = line.trim();
  let l = full.replace(/^[>\s]+/, "").replace(/^(?:[-*•]|\d{1,2}[.)])\s+/, "");
  const inner = l.replace(/^[*`]+/, "");
  if (inner.length < l.length) l = inner.replace(/[*`]+$/, "").trimEnd();
  return { l, dressed: l.length < full.length };
}

/** Whether the line is one of Nexo's steps, in capitals as the instructions have them:
 *  "Action: call Ali" in an answer is something to read. */
const isStep = (line: string) => /^(?:ACTION|PLAN|TOOL):/.test(plainLine(line).l);

/** `TOOL: web search routers` → the tool and what it should work on; null for any other line. */
export function readToolLine(line: string): { kind: ToolKind; target: string } | null {
  const { l, dressed } = plainLine(line);
  const said = (dressed ? /^TOOL:\**\s*(.+)$/ : /^TOOL:\s*(.+)$/i).exec(l)?.[1]?.trim();
  if (!said) return null;
  for (const [re, kind, target = ""] of TOOL_LINES) {
    const m = re.exec(said);
    if (m) return { kind, target: kind === "calendar" ? (m[1] ?? target).toLowerCase() : (m[1] ?? target) };
  }
  return null;
}

/** Whether `{…}` still has to go on in the next line. */
function openJson(raw: string): boolean {
  const bare = raw.replace(/"(?:\\.|[^"\\])*"/g, "");
  return (bare.match(/[{[]/g)?.length ?? 0) > (bare.match(/[}\]]/g)?.length ?? 0);
}

/** The lines below a tool line that belong to it: the text of an email or a file, or the rest of
 *  the arguments for a connected app. (agent.rs does the same; both use tests/tool-lines.json.) */
function withItsText(kind: ToolKind, first: string, lines: readonly string[], from: number): { raw: string; next: number } {
  let raw = first;
  let i = from;
  if (kind === "mcp") {
    while (openJson(raw) && i < lines.length && !isStep(lines[i]!)) raw += `\n${lines[i++]}`;
    return { raw, next: i };
  }
  const heads = beforeText(kind, raw);
  const parts = raw.split("|");
  if (heads === null || parts.length < heads) return { raw, next: i };
  const fenced = parts.slice(heads).join("|").trimStart().startsWith("```");
  if (parts.length === heads) raw += " | ";
  while (i < lines.length && (fenced || !isStep(lines[i]!))) {
    raw += `\n${lines[i++]}`;
    if (fenced && lines[i - 1]!.trim() === "```") break;
  }
  return { raw, next: i };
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
  steps?: string;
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
  const said: string[] = [];
  const plan: PlanStep[] = [];
  const tools: TurnTool[] = [];
  const steps: WorkflowStepItem[] = [];
  const kept: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!;
    const l = plainLine(line).l;
    const p = /^PLAN:\**\s*(.+)$/.exec(l);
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
      continue;
    }
    const tl = readToolLine(line);
    if (tl) {
      const from = i;
      const { raw, next: after } = withItsText(tl.kind, tl.target, lines, i + 1);
      i = after - 1;
      said.push(...lines.slice(from, after));
      if (done && tools.length < MAX_TOOLS_PER_REPLY) {
        const next: TurnTool = {
          kind: tl.kind,
          target: cleanToolTarget(tl.kind, raw),
          state: "ask",
        };
        if (!tools.some((t) => t.kind === next.kind && t.target === next.target)) tools.push(next);
      }
      continue;
    }
    const m =
      /^ACTION:\**\s*open\s+(app|url|file|folder|settings)\s+(.+)$/i.exec(l) ??
      /^ACTION:\**\s*(type|press|double|right|click|scroll|wait)(?:[\s-]?click)?\s+(.+)$/i.exec(l);
    if (m) {
      said.push(line);
      if (steps.length < 8) {
        const kind = m[1]!.toLowerCase() as StepKind;
        const target =
          kind === "type"
            ? m[2]!.trim().replace(/^["“](.*)["”]$/s, "$1")
            : m[2]!.trim().replace(/^["'<“]|["'>.”]$/g, "");
        steps.push({ kind, target, state: "ask" });
      }
      continue;
    }
    if (isStep(line)) continue;
    if (
      !done &&
      i === lines.length - 1 &&
      l &&
      (("ACTION:".startsWith(l.toUpperCase().slice(0, 7)) && l.length <= 7) ||
        ("PLAN:".startsWith(l.toUpperCase().slice(0, 5)) && l.length <= 5) ||
        ("TOOL:".startsWith(l.toUpperCase().slice(0, 5)) && l.length <= 5))
    ) {
      continue;
    }
    // A code block that held only steps is empty now.
    if (l === "" && line.trim() === "```" && kept[kept.length - 1]?.trimStart().startsWith("```")) {
      kept[kept.length - 1] = "";
      continue;
    }
    kept.push(line);
  }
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
    ...(done && said.length ? { steps: said.join("\n") } : {}),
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
    .filter((t) => (t.text.trim() || t.steps || t.context?.image) && !t.error)
    // How much of it fits is decided where the brain is known (brain.rs).
    .slice(-60)
    .map((t): ChatTurn =>
      t.who === agent
        ? { role: "assistant", content: [t.text, t.steps].filter((x) => x?.trim()).join("\n") }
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

  const send = useCallback(async (text: string, context?: Turn["context"], opts?: { internal?: boolean; working?: boolean }) => {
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
            } else if (e.kind === "cut") {
              patch(id, { cut: true });
            } else {
              acc += e.text;
              setWaiting(null);
              setSpeaking(agent);
              const parsed = splitReply(acc, false);
              patch(id, { text: parsed.text, reasoning: parsed.reasoning, plan: parsed.plan });
              if (parsed.text) textSink.current?.(agent, id, parsed.text, false);
            }
          }, opts?.working);
          if (full === null) {
            patch(id, { streaming: false, error: "Replies need the desktop app." });
          } else {
            const parsed = splitReply(full, true);
            patch(id, {
              text: parsed.text,
              reasoning: parsed.reasoning,
              plan: parsed.plan,
              tools: parsed.tools,
              steps: parsed.steps,
              streaming: false,
              action: parsed.action,
              // Some brains think and then say nothing.
              ...(!parsed.text && !parsed.tools && !parsed.action ? { error: "No answer came, only thoughts. Ask again, or pick another brain in Intelligence." } : {}),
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

  /** Goes on with a saved conversation. False while a reply is being written. */
  const open = useCallback((saved: Turn[]): boolean => {
    if (busy.current) return false;
    nextId.current = Math.max(nextId.current, ...saved.map((t) => t.id + 1));
    commit(saved);
    return true;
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

  return { turns, send, stop, clear, open, settle, settleTool, speaking, waiting, activeBrain, busy: sending || speaking !== null || waiting !== null };
}
