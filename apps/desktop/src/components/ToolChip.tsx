import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import type { TurnTool } from "../lib/conversation";
import { inDesktop, ipc } from "../lib/ipc";
import { batchAutoContinues, batchSettled } from "../lib/agent";

export const TOOL_LABEL: Record<TurnTool["kind"], string> = {
  read_file: "Read file",
  list_folder: "List folder",
  find_file: "Find files",
  fetch_web: "Fetch website",
  web_search: "Search web",
  web_find: "Extract web info",
  browse_web: "Browse website",
  file_op: "Change files",
  clipboard: "Clipboard",
  calendar: "Check Calendar",
  see_screen: "Look at screen",
  screen_ui: "Read screen UI",
  camera_detect: "Scan camera",
  send_email: "Compose email",
  system_setting: "Change setting",
  mcp: "Use connected app",
  search_files: "Search my files",
  browser: "In your browser",
  document: "In your document",
  sheet: "In your spreadsheet",
  research: "Research",
  undo: "Undo last change",
};

/** Tools that change something or reach a person; they always show "Confirm". */
const CONFIRM_TOOLS = new Set<TurnTool["kind"]>(["send_email", "system_setting", "file_op", "clipboard", "document", "sheet", "undo"]);

/** One tool Nexo asked for: runs after Auto-review allows it or the user clicks. */
export function ToolChip({
  tool,
  onSettle,
}: {
  tool: TurnTool;
  onSettle: (t: TurnTool) => void;
}) {
  const [busy, setBusy] = useState(false);
  const autoChecked = useRef(false);

  const run = useCallback(() => {
    if (busy) return;
    setBusy(true);
    void ipc
      .toolRun(tool.kind, tool.target, true)
      .then((output) => {
        if (!output) throw new Error("Tool execution requires the desktop app.");
        onSettle({ ...tool, state: "done", output });
      })
      .catch((e) => onSettle({ ...tool, state: "failed", error: String(e) }))
      .finally(() => setBusy(false));
  }, [busy, onSettle, tool]);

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
          {busy ? "Running…" : CONFIRM_TOOLS.has(tool.kind) ? "Confirm" : "Run tool"}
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
      </div>
    );
  }
  return (
    <small className={`action-chip settled ${tool.state}`}>
      <Icon name="x" size={11} />
      {tool.state === "declined" ? (tool.error ?? "Tool skipped.") : tool.error ?? "Tool failed"}
    </small>
  );
}

/**
 * All tools from one reply. Once every tool has settled, read-only batches hand
 * their results back to Nexo automatically (the agent loop decides whether a step
 * is left); otherwise "Continue with results" does it on a click.
 */
export function ToolBatch({
  tools,
  busyReply,
  operating = false,
  onSettle,
  onContinue,
}: {
  tools: TurnTool[];
  busyReply: boolean;
  /** Nexo is working step by step (Watch / Agent mode). */
  operating?: boolean;
  onSettle: (index: number, t: TurnTool) => void;
  onContinue: (tools: TurnTool[], manual: boolean) => void;
}) {
  const continued = useRef(false);
  const settled = batchSettled(tools);
  const auto = batchAutoContinues(tools, operating);

  useEffect(() => {
    if (!settled || continued.current || busyReply || !auto) return;
    continued.current = true;
    onContinue(tools, false);
  }, [auto, busyReply, onContinue, settled, tools]);

  const anyDone = tools.some((t) => t.state === "done");
  return (
    <div className="tool-batch" role="group" aria-label={`${tools.length} tool${tools.length === 1 ? "" : "s"}`}>
      {tools.map((t, i) => (
        <ToolChip key={`${t.kind}-${i}`} tool={t} onSettle={(next) => onSettle(i, next)} />
      ))}
      {settled && anyDone && !auto && !continued.current && (
        <button
          type="button"
          className="secondary"
          disabled={busyReply}
          onClick={() => {
            continued.current = true;
            onContinue(tools, true);
          }}
        >
          Continue with result{tools.length === 1 ? "" : "s"}
        </button>
      )}
    </div>
  );
}
