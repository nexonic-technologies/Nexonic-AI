import { useCallback, useRef, useState } from "react";
import type { Turn, TurnTool } from "./conversation";
import { AgentChain, batchResult, continuationPrompt } from "./agent";

type Sender = (text: string, context?: Turn["context"], opts?: { internal?: boolean }) => Promise<void>;

/**
 * Drives Nexo's multi-step agent loop on top of `useConversation().send`:
 * `ask` starts a new request (fresh step budget), `continueWith` hands a settled
 * tool batch back to Nexo as an internal step, and `halt` ends automatic steps.
 */
export function useAgentChain(send: Sender) {
  const chain = useRef(new AgentChain());
  const [note, setNote] = useState<string | null>(null);
  const [step, setStep] = useState(0);

  const ask = useCallback(
    (text: string, context?: Turn["context"]) => {
      chain.current.start(text);
      setStep(0);
      setNote(null);
      return send(text, context);
    },
    [send],
  );

  const continueWith = useCallback(
    (tools: TurnTool[], manual: boolean) => {
      const result = batchResult(tools);
      if (!result) return;
      const fresh = chain.current.noteCalls(tools);
      if (manual) {
        void send(continuationPrompt(chain.current.used, chain.current.goal, true), result, { internal: true });
        return;
      }
      if (!fresh) {
        setNote("Nexo asked for the same tool again, so automatic steps stopped here.");
        return;
      }
      const verdict = chain.current.next();
      if (!verdict.ok) {
        setNote(`${verdict.reason} Ask again to keep going.`);
        return;
      }
      setStep(verdict.step);
      void send(continuationPrompt(verdict.step, chain.current.goal, false), result, { internal: true });
    },
    [send],
  );

  const halt = useCallback(() => {
    chain.current.halt();
  }, []);

  return { ask, continueWith, halt, note, step };
}
