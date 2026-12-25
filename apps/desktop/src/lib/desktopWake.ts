/** Fallback handler in the main window when the floating orb is disabled or unavailable. */

import type { Turn } from "./conversation";
import { ipc } from "./ipc";
import { waitingFor } from "./answers";
import {
  briefingContextLabel,
  briefingQuery,
  buildReport,
  collectSteps,
  formatStepList,
  headsUpMessage,
  remoteEnd,
  reportMemoryNote,
} from "./report";

export interface MainWakeCtx {
  brainReady: boolean;
  busy: boolean;
  turnsLen: number;
  aiName: string;
  ask: (text: string, context?: { label: string; text: string }) => Promise<void> | void;
  startVoice: () => void;
  stopVoice: () => void;
  /** Stops what Nexo does right now; false when it did nothing. */
  stopAll: () => boolean;
  speak: (line: string) => void;
  showMain: () => void;
  setNotice: (text: string) => void;
  startRemoteTask: (task: { id: string; goal: string; from: number; at: number }) => void;
}

export async function registerMainWakeListeners(getCtx: () => MainWakeCtx): Promise<(() => void)[]> {
  const { listen: listenAny } = await import("@tauri-apps/api/event");
  // Only what is meant for this window. Without a target, a window also hears what was
  // sent to the orb, and both would answer the same "Hey Nexo".
  const listen = <T,>(event: string, run: (e: { payload: T }) => void) => listenAny<T>(event, run, { target: "main" });
  return Promise.all([
    listen<{ rest: string }>("nexo-wake", (e) => {
      const ctx = getCtx();
      const rest = (e.payload?.rest ?? "").trim();
      ctx.stopVoice();
      ctx.showMain();
      if (rest.split(/\s+/).filter(Boolean).length >= 2) {
        void ctx.ask(rest);
      } else {
        ctx.setNotice(`${ctx.aiName}: Yes? I'm listening.`);
        ctx.startVoice();
      }
    }),
    listen("nexo-talk", () => {
      const ctx = getCtx();
      if (ctx.stopAll()) return;
      ctx.showMain();
      ctx.setNotice(`${ctx.aiName}: Yes? I'm listening.`);
      ctx.startVoice();
    }),
    listen<{ kind: string; context: string }>("nexo-briefing", (e) => {
      const ctx = getCtx();
      ctx.showMain();
      if (!ctx.brainReady) {
        ctx.setNotice("Your briefing is ready, but Nexo needs a brain first: pick one in Intelligence.");
        return;
      }
      void ctx.ask(briefingQuery(e.payload.kind), {
        label: briefingContextLabel(e.payload.kind),
        text: e.payload.context,
      });
    }),
    listen<{ title: string; at: string; minutes: number }>("nexo-headsup", (e) => {
      const ctx = getCtx();
      const line = headsUpMessage(e.payload);
      ctx.setNotice(line);
      ctx.speak(line);
    }),
    listen<{ title: string; text: string }>("goal-news", (e) => getCtx().setNotice(`${e.payload.title}: ${e.payload.text}`)),
    listen<{ id: string; text: string }>("remote-task", (e) => {
      const ctx = getCtx();
      const { id, text } = e.payload;
      ctx.showMain();
      if (!ctx.brainReady) {
        void ipc.remoteReport(id, "failed", [], "Nexo has no brain on the computer yet: pick one in Intelligence.").catch(() => undefined);
        return;
      }
      if (ctx.busy) {
        void ipc.remoteReport(id, "failed", [], "Nexo was busy with another request on the computer. Try again in a moment.").catch(() => undefined);
        return;
      }
      ctx.startRemoteTask({ id, goal: text, from: ctx.turnsLen, at: Date.now() });
      void ctx.ask(text);
    }),
  ]);
}

export function pushRemoteProgress(remoteId: string, turns: Turn[], from: number): void {
  const steps = collectSteps(turns.slice(from));
  const ask = waitingFor(turns.slice(from));
  void ipc.remoteReport(remoteId, ask ? "waiting" : "running", formatStepList(steps), "", ask).catch(() => undefined);
}

export function finishRemoteTask(
  task: { id: string; goal: string; from: number; at: number },
  turns: Turn[],
  memoryOn: boolean | null,
): void {
  const r = buildReport(task.goal, turns.slice(task.from), task.at);
  const end = remoteEnd(r);
  void ipc.remoteReport(task.id, end.state, formatStepList(r.steps), end.outcome).catch(() => undefined);
  if (r.steps.length && memoryOn !== false) {
    void ipc.rememberNote(reportMemoryNote(r), "nexo", "episodic").catch(() => undefined);
  }
}
