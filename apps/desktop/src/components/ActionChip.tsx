/** What Sharee or Nexa offered to open on the Mac. Nothing opens until the
 *  user presses Open; the outcome stays in the conversation. */

import { Icon } from "./Icon";
import { ipc } from "../lib/ipc";
import type { TurnAction } from "../lib/conversation";

const WHAT: Record<TurnAction["kind"], string> = { app: "the app", url: "the website", file: "the file", folder: "the folder" };

export function ActionChip({ who, action, onSettle, onOpened }: {
  who: string;
  action: TurnAction;
  onSettle: (a: TurnAction) => void;
  onOpened?: (what: string) => void;
}) {
  const run = () => {
    ipc.computerOpen(action.kind, action.target)
      .then((what) => { onSettle({ ...action, state: "done", result: what ?? action.target }); if (what) onOpened?.(what); })
      .catch((e) => onSettle({ ...action, state: "failed", result: String(e) }));
  };
  if (action.state === "ask") {
    return (
      <div className="action-chip" role="group" aria-label={`${who} wants to open ${action.target}`}>
        <Icon name="external" size={13} />
        <span>Open {WHAT[action.kind]} <b>{action.target}</b>?</span>
        <button className="primary-btn" onClick={run}>Open</button>
        <button className="secondary" onClick={() => onSettle({ ...action, state: "declined" })}>No</button>
      </div>
    );
  }
  return (
    <small className={`action-chip settled ${action.state}`}>
      <Icon name={action.state === "done" ? "check" : "x"} size={11} />
      {action.state === "done" ? `Opened ${action.result ?? action.target}` : action.state === "declined" ? `You chose not to open ${action.target}` : action.result}
    </small>
  );
}
