import { useCallback, useMemo, useRef, useState } from "react";
import type { Turn, TurnAction, TurnTool } from "./conversation";
import {
  AGENT_MAX_STEPS,
  AgentChain,
  OPERATE_GUIDE,
  WATCH_MAX_STEPS,
  batchResult,
  continuationPrompt,
  watchPrompt,
} from "./agent";
import { inDesktop, ipc } from "./ipc";

type Sender = (text: string, context?: Turn["context"], opts?: { internal?: boolean }) => Promise<void>;

/**
 * Drives Nexo's multi-step agent loop on top of `useConversation().send`:
 * `ask` starts a new request (fresh step budget), `continueWith` hands a settled
 * tool batch back to Nexo as an internal step, `continueAfterAction` does the same
 * for clicks/typing in Watch mode (with a fresh look at the app), and `halt` ends
 * automatic steps.
 */
export function useAgentChain(send: Sender) {
  const chain = useRef(new AgentChain());
  const [note, setNote] = useState<string | null>(null);
  const [step, setStep] = useState(0);
  const [watch, setWatchState] = useState(false);
  const watchRef = useRef(false);
  const [operating, setOperating] = useState(false);
  const failures = useRef(0);

  const setWatch = useCallback((on: boolean) => {
    watchRef.current = on;
    setWatchState(on);
    if (!on) {
      chain.current.halt();
      setOperating(false);
    }
  }, []);

  const ask = useCallback(
    (text: string, context?: Turn["context"]) => {
      const watching = watchRef.current;
      chain.current.start(text, watching ? WATCH_MAX_STEPS : AGENT_MAX_STEPS);
      failures.current = 0;
      setStep(0);
      setNote(null);
      setOperating(watching);
      if (!watching) return send(text, context);
      // Watch mode: the operating guide travels with the request (shown as a pill).
      const guided: Turn["context"] = context
        ? { ...context, label: `${context.label} · Watch mode`, text: `${OPERATE_GUIDE}\n\n${context.text}` }
        : { label: "Watch mode", text: OPERATE_GUIDE };
      return send(text, guided);
    },
    [send],
  );

  const continueWith = useCallback(
    (tools: TurnTool[], manual: boolean) => {
      const base = batchResult(tools);
      if (!base) return;
      // M106: when Nexo looked at the screen, the picture travels with the results,
      // so a brain that can see finds controls that have no readable label.
      if (tools.some((t) => t.kind === "see_screen" && t.state === "done")) {
        void ipc.seeLastPicture().then((img) => go(img ? { ...base, image: img } : base)).catch(() => go(base));
      } else {
        go(base);
      }
      function go(result: { label: string; text: string; image?: string }) {
      const fresh = chain.current.noteCalls(tools);
      const max = chain.current.max;
      if (manual) {
        void send(continuationPrompt(chain.current.used, chain.current.goal, true, max), result, { internal: true });
        return;
      }
      if (!fresh) {
        setNote("Nexo asked for the same tool again, so automatic steps stopped here.");
        setOperating(false);
        return;
      }
      const verdict = chain.current.next();
      if (!verdict.ok) {
        setNote(`${verdict.reason} Ask again to keep going.`);
        setOperating(false);
        return;
      }
      setStep(verdict.step);
      void send(continuationPrompt(verdict.step, chain.current.goal, false, max), result, { internal: true });
      }
    },
    [send],
  );

  /** Watch mode: after a click/type/press/open settles, look at the app again and continue. */
  const continueAfterAction = useCallback(
    (a: TurnAction) => {
      if (!watchRef.current || a.state === "ask" || !chain.current.active) return;
      if (a.state === "declined") {
        chain.current.halt();
        setOperating(false);
        setNote("You said no, so Nexo stopped operating. Ask again to continue.");
        return;
      }
      failures.current = a.state === "failed" ? failures.current + 1 : 0;
      if (a.state === "failed" && /emergency stop/i.test(a.result ?? "")) {
        chain.current.halt();
        setOperating(false);
        setNote("Emergency Stop is on, so Nexo stopped operating.");
        return;
      }
      if (failures.current >= 3) {
        chain.current.halt();
        setOperating(false);
        setNote("Three actions in a row did not work, so Nexo stopped. Check the app and ask again.");
        return;
      }
      const verdict = chain.current.next();
      if (!verdict.ok) {
        setNote(`${verdict.reason} Ask again to keep going.`);
        setOperating(false);
        return;
      }
      setStep(verdict.step);
      const goal = chain.current.goal;
      const max = chain.current.max;
      // Give the app a moment to react before looking again.
      void new Promise((r) => window.setTimeout(r, 700))
        .then(() => (inDesktop() ? ipc.toolRun("screen_ui", "accessibility tree", true) : null))
        .catch(() => null)
        .then((screen) => {
          // Stopped, or a new request started, while we were looking: do nothing.
          if (chain.current.used !== verdict.step || !watchRef.current) return;
          const context = screen
            ? { label: screen.title, text: screen.content }
            : { label: "Action result", text: a.result ?? a.target };
          return send(watchPrompt(verdict.step, max, goal, a, !!screen), context, { internal: true });
        });
    },
    [send],
  );

  /** Nexo answered without another step: the operation is over. */
  const finish = useCallback(() => setOperating(false), []);

  const halt = useCallback(() => {
    chain.current.halt();
    setOperating(false);
  }, []);

  return useMemo(
    () => ({ ask, continueWith, continueAfterAction, halt, finish, note, step, watch, setWatch, operating, max: chain.current.max }),
    [ask, continueWith, continueAfterAction, halt, finish, note, step, watch, setWatch, operating],
  );
}
