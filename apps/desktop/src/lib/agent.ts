// Multi-step agent loop (M87): Nexo may ask for several tools in one reply and keep
// going step by step until the user's request is done. Read-only tools continue on
// their own within a per-request step budget; anything that changes the computer or
// sends something (email, settings) still waits for the user's click every time.
import type { TurnAction, TurnTool } from "./conversation";

/** Most automatic tool steps Nexo may take for one user request. */
export const AGENT_MAX_STEPS = 8;

/** Most `TOOL:` lines run from a single reply. */
export const MAX_TOOLS_PER_REPLY = 4;

/** Tools whose results flow back to Nexo without another click (they only read). */
export const AUTO_CONTINUE_TOOLS: ReadonlySet<TurnTool["kind"]> = new Set<TurnTool["kind"]>([
  "read_file",
  "list_folder",
  "find_file",
  "fetch_web",
  "web_search",
  "web_find",
  "browse_web",
  "calendar",
  "see_screen",
  "screen_ui",
  "camera_detect",
  "search_files",
  "research",
]);

/** Browser, document and sheet tools only read when their first word is "read". */
function onlyReads(t: TurnTool): boolean {
  if (AUTO_CONTINUE_TOOLS.has(t.kind)) return true;
  return (t.kind === "browser" || t.kind === "document" || t.kind === "sheet") && /^read\b/i.test(t.target.trim());
}

/** True once no tool in the batch is still waiting to run. */
export function batchSettled(tools: readonly TurnTool[]): boolean {
  return tools.length > 0 && tools.every((t) => t.state !== "ask");
}

/**
 * The batch may continue on its own: every tool only reads and none was declined.
 * While Nexo is operating (Watch / Agent mode) a change you just approved also
 * hands its result back, so the task goes on instead of waiting for another click.
 */
export function batchAutoContinues(tools: readonly TurnTool[], operating = false): boolean {
  return (
    batchSettled(tools) &&
    tools.every((t) => (operating || onlyReads(t)) && t.state !== "declined") &&
    tools.some((t) => t.state === "done")
  );
}

/** One attachment holding every result (and failure) of a batch, in order. */
export function batchResult(tools: readonly TurnTool[]): { label: string; text: string } | null {
  const done = tools.filter((t) => t.state === "done" && t.output);
  if (!done.length) return null;
  const parts = tools.map((t, i) => {
    const head = `[${i + 1}] ${t.output?.title ?? `${t.kind} ${t.target}`}`;
    if (t.state === "done" && t.output) return `${head}\n${t.output.content}`;
    if (t.state === "declined") return `${head}\n(The user skipped this tool.)`;
    return `${head}\n(Failed: ${t.error ?? "unknown error"})`;
  });
  const label =
    done.length === 1 && tools.length === 1
      ? done[0]!.output!.title
      : `${done.length} tool result${done.length === 1 ? "" : "s"}`;
  return { label, text: parts.join("\n\n") };
}

/** Stable key so the same call repeated within one request is caught. */
export function callKey(t: Pick<TurnTool, "kind" | "target">): string {
  return `${t.kind}|${t.target.trim().toLowerCase().replace(/\s+/g, " ")}`;
}

export type StepVerdict =
  | { ok: true; step: number }
  | { ok: false; reason: string };

/** Steps allowed when the user lets Nexo operate apps while they watch (M91). */
export const WATCH_MAX_STEPS = 20;

/** Per-request step budget and loop guard. Pure, so it is unit-testable. */
export class AgentChain {
  private steps = 0;
  private seen = new Set<string>();
  goal = "";
  max = AGENT_MAX_STEPS;

  /** A new user message starts a fresh request. */
  start(goal: string, max = AGENT_MAX_STEPS): void {
    this.steps = 0;
    this.seen.clear();
    this.goal = goal.trim().slice(0, 400);
    this.max = Math.max(1, Math.min(max, WATCH_MAX_STEPS));
  }

  /** Whether a request is in progress (started and not halted). */
  get active(): boolean {
    return this.goal !== "" && this.steps < this.max;
  }

  get used(): number {
    return this.steps;
  }

  /** Records the calls Nexo just asked for; repeated calls never count as progress. */
  noteCalls(tools: readonly TurnTool[]): boolean {
    let fresh = false;
    for (const t of tools) {
      const k = callKey(t);
      if (!this.seen.has(k)) {
        this.seen.add(k);
        fresh = true;
      }
    }
    return fresh;
  }

  /** Whether another automatic step may run, consuming one from the budget. */
  next(): StepVerdict {
    if (this.steps >= this.max) {
      return { ok: false, reason: `Stopped after ${this.max} automatic steps.` };
    }
    this.steps += 1;
    return { ok: true, step: this.steps };
  }

  /** Emergency or manual stop: no more automatic steps for this request. */
  halt(): void {
    this.steps = this.max;
  }
}

/** The message that hands tool results back to Nexo for the next step. */
export function continuationPrompt(step: number, goal: string, manual: boolean, max = AGENT_MAX_STEPS): string {
  const remaining = Math.max(0, max - step);
  const goalLine = goal ? ` The user's request was: "${goal}".` : "";
  const next =
    remaining > 0
      ? ` If you still need information, ask for it with TOOL: lines (up to ${MAX_TOOLS_PER_REPLY} at once, ${remaining} step${remaining === 1 ? "" : "s"} left); otherwise give the final answer.`
      : " This was the last automatic step: give your best final answer now, without TOOL: lines.";
  return `${manual ? "Here are the tool results." : `Step ${step} of ${max}: here are the tool results.`}${goalLine}${next}`;
}

/** How Nexo works when the user lets it operate apps while they watch. */
export const OPERATE_GUIDE = [
  "Agent mode is on: the user lets you operate their computer while they watch, like a live assistant.",
  "If the request is only a question, just answer it (no ACTION). If it is a task, do it yourself:",
  "work one step at a time. Look first (TOOL: screen ui, or TOOL: see screen when you need the picture),",
  "then do exactly ONE action and nothing else: ACTION: open app <name> | ACTION: open url <https://…> |",
  "ACTION: open settings <pane, e.g. displays, sound, bluetooth, wi-fi, keyboard, notifications, privacy> |",
  "ACTION: click <exact visible label> | ACTION: type <text> | ACTION: press <keys, e.g. cmd+l> | ACTION: wait <ms>.",
  "If a control has no readable label, take TOOL: see screen and then ACTION: click at <x>,<y> | <what it is>, using pixel coordinates in that picture.",
  "For simple switches prefer TOOL: setting <dark_mode|volume|brightness|wifi|lock> | <value>.",
  "After each action you are shown the app again. Use labels exactly as they appear on screen.",
  "Stop and ask the user before anything that sends, buys, deletes, signs in or needs a password;",
  "when the task is done, finish with a one-line summary of what you changed, without an ACTION line.",
].join(" ");

/** One line describing what an action did, for the next step. */
export function actionOutcome(a: TurnAction): string {
  const what = a.kind === "workflow" ? `${a.steps?.length ?? 0}-step workflow` : `${a.kind} ${a.target}`;
  if (a.state === "done") return `Action done: ${what}${a.result ? ` → ${a.result}` : ""}.`;
  if (a.state === "declined") return `The user declined the action (${what}).`;
  return `Action failed: ${what}${a.result ? ` → ${a.result}` : ""}.`;
}

/** The message that hands an action's outcome (and a fresh look at the app) back to Nexo. */
export function watchPrompt(step: number, max: number, goal: string, a: TurnAction, sawScreen: boolean): string {
  const remaining = Math.max(0, max - step);
  return [
    `Watch mode step ${step} of ${max}. ${actionOutcome(a)}`,
    goal ? `The user's request was: "${goal}".` : "",
    sawScreen ? "The app as it looks now is attached." : "Look again with TOOL: screen ui if you need to.",
    remaining > 0
      ? "Continue with the next single ACTION, or finish if the task is done."
      : "This was the last step: tell the user where things stand.",
  ]
    .filter(Boolean)
    .join(" ");
}
