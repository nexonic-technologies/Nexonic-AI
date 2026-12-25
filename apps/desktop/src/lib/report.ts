import type { StepKind, Turn, TurnTool } from "./conversation";
import { localStamp } from "./when";

/** One thing Nexo did (or is doing) for a task, for the live activity strip and the report. */
export interface LiveStep {
  label: string;
  state: "ask" | "done" | "declined" | "failed";
  detail?: string;
}

export interface TaskReport {
  goal: string;
  steps: LiveStep[];
  done: number;
  failed: number;
  waiting: number;
  declined: number;
  /** Nexo's own closing words. */
  outcome: string;
  seconds: number;
  at: number;
}

const short = (s: string, n = 60) => (s.length > n ? `${s.slice(0, n - 1)}…` : s);

const TOOL_LABEL: Partial<Record<TurnTool["kind"], string>> = {
  find_file: "Searched files for",
  read_file: "Read file",
  list_folder: "Listed folder",
  web_search: "Searched the web for",
  web_find: "Looked up on",
  browse_web: "Browsed",
  fetch_web: "Fetched",
  calendar: "Checked calendar",
  see_screen: "Looked at the screen",
  screen_ui: "Read the app on screen",
  camera_detect: "Looked through the camera",
  send_email: "Email to",
  system_setting: "Changed setting",
  file_op: "File",
  clipboard: "Clipboard",
  mcp: "Used",
  search_files: "Searched your files for",
  browser: "Browser:",
  document: "Document:",
  sheet: "Spreadsheet:",
  research: "Researched",
  undo: "Undid",
  show: "Pointed at",
  email: "Looked in the inbox for",
  page: "Browser:",
  goal: "Started the goal",
};

function toolLabel(t: Pick<TurnTool, "kind" | "target">): string {
  const head = TOOL_LABEL[t.kind] ?? t.kind.replace(/_/g, " ");
  if (t.kind === "see_screen" || t.kind === "screen_ui" || t.kind === "camera_detect") return head;
  const target = t.kind === "send_email" ? t.target.split("|")[0]!.trim() : t.target;
  return target ? `${head} ${short(target.trim())}` : head;
}

function actionLabel(kind: StepKind, target: string): string {
  switch (kind) {
    case "app":
      return `Opened ${short(target)}`;
    case "url":
      return `Opened ${short(target.replace(/^https?:\/\//, ""))}`;
    case "file":
    case "folder":
      return `Opened ${short(target)}`;
    case "settings":
      return `Opened ${short(target)} settings`;
    case "click":
      return `Clicked “${short(target, 40)}”`;
    case "double":
      return `Double-clicked “${short(target, 40)}”`;
    case "right":
      return `Right-clicked “${short(target, 40)}”`;
    case "scroll":
      return `Scrolled ${short(target, 20)}`;
    case "type":
      return `Typed “${short(target, 40)}”`;
    case "press":
      return `Pressed ${short(target, 30)}`;
    case "wait":
      return `Waited ${target}ms`;
  }
}

/** Every tool and action from the turns of one task, in order. */
/** An email or a file has many lines; a step in the list is one. */
const oneLine = (s: string) => s.replace(/\s+/g, " ").trim();

export function collectSteps(turns: Turn[]): LiveStep[] {
  const out: LiveStep[] = [];
  for (const t of turns) {
    for (const tool of t.tools ?? []) {
      out.push({ label: oneLine(toolLabel(tool)), state: tool.state, detail: tool.error ?? tool.output?.title });
    }
    const a = t.action;
    if (!a) continue;
    if (a.kind === "workflow") {
      // Once the steps have stopped, the ones left over are not waiting any more.
      for (const s of a.steps ?? []) {
        const left = s.state === "ask" && a.state !== "ask";
        out.push({ label: actionLabel(s.kind, s.target), state: left ? "declined" : s.state, detail: left ? "Not done, because a step before it did not work." : s.result });
      }
    } else {
      out.push({ label: actionLabel(a.kind, a.target), state: a.state, detail: a.result });
    }
  }
  return out;
}

/** The report shown when a task ends: what was done, what failed, what still waits for you. */
export function buildReport(goal: string, turns: Turn[], startedAt: number, endedAt = Date.now()): TaskReport {
  const steps = collectSteps(turns);
  const last = [...turns].reverse().find((t) => t.who !== "You" && !t.internal && t.text.trim()) ??
    [...turns].reverse().find((t) => t.who !== "You" && t.text.trim());
  const count = (s: LiveStep["state"]) => steps.filter((x) => x.state === s).length;
  return {
    goal: goal.trim(),
    steps,
    done: count("done"),
    failed: count("failed"),
    waiting: count("ask"),
    declined: count("declined"),
    outcome: (last?.text ?? "").trim().slice(0, 600),
    seconds: Math.max(0, Math.round((endedAt - startedAt) / 1000)),
    at: endedAt,
  };
}

/** One line for the speech bubble. */
export function reportHeadline(r: TaskReport): string {
  const parts = [`${r.done} step${r.done === 1 ? "" : "s"} done`];
  if (r.failed) parts.push(`${r.failed} failed`);
  if (r.waiting) parts.push(`${r.waiting} waiting for you`);
  if (r.declined) parts.push(`${r.declined} skipped`);
  return `${r.failed || r.waiting ? "Finished with notes" : "Done"} · ${parts.join(" · ")} · ${r.seconds}s`;
}

/** A dated memory of the task, so you can ask later what Nexo did. */
export function reportMemoryNote(r: TaskReport): string {
  const when = localStamp(new Date(r.at));
  const did = r.steps
    .slice(0, 12)
    .map((s) => `${s.state === "done" ? "✓" : s.state === "failed" ? "✗" : s.state === "ask" ? "…" : "–"} ${s.label}`)
    .join("; ");
  return `[${when}] Task: "${short(r.goal, 160)}". ${reportHeadline(r)}. Steps: ${did}.${r.outcome ? ` Result: ${short(r.outcome.replace(/\s+/g, " "), 300)}` : ""}`;
}

export function formatStepList(steps: LiveStep[]): string[] {
  return steps.map((x) => `${x.state === "done" ? "✓" : x.state === "failed" ? "✗" : x.state === "ask" ? "…" : "–"} ${x.label}`);
}

export function briefingQuery(kind: string): string {
  return kind === "weekly"
    ? "Give me my weekly summary in a few short spoken paragraphs: what I worked on and finished this week, meetings, anything still open, and the top three things to focus on next week."
    : "Give me my morning briefing. Greet me, then in a few short spoken sentences: today's meetings with times, my open tasks, today's reminders, and one helpful suggestion for the day. No lists or headings.";
}

export function briefingContextLabel(kind: string): string {
  return kind === "weekly" ? "Weekly summary" : "Morning briefing";
}

export function headsUpMessage(h: { title: string; at: string; minutes: number }): string {
  return `Heads up: ${h.title} starts in ${h.minutes} minute${h.minutes === 1 ? "" : "s"}, at ${h.at}.`;
}

/** How a task from the phone ended: "failed" when nothing got done, or Nexo had to stop (`note` says why). */
export function remoteEnd(r: TaskReport, note?: string | null): { state: "done" | "failed"; outcome: string } {
  const none = r.done === 0 && r.failed + r.declined > 0;
  const why = note ?? r.steps.find((s) => s.state === "failed" || s.state === "declined")?.detail;
  const failed = none || (r.failed > 0 && !!note);
  return { state: failed ? "failed" : "done", outcome: r.outcome || (failed ? why ?? "Nothing was done." : "Done.") };
}
