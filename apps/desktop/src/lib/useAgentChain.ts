import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Turn, TurnAction, TurnTool } from "./conversation";
import {
  AGENT_MAX_STEPS,
  AgentChain,
  OPERATE_GUIDE,
  WATCH_MAX_STEPS,
  batchResult,
  continuationPrompt,
  steerLine,
  watchPrompt,
} from "./agent";
import { inDesktop, ipc, type HandsEvent } from "./ipc";
import { isStop } from "./voiceConversation";
import { firstLook, wantsHands } from "./workContext";

type Context = Turn["context"];
type Sender = (text: string, context?: Context, opts?: { internal?: boolean; working?: boolean }) => Promise<void>;

/**
 * Drives Nexo's multi-step agent loop on top of `useConversation().send`:
 * `ask` starts a new request (fresh step budget), `continueWith` hands a settled
 * tool batch back to Nexo as an internal step, `continueAfterAction` does the same
 * for steps on the computer (with the app as it looks afterwards), `steer` passes on what you
 * say while Nexo works, and `halt` ends automatic steps.
 */
export function useAgentChain(send: Sender) {
  const chain = useRef(new AgentChain());
  const [note, setNote] = useState<string | null>(null);
  const [step, setStep] = useState(0);
  const [watch, setWatchState] = useState(false);
  const watchRef = useRef(false);
  const [operating, setOperatingState] = useState(false);
  const operatingRef = useRef(false);
  /** You moved the mouse: the next step waits. */
  const [paused, setPausedState] = useState(false);
  const pausedRef = useRef(false);
  const failures = useRef(0);
  /** What you said meanwhile, for the next step. */
  const said = useRef<string[]>([]);
  /** The step that was ready when you took the mouse. */
  const later = useRef<(() => void) | null>(null);
  const rounds = useRef(0);

  const setPaused = useCallback((on: boolean) => {
    pausedRef.current = on;
    setPausedState(on);
  }, []);

  const setOperating = useCallback((on: boolean) => {
    if (operatingRef.current === on) return;
    operatingRef.current = on;
    setOperatingState(on);
    if (!on) {
      later.current = null;
      said.current = [];
      setPaused(false);
    }
    if (inDesktop()) void ipc.handsSession(on).catch(() => undefined);
  }, [setPaused]);

  const stop = useCallback((why: string | null) => {
    chain.current.halt();
    setOperating(false);
    if (why) setNote(why);
  }, [setOperating]);

  const setWatch = useCallback((on: boolean) => {
    watchRef.current = on;
    setWatchState(on);
    if (!on) stop(null);
  }, [stop]);

  const ask = useCallback(
    (text: string, context?: Context) => {
      const watching = watchRef.current;
      chain.current.start(text, watching ? WATCH_MAX_STEPS : AGENT_MAX_STEPS);
      failures.current = 0;
      said.current = [];
      later.current = null;
      setPaused(false);
      setStep(0);
      setNote(null);
      if (!watching) { setOperating(false); return send(text, context); }
      // Watch mode: the operating guide travels with the request (shown as a pill).
      const started = chain.current;
      const round = ++rounds.current;
      const go = (seen?: Context) => {
        // Stopped or asked something else while looking.
        if (rounds.current !== round || !started.active) return Promise.resolve();
        const guided: Context = seen
          ? { ...seen, label: `${seen.label} · Watch mode`, text: `${OPERATE_GUIDE}\n\n${seen.text}` }
          : { label: "Watch mode", text: OPERATE_GUIDE };
        // Together with the question, or the last answer would count as the end of the work.
        setOperating(true);
        return send(text, guided, { working: true });
      };
      // The first look goes along with a task, instead of costing a whole question of its own.
      if (context || !inDesktop() || !wantsHands(text)) return go(context);
      return firstLook().then(go);
    },
    [send, setOperating, setPaused],
  );

  /** Takes one step from the budget and sends the next message, or waits while you have the mouse. */
  const goOn = useCallback(
    (message: (step: number, max: number) => string, context: Context) => {
      const verdict = chain.current.next();
      if (!verdict.ok) {
        stop(`${verdict.reason} Ask again to keep going.`);
        return;
      }
      setStep(verdict.step);
      const go = () => {
        // Stopped, or a new request started, while we were waiting: do nothing.
        if (chain.current.used !== verdict.step) return;
        const words = steerLine(said.current.splice(0));
        void send([message(verdict.step, chain.current.max), words].filter(Boolean).join(" "), context, { internal: true, working: operatingRef.current });
      };
      if (pausedRef.current) later.current = go;
      else go();
    },
    [send, stop],
  );

  /** The picture of the last look, for a brain that can see. */
  const picture = () => ipc.seeLastPicture().catch(() => null);

  const continueWith = useCallback(
    (tools: TurnTool[], manual: boolean) => {
      const base = batchResult(tools);
      if (!base) return;
      // M106: when Nexo looked at the screen, the picture travels with the results,
      // so a brain that can see finds controls that have no readable label.
      const looked = tools.some((t) => t.kind === "see_screen" && t.state === "done");
      void (looked ? picture() : Promise.resolve(null)).then((image) => {
        const result = image ? { ...base, image } : base;
        const fresh = chain.current.noteCalls(tools);
        const goal = chain.current.goal;
        if (manual) {
          void send(continuationPrompt(chain.current.used, goal, true, chain.current.max), result, { internal: true });
        } else if (!fresh && !operatingRef.current) {
          stop("Nexo asked for the same tool again, so automatic steps stopped here.");
        } else {
          goOn((n, max) => continuationPrompt(n, goal, false, max), result);
        }
      });
    },
    [goOn, send, stop],
  );

  /** Watch mode: the steps are done, so go on with the app as it looks now. */
  const continueAfterAction = useCallback(
    (a: TurnAction) => {
      if (!watchRef.current || a.state === "ask" || !chain.current.active) return;
      if (a.state === "declined") {
        stop("You said no, so Nexo stopped operating. Ask again to continue.");
        return;
      }
      if (a.state === "failed" && /emergency stop/i.test(a.result ?? "")) {
        stop("Emergency Stop is on, so Nexo stopped operating.");
        return;
      }
      failures.current = a.state === "failed" ? failures.current + 1 : 0;
      if (failures.current >= 3) {
        stop("Three actions in a row did not work, so Nexo stopped. Check the app and ask again.");
        return;
      }
      const goal = chain.current.goal;
      const step = chain.current.used;
      void (async () => {
        // An app that names few of its controls is easier to understand from a picture.
        const seen = a.after?.sparse && inDesktop() ? await ipc.toolRun("see_screen", "active window", true).catch(() => null) : null;
        const image = seen ? await picture() : null;
        if (chain.current.used !== step || !watchRef.current) return;
        const context: Context = a.after
          ? { label: a.after.title, text: seen && seen.content.length > a.after.text.length ? seen.content : a.after.text, ...(image ? { image } : {}) }
          : { label: "Action result", text: a.result ?? a.target };
        goOn((n, max) => watchPrompt(n, max, goal, a, !!a.after), context);
      })();
    },
    [goOn, stop],
  );

  const resume = useCallback(() => {
    setPaused(false);
    if (inDesktop()) void ipc.handsHold(false, true).catch(() => undefined);
    const next = later.current;
    later.current = null;
    next?.();
  }, [setPaused]);

  /** A step waits for your click: until then the mouse is yours. */
  const hold = useCallback((asking: boolean) => {
    if (operatingRef.current && inDesktop()) void ipc.handsHold(asking, false).catch(() => undefined);
  }, []);

  /** You say something while Nexo works. Returns false when it is not working (then just ask). */
  const steer = useCallback((text: string): boolean => {
    const words = text.trim();
    if (!operatingRef.current || !words) return false;
    if (isStop(words)) {
      stop("Stopped, as you said.");
      if (inDesktop()) void ipc.brainStop().catch(() => undefined);
      return true;
    }
    said.current = [...said.current, words.slice(0, 400)].slice(-4);
    setNote(`Got it: “${words.slice(0, 80)}”`);
    if (pausedRef.current) resume();
    return true;
  }, [resume, stop]);

  // The app says when you take the mouse, press Escape or stop everything.
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let off: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<HandsEvent>("hands", ({ payload }) => {
        if (gone || !operatingRef.current) return;
        if (payload.state === "paused") {
          setPaused(true);
          setNote("You moved the mouse, so Nexo is waiting.");
        } else if (payload.state === "stopping") setNote("Press Esc again to stop.");
        else if (payload.state === "stopped") {
          stop("Stopped with Esc.");
          void ipc.brainStop().catch(() => undefined);
        }
      }).then((u) => { if (gone) u(); else off = u; }),
    ).catch(() => undefined);
    return () => { gone = true; off?.(); };
  }, [setPaused, stop]);
  // Closing a window while it operates must not leave the stop key taken.
  useEffect(() => () => { if (operatingRef.current && inDesktop()) void ipc.handsSession(false).catch(() => undefined); }, []);

  /** Nexo answered without another step: the operation is over. */
  const finish = useCallback(() => setOperating(false), [setOperating]);
  const halt = useCallback(() => stop(null), [stop]);

  return useMemo(
    () => ({ ask, continueWith, continueAfterAction, halt, finish, steer, resume, hold, note, step, watch, setWatch, operating, paused, max: chain.current.max }),
    [ask, continueWith, continueAfterAction, halt, finish, steer, resume, hold, note, step, watch, setWatch, operating, paused],
  );
}
