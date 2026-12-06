import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import type { TurnTool } from "../lib/conversation";
import { inDesktop, ipc } from "../lib/ipc";

export const TOOL_LABEL: Record<TurnTool["kind"], string> = {
  read_file: "Read file",
  list_folder: "List folder",
  find_file: "Find files",
  fetch_web: "Fetch website",
  web_search: "Search web",
  web_find: "Extract web info",
  calendar: "Check Calendar",
  see_screen: "Look at screen",
  screen_ui: "Read screen UI",
  camera_detect: "Scan camera",
  send_email: "Compose email",
  system_setting: "Change setting",
};

const AUTO_CONTINUE_TOOLS = new Set<TurnTool["kind"]>([
  "read_file",
  "list_folder",
  "find_file",
  "fetch_web",
  "web_search",
  "web_find",
  "calendar",
  "see_screen",
  "screen_ui",
  "camera_detect",
]);

export function ToolChip({
  tool,
  busyReply,
  onSettle,
  onUse,
}: {
  tool: TurnTool;
  busyReply: boolean;
  onSettle: (t: TurnTool) => void;
  onUse: (t: TurnTool) => void;
}) {
  const [busy, setBusy] = useState(false);
  const autoChecked = useRef(false);
  const continued = useRef(false);

  const run = useCallback(() => {
    if (busy) return;
    setBusy(true);
    void ipc
      .toolRun(tool.kind, tool.target, true)
      .then((output) => {
        if (!output) throw new Error("Tool execution requires the desktop app.");
        const settled: TurnTool = { ...tool, state: "done", output };
        onSettle(settled);
        if (AUTO_CONTINUE_TOOLS.has(tool.kind) && !continued.current && !busyReply) {
          continued.current = true;
          onUse(settled);
        }
      })
      .catch((e) => onSettle({ ...tool, state: "failed", error: String(e) }))
      .finally(() => setBusy(false));
  }, [busy, busyReply, onSettle, onUse, tool]);

  useEffect(() => {
    if (tool.state !== "ask" || autoChecked.current || !inDesktop()) return;
    autoChecked.current = true;
    void ipc
      .rulesPreflight("interactive", tool.kind, tool.target, "")
      .then((v) => {
        if (!v) return;
        if (v.verdict === "allow") run();
        else if (v.verdict === "deny") onSettle({ ...tool, state: "declined", error: v.reason });
      })
      .catch(() => undefined);
  }, [onSettle, run, tool]);

  if (tool.state === "ask") {
    return (
      <div className="action-chip" role="group" aria-label={`${TOOL_LABEL[tool.kind]} ${tool.target}`}>
        <Icon name="crosshair" size={13} />
        <span>
          {TOOL_LABEL[tool.kind]}: <b>{tool.target}</b>?
        </span>
        <button type="button" className="primary-btn" disabled={busy} onClick={run}>
          {busy ? "Running…" : tool.kind === "send_email" || tool.kind === "system_setting" ? "Confirm" : "Run tool"}
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => onSettle({ ...tool, state: "declined" })}>
          No
        </button>
      </div>
    );
  }
  if (tool.state === "done" && tool.output) {
    return (
      <div className="tool-out">
        <small className="action-chip settled done">
          <Icon name="check" size={11} />
          {tool.output.title}
        </small>
        <pre>
          {tool.output.content.slice(0, 600)}
          {tool.output.content.length > 600 || tool.output.truncated ? "…" : ""}
        </pre>
        <button type="button" className="secondary" disabled={busyReply} onClick={() => onUse(tool)}>
          Continue with result
        </button>
      </div>
    );
  }
  return (
    <small className={`action-chip settled ${tool.state}`}>
      <Icon name="x" size={11} />
      {tool.state === "declined" ? "Tool skipped." : tool.error ?? "Tool failed"}
    </small>
  );
}
