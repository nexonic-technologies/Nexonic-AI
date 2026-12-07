/** What Nexo offered to run on the Mac (single step or M32 workflow).
 *  Nothing runs until the user confirms; per-step outcomes stay in the conversation. */

import { useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { inDesktop, ipc, type WorkflowStep } from "../lib/ipc";
import type { StepKind, TurnAction, WorkflowStepItem } from "../lib/conversation";

const OPEN: Partial<Record<StepKind, string>> = { app: "the app", url: "the website", file: "the file", folder: "the folder", settings: "settings:" };

/** Short readable description of a single action or step. */
export function describeStep(a: Pick<WorkflowStepItem, "kind" | "target">) {
  if (a.kind === "type") return `Type “${a.target.length > 80 ? `${a.target.slice(0, 80)}…` : a.target}”`;
  if (a.kind === "press") return `Press ${a.target}`;
  if (a.kind === "click") return `Click ${a.target}`;
  if (a.kind === "wait") return `Pause ${a.target}ms`;
  return `Open ${OPEN[a.kind] ?? a.kind} ${a.target}`;
}

function ask(a: Pick<WorkflowStepItem, "kind" | "target">) {
  if (a.kind === "type") return <>Type <b>“{a.target.length > 120 ? `${a.target.slice(0, 120)}…` : a.target}”</b> in the app you were using?</>;
  if (a.kind === "press") return <>Press <b>{a.target}</b> in the app you were using?</>;
  if (a.kind === "click") return <>Click <b>{a.target}</b> in the app you were using?</>;
  if (a.kind === "wait") return <>Pause <b>{a.target}ms</b>?</>;
  return <>Open {OPEN[a.kind]} <b>{a.target}</b>?</>;
}

function runSingleStep(kind: StepKind, target: string): Promise<string | null> {
  if (kind === "wait") {
    const ms = Math.min(3000, Math.max(100, Number.parseInt(target, 10) || 300));
    return new Promise((resolve) => window.setTimeout(() => resolve(`Paused ${ms}ms`), ms));
  }
  if (kind === "type" || kind === "press" || kind === "click") {
    return ipc.computerAct(kind === "press" ? "keys" : kind, target);
  }
  return ipc.computerOpen(kind, target);
}

export function ActionChip({ who, action, onSettle, onOpened, onRunAction, watch = false }: {
  who: string;
  action: TurnAction;
  onSettle: (a: TurnAction) => void;
  onOpened?: (what: string) => void;
  onRunAction?: () => (succeeded?: boolean) => void;
  /** M91 Watch mode: run safe single steps without a click (high-impact ones still ask). */
  watch?: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [held, setHeld] = useState<string | null>(null);
  const autoTried = useRef(false);
  const runRef = useRef<(() => void) | null>(null);
  // M91 Watch mode: safe single steps run on their own; high-impact ones wait.
  useEffect(() => {
    if (!watch || action.kind === "workflow" || action.state !== "ask" || autoTried.current || !inDesktop()) return;
    autoTried.current = true;
    void ipc
      .rulesPreflight("interactive", action.kind, action.target, "")
      .then((v) => {
        if (!v) return;
        if (v.verdict === "deny") onSettle({ ...action, state: "declined", result: v.reason });
        else if (v.highImpact) setHeld("This step needs your OK.");
        else runRef.current?.();
      })
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [watch, action.state]);

  if (action.kind === "workflow" && action.steps) {
    const steps = action.steps;
    const nextIdx = steps.findIndex((s) => s.state === "ask");
    const doneCount = steps.filter((s) => s.state === "done").length;

    const finishWorkflow = (updated: WorkflowStepItem[], forcedState?: TurnAction["state"], summary?: string) => {
      const hasAsk = updated.some((s) => s.state === "ask");
      const anyFailed = updated.some((s) => s.state === "failed");
      const allDone = updated.every((s) => s.state === "done");
      const nextState: TurnAction["state"] = forcedState
        ?? (hasAsk ? "ask" : anyFailed ? "failed" : allDone ? "done" : "declined");
      const okCount = updated.filter((s) => s.state === "done").length;
      const result = summary ?? `${okCount} of ${updated.length} steps completed`;
      onSettle({ ...action, steps: updated, state: nextState, result });
    };

    const runNext = () => {
      if (nextIdx < 0 || busy) return;
      const step = steps[nextIdx]!;
      const finish = onRunAction?.();
      let ok = false;
      setBusy(true);
      runSingleStep(step.kind, step.target)
        .then((what) => {
          ok = true;
          const updated = steps.map((s, idx) => idx === nextIdx ? { ...s, state: "done" as const, result: what ?? s.target } : s);
          if (what) onOpened?.(what);
          finishWorkflow(updated);
        })
        .catch((e) => {
          const updated = steps.map((s, idx) => idx === nextIdx ? { ...s, state: "failed" as const, result: String(e) } : s);
          finishWorkflow(updated, "failed", String(e));
        })
        .finally(() => { setBusy(false); finish?.(ok); });
    };

    const runAll = () => {
      if (nextIdx < 0 || busy) return;
      const finish = onRunAction?.();
      let ok = false;
      setBusy(true);
      const pendingIndices = steps.map((s, idx) => (s.state === "ask" ? idx : -1)).filter((idx) => idx >= 0);
      const payload: WorkflowStep[] = pendingIndices.map((idx) => ({
        kind: steps[idx]!.kind === "press" ? "keys" : steps[idx]!.kind,
        target: steps[idx]!.target,
      }));
      ipc.computerWorkflow(payload)
        .then((report) => {
          if (!report) throw new Error("Running multi-step workflows needs the desktop app.");
          ok = report.completed > 0;
          const updated = [...steps];
          report.steps.forEach((r) => {
            const targetIdx = pendingIndices[r.index];
            if (targetIdx !== undefined && updated[targetIdx]) {
              updated[targetIdx] = {
                ...updated[targetIdx]!,
                state: r.ok ? "done" : "failed",
                result: r.detail,
              };
              if (r.ok) onOpened?.(r.detail);
            }
          });
          if (report.stoppedOnError) {
            const firstErr = report.steps.find((s) => !s.ok)?.detail ?? "Workflow stopped";
            finishWorkflow(updated, "failed", `${report.completed}/${report.total} steps · ${firstErr}`);
          } else {
            finishWorkflow(updated);
          }
        })
        .catch((e) => {
          const updated = steps.map((s, idx) => idx === nextIdx ? { ...s, state: "failed" as const, result: String(e) } : s);
          finishWorkflow(updated, "failed", String(e));
        })
        .finally(() => { setBusy(false); finish?.(ok); });
    };

    const declineAll = () => {
      if (busy) return;
      const updated = steps.map((s) => (s.state === "ask" ? { ...s, state: "declined" as const } : s));
      const okCount = updated.filter((s) => s.state === "done").length;
      finishWorkflow(updated, okCount > 0 ? "done" : "declined", okCount > 0 ? `${okCount} of ${updated.length} steps run before stopping` : "You said no, so nothing was done");
    };

    if (action.state === "ask" && nextIdx >= 0) {
      const remaining = steps.filter((s) => s.state === "ask").length;
      return (
        <div className="action-chip workflow-chip" role="group" aria-label={`${who} proposed a ${steps.length}-step workflow`}>
          <div className="wf-head">
            <Icon name="play" size={13} />
            <b>{steps.length}-step workflow</b>
            <small>{doneCount} / {steps.length} done</small>
          </div>
          <ol className="wf-steps">
            {steps.map((s, idx) => (
              <li key={`${idx}-${s.kind}-${s.target}`} className={s.state}>
                <span>{idx + 1}. {describeStep(s)}</span>
                {s.result && s.state !== "ask" && <small>{s.result}</small>}
              </li>
            ))}
          </ol>
          <div className="wf-actions">
            <button className="primary-btn" disabled={busy} onClick={runNext}>
              {busy ? "Running…" : `Run step ${nextIdx + 1}`}
            </button>
            {remaining > 1 && (
              <button className="secondary" disabled={busy} onClick={runAll}>
                Run all ({remaining})
              </button>
            )}
            <button className="secondary" disabled={busy} onClick={declineAll}>Stop</button>
          </div>
        </div>
      );
    }

    return (
      <small className={`action-chip settled ${action.state}`}>
        <Icon name={action.state === "done" ? "check" : "x"} size={11} />
        {action.result ?? "Workflow finished"}
      </small>
    );
  }

  const single = action as WorkflowStepItem;
  const run = () => {
    if (busy) return;
    const finish = onRunAction?.();
    let ok = false;
    setBusy(true);
    runSingleStep(single.kind, single.target)
      .then((what) => { ok = true; onSettle({ ...action, state: "done", result: what ?? action.target }); if (what) onOpened?.(what); })
      .catch((e) => onSettle({ ...action, state: "failed", result: String(e) }))
      .finally(() => { setBusy(false); finish?.(ok); });
  };
  runRef.current = run;
  if (action.state === "ask") {
    return (
      <div className="action-chip" role="group" aria-label={`${who} asks to ${single.kind === "press" ? "press" : single.kind === "type" ? "type" : single.kind === "click" ? "click" : "open"} ${single.target}`}>
        <Icon name="external" size={13} />
        <span>{ask(single)}{held && <small className="muted"> · {held}</small>}</span>
        <button className="primary-btn" disabled={busy} onClick={run}>{single.kind === "type" ? "Type it" : single.kind === "press" ? "Press" : single.kind === "click" ? "Click" : single.kind === "wait" ? "Pause" : "Open"}</button>
        <button className="secondary" onClick={() => onSettle({ ...action, state: "declined" })}>No</button>
      </div>
    );
  }
  return (
    <small className={`action-chip settled ${action.state}`}>
      <Icon name={action.state === "done" ? "check" : "x"} size={11} />
      {action.state === "done"
        ? (["type", "press", "click", "wait"].includes(single.kind) ? action.result ?? "Done" : `Opened ${action.result ?? single.target}`)
        : action.state === "declined" ? "You said no, so nothing was done" : action.result}
    </small>
  );
}
