// Multi-step agent loop (M87): Nexo may ask for several tools in one reply and keep
// going step by step until the user's request is done. Read-only tools continue on
// their own within a per-request step budget; anything that changes the computer or
// sends something (email, settings) still waits for the user's click every time.
import type { TurnTool } from "./conversation";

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
]);

/** True once no tool in the batch is still waiting to run. */
export function batchSettled(tools: readonly TurnTool[]): boolean {
  return tools.length > 0 && tools.every((t) => t.state !== "ask");
}

/** The batch may continue on its own: every tool only reads and none was declined. */
export function batchAutoContinues(tools: readonly TurnTool[]): boolean {
  return (
    batchSettled(tools) &&
    tools.every((t) => AUTO_CONTINUE_TOOLS.has(t.kind) && t.state !== "declined") &&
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

/** Per-request step budget and loop guard. Pure, so it is unit-testable. */
export class AgentChain {
  private steps = 0;
  private seen = new Set<string>();
  goal = "";

  /** A new user message starts a fresh request. */
  start(goal: string): void {
    this.steps = 0;
    this.seen.clear();
    this.goal = goal.trim().slice(0, 400);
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
    if (this.steps >= AGENT_MAX_STEPS) {
      return { ok: false, reason: `Stopped after ${AGENT_MAX_STEPS} automatic steps.` };
    }
    this.steps += 1;
    return { ok: true, step: this.steps };
  }

  /** Emergency or manual stop: no more automatic steps for this request. */
  halt(): void {
    this.steps = AGENT_MAX_STEPS;
  }
}

/** The message that hands tool results back to Nexo for the next step. */
export function continuationPrompt(step: number, goal: string, manual: boolean): string {
  const remaining = Math.max(0, AGENT_MAX_STEPS - step);
  const goalLine = goal ? ` The user's request was: "${goal}".` : "";
  const next =
    remaining > 0
      ? ` If you still need information, ask for it with TOOL: lines (up to ${MAX_TOOLS_PER_REPLY} at once, ${remaining} step${remaining === 1 ? "" : "s"} left); otherwise give the final answer.`
      : " This was the last automatic step: give your best final answer now, without TOOL: lines.";
  return `${manual ? "Here are the tool results." : `Step ${step} of ${AGENT_MAX_STEPS}: here are the tool results.`}${goalLine}${next}`;
}
