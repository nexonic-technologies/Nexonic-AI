/** What Nexo offered to do on the computer: one step or several in a row.
 *  Nothing runs until you confirm. In Watch / Agent mode the steps run on their own, except the
 *  ones that send, buy, delete or sign in: those wait for your OK (checked again in the app). */

import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { inDesktop, ipc, type AfterLook } from "../lib/ipc";
import type { StepKind, TurnAction, WorkflowStepItem } from "../lib/conversation";
import { describeStep, opens, stepWords, useRemoteAnswer } from "../lib/answers";

export function ActionChip({ who, action, onSettle, onRunAction, onHeld, watch = false, paused = false }: {
  who: string;
  action: TurnAction;
  onSettle: (a: TurnAction) => void;
  onRunAction?: () => (succeeded?: boolean) => void;
  /** A step waits for your OK (true), or no longer does. */
  onHeld?: (held: boolean) => void;
  /** Watch mode: run safe steps without a click. */
  watch?: boolean;
  /** You took the mouse: wait until you let Nexo go on. */
  paused?: boolean;
}) {
  const single = action.kind !== "workflow";
  const steps: WorkflowStepItem[] = action.steps ?? [{ kind: action.kind as StepKind, target: action.target, state: action.state, result: action.result }];
  const [busy, setBusy] = useState(false);
  /** Watch mode stopped in front of this step. */
  const [held, setHeld] = useState<number | null>(null);
  const running = useRef(false);
  const latest = useRef({ steps, action, onSettle, onRunAction, onHeld, watch });
  latest.current = { steps, action, onSettle, onRunAction, onHeld, watch };

  /** Hands the new state of the steps up; settled once none is left. */
  const put = useCallback((next: WorkflowStepItem[], stopped: boolean, after?: AfterLook | null) => {
    const { action: a, onSettle: settle } = latest.current;
    const ok = next.filter((s) => s.state === "done").length;
    const failed = next.find((s) => s.state === "failed");
    const left = next.some((s) => s.state === "ask");
    const state: TurnAction["state"] = failed ? "failed" : left && !stopped ? "ask" : ok ? "done" : "declined";
    const only = next[0]!;
    const result = a.kind !== "workflow"
      ? only.result
      : failed ? `${ok}/${next.length} steps · ${failed.result ?? "stopped"}`
        : stopped && left ? `${ok} of ${next.length} steps run before stopping` : `${ok} of ${next.length} steps completed`;
    settle({ ...a, ...(a.kind === "workflow" ? { steps: next } : {}), state, result, ...(after ? { after } : {}) });
  }, []);

  /** Runs `count` waiting steps from the first one. `alone`: without a click (Watch mode). */
  const run = useCallback((count: number, alone: boolean) => {
    const now = latest.current;
    const from = now.steps.findIndex((s) => s.state === "ask");
    if (from < 0 || running.current) return;
    running.current = true;
    setBusy(true);
    const part = now.steps.slice(from, from + count);
    const finish = now.onRunAction?.();
    let ok = false;
    void ipc
      .computerWorkflow(part.map((s) => ({ kind: s.kind === "press" ? "keys" : s.kind, target: s.target })), { alone, look: now.watch })
      .then((r) => {
        if (!r) throw new Error("This needs the desktop app.");
        ok = r.completed > 0;
        const next = now.steps.map((s) => ({ ...s }));
        for (const done of r.steps) {
          const s = next[from + done.index];
          if (s) Object.assign(s, { state: done.ok ? "done" : "failed", result: done.detail });
        }
        const waits = r.needsOk ?? null;
        setHeld(waits === null ? null : from + waits);
        latest.current.onHeld?.(waits !== null);
        // Nothing happened yet (paused, or the first step needs an OK): the steps stay as they are.
        if (r.steps.length) put(next, false, r.after);
        else if (r.stoppedOnError) put(next, true);
      })
      .catch((e) => {
        const next = now.steps.map((s, i) => (i === from ? { ...s, state: "failed" as const, result: String(e) } : s));
        put(next, false);
      })
      .finally(() => {
        running.current = false;
        setBusy(false);
        finish?.(ok);
      });
  }, [put]);

  const waiting = steps.filter((s) => s.state === "ask").length;
  // Watch mode: go on by itself with whatever is left, unless a step waits for you.
  useEffect(() => {
    if (watch && !paused && !busy && held === null && action.state === "ask" && waiting > 0 && inDesktop()) run(waiting, true);
  }, [action.state, busy, held, paused, run, waiting, watch]);

  const allow = (count: number) => {
    setHeld(null);
    onHeld?.(false);
    run(count, false);
  };
  const decline = () => {
    if (busy) return;
    setHeld(null);
    onHeld?.(false);
    if (single) onSettle({ ...action, state: "declined" });
    else put(steps.map((s) => (s.state === "ask" ? { ...s, state: "declined" as const } : s)), true);
  };
  const first = action.state === "ask" ? steps.find((s) => s.state === "ask") : undefined;
  useRemoteAnswer(first ? describeStep(first) : null, (ok) => (ok ? allow(1) : decline()));

  if (action.state !== "ask" || !waiting) {
    const said = action.state === "done"
      ? single && opens(action.kind as StepKind) ? `Opened ${action.result ?? action.target}` : action.result ?? "Done"
      : action.state === "declined" ? action.result ?? "You said no, so nothing was done" : action.result;
    return (
      <small className={`action-chip settled ${action.state}`}>
        <Icon name={action.state === "done" ? "check" : "x"} size={11} />
        {said}
      </small>
    );
  }

  const at = steps.findIndex((s) => s.state === "ask");
  const next = steps[at]!;
  const note = held === at ? " · This step needs your OK." : paused ? " · Paused." : "";
  if (single) {
    const [verb, object] = stepWords(next);
    return (
      <div className="action-chip" role="group" aria-label={`${who} asks to ${verb.toLowerCase()} ${object}`}>
        <Icon name="external" size={13} />
        <span>{verb} <b>{object}</b>{opens(next.kind) || next.kind === "wait" ? "?" : " in the app you were using?"}{note && <small className="muted">{note}</small>}</span>
        <button className="primary-btn" disabled={busy} onClick={() => allow(1)}>{busy ? "Working…" : next.kind === "type" ? "Type it" : verb.split(" ")[0]}</button>
        <button className="secondary" disabled={busy} onClick={decline}>No</button>
      </div>
    );
  }
  return (
    <div className="action-chip workflow-chip" role="group" aria-label={`${who} proposed ${steps.length} steps`}>
      <div className="wf-head">
        <Icon name="play" size={13} />
        <b>{steps.length} steps</b>
        <small>{steps.filter((s) => s.state === "done").length} / {steps.length} done{note}</small>
      </div>
      <ol className="wf-steps">
        {steps.map((s, i) => (
          <li key={`${i}-${s.kind}-${s.target}`} className={s.state}>
            <span>{i + 1}. {describeStep(s)}</span>
            {s.result && s.state !== "ask" && <small>{s.result}</small>}
          </li>
        ))}
      </ol>
      <div className="wf-actions">
        <button className="primary-btn" disabled={busy} onClick={() => allow(1)}>{busy ? "Working…" : `Run step ${at + 1}`}</button>
        {waiting > 1 && !watch && <button className="secondary" disabled={busy} onClick={() => allow(waiting)}>Run all ({waiting})</button>}
        <button className="secondary" disabled={busy} onClick={decline}>Stop</button>
      </div>
    </div>
  );
}
