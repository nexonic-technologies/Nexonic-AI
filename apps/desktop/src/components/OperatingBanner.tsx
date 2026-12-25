/** Shown while Nexo works in your apps: what it is doing, Continue after you had the mouse, Stop. */

import { ai } from "../lib/assistant";
import type { useAgentChain } from "../lib/useAgentChain";

export function OperatingBanner({ agent, onStop, as: Tag = "div", className, buttonClass = "secondary" }: {
  agent: Pick<ReturnType<typeof useAgentChain>, "operating" | "paused" | "step" | "max" | "resume">;
  onStop: () => void;
  as?: "div" | "li";
  className: string;
  buttonClass?: string;
}) {
  if (!agent.operating) return null;
  return (
    <Tag className={className} role="status">
      <span className="dot" />
      <small>
        {agent.paused
          ? `You have the mouse. ${ai()} waits.`
          : `${ai()} is operating your computer · step ${agent.step} of ${agent.max} · Esc twice stops`}
      </small>
      {agent.paused && <button type="button" className={buttonClass} onClick={agent.resume}>Continue</button>}
      <button type="button" className={buttonClass} onClick={onStop}>Stop</button>
    </Tag>
  );
}
