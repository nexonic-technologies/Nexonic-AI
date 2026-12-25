/** What waits for your yes or no, in one line, and answers that come from your phone (M115). */

import { useEffect, useRef } from "react";
import type { StepKind, Turn, TurnTool, WorkflowStepItem } from "./conversation";
import { inDesktop } from "./ipc";
import { TOOL_LABEL } from "./toolNames";

type Step = Pick<WorkflowStepItem, "kind" | "target">;

const OPEN: Partial<Record<StepKind, string>> = { app: "the app", url: "the website", file: "the file", folder: "the folder", settings: "settings:" };
const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n)}…` : s);

export const opens = (k: StepKind) => k in OPEN;

/** Verb and object of a step: ["Click", "Save"]. */
export function stepWords(a: Step): [string, string] {
  switch (a.kind) {
    case "type": return ["Type", `“${clip(a.target, 100)}”`];
    case "press": return ["Press", a.target];
    case "click": return ["Click", a.target];
    case "double": return ["Double-click", a.target];
    case "right": return ["Right-click", a.target];
    case "scroll": return ["Scroll", a.target];
    case "wait": return ["Pause", `${a.target}ms`];
    default: return [`Open ${OPEN[a.kind] ?? a.kind}`, a.target];
  }
}

/** Short readable description of a single action or step. */
export const describeStep = (a: Step) => stepWords(a).join(" ");

export const describeTool = (t: Pick<TurnTool, "kind" | "target">) => clip(`${TOOL_LABEL[t.kind]}: ${t.target}`, 390);

/** The first thing in these turns that waits for an OK. */
export function waitingFor(turns: Turn[]): string | undefined {
  for (const t of turns) {
    const tool = t.tools?.find((x) => x.state === "ask");
    if (tool) return describeTool(tool);
    const a = t.action;
    if (a?.state !== "ask") continue;
    const step = a.steps ? a.steps.find((s) => s.state === "ask") : { kind: a.kind as StepKind, target: a.target };
    if (step) return clip(describeStep(step), 390);
  }
  return undefined;
}

/** Calls `onAnswer` when the phone says yes or no to exactly this. */
export function useRemoteAnswer(ask: string | null, onAnswer: (ok: boolean) => void): void {
  const run = useRef(onAnswer);
  run.current = onAnswer;
  useEffect(() => {
    if (!ask || !inDesktop()) return;
    let gone = false;
    let off: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<{ ask: string; ok: boolean }>("remote-answer", ({ payload }) => {
        if (!gone && payload.ask === ask) run.current(payload.ok);
      }).then((u) => { if (gone) u(); else off = u; }),
    ).catch(() => undefined);
    return () => { gone = true; off?.(); };
  }, [ask]);
}
