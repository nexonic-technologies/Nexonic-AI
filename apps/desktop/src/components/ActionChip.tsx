/** What Sharee or Nexa offered to open on the Mac. Nothing opens until the
 *  user presses Open; the outcome stays in the conversation. */

import { Icon } from "./Icon";
import { ipc } from "../lib/ipc";
import type { TurnAction } from "../lib/conversation";

const OPEN: Partial<Record<TurnAction["kind"], string>> = { app: "the app", url: "the website", file: "the file", folder: "the folder" };

/** What the user is asked to confirm, in plain words. */
function ask(a: TurnAction) {
  if (a.kind === "type") return <>Type <b>“{a.target.length > 120 ? `${a.target.slice(0, 120)}…` : a.target}”</b> in the app you were using?</>;
  if (a.kind === "press") return <>Press <b>{a.target}</b> in the app you were using?</>;
  if (a.kind === "click") return <>Click <b>{a.target}</b> in the app you were using?</>;
  return <>Open {OPEN[a.kind]} <b>{a.target}</b>?</>;
}

export function ActionChip({ who, action, onSettle, onOpened }: {
  who: string;
  action: TurnAction;
  onSettle: (a: TurnAction) => void;
  onOpened?: (what: string) => void;
}) {
  const run = () => {
    const k = action.kind;
    const call = k === "type" || k === "press" || k === "click"
      ? ipc.computerAct(k === "press" ? "keys" : k, action.target)
      : ipc.computerOpen(k, action.target);
    call
      .then((what) => { onSettle({ ...action, state: "done", result: what ?? action.target }); if (what) onOpened?.(what); })
      .catch((e) => onSettle({ ...action, state: "failed", result: String(e) }));
  };
  if (action.state === "ask") {
    return (
      <div className="action-chip" role="group" aria-label={`${who} asks to ${action.kind === "press" ? "press" : action.kind === "type" ? "type" : action.kind === "click" ? "click" : "open"} ${action.target}`}>
        <Icon name="external" size={13} />
        <span>{ask(action)}</span>
        <button className="primary-btn" onClick={run}>{action.kind === "type" ? "Type it" : action.kind === "press" ? "Press" : action.kind === "click" ? "Click" : "Open"}</button>
        <button className="secondary" onClick={() => onSettle({ ...action, state: "declined" })}>No</button>
      </div>
    );
  }
  return (
    <small className={`action-chip settled ${action.state}`}>
      <Icon name={action.state === "done" ? "check" : "x"} size={11} />
      {action.state === "done"
        ? (["type", "press", "click"].includes(action.kind) ? action.result ?? "Done" : `Opened ${action.result ?? action.target}`)
        : action.state === "declined" ? "You said no, so nothing was done" : action.result}
    </small>
  );
}
