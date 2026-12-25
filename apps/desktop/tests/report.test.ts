import test from "node:test";
import assert from "node:assert/strict";
import { buildReport, collectSteps, reportHeadline, reportMemoryNote } from "../src/lib/report.ts";
import type { Turn } from "../src/lib/conversation.ts";

const turns: Turn[] = [
  { id: 1, who: "You", text: "turn on night shift" },
  { id: 2, who: "Nexo", text: "Opening Displays.", action: { kind: "settings", target: "displays", state: "done", result: "displays settings" } },
  { id: 3, who: "You", text: "step", internal: true },
  { id: 4, who: "Nexo", text: "Looking.", tools: [{ kind: "screen_ui", target: "", state: "done" }], action: { kind: "click", target: "Night Shift…", state: "done" } },
  { id: 5, who: "Nexo", text: "Turned on Night Shift from sunset to sunrise." },
];

test("steps are collected from tools and actions in order", () => {
  const s = collectSteps(turns);
  assert.deepEqual(s.map((x) => x.label), ["Opened displays settings", "Read the app on screen", "Clicked “Night Shift…”"]);
  assert.ok(s.every((x) => x.state === "done"));
});

test("the report counts outcomes and keeps Nexo's closing words", () => {
  const r = buildReport("turn on night shift", turns, 1000, 13_000);
  assert.equal(r.done, 3);
  assert.equal(r.failed, 0);
  assert.equal(r.seconds, 12);
  assert.equal(r.outcome, "Turned on Night Shift from sunset to sunrise.");
  assert.equal(reportHeadline(r), "Done · 3 steps done · 12s");
});

test("failures and approvals that still wait are called out", () => {
  const t: Turn[] = [
    { id: 1, who: "Nexo", text: "", action: { kind: "workflow", target: "2 steps", state: "ask", steps: [
      { kind: "app", target: "Mail", state: "done" },
      { kind: "click", target: "Send", state: "ask" },
    ] } },
    { id: 2, who: "Nexo", text: "", tools: [{ kind: "web_search", target: "flights", state: "failed", error: "offline" }] },
  ];
  const r = buildReport("send it", t, 0, 4000);
  assert.equal(r.waiting, 1);
  assert.equal(r.failed, 1);
  assert.match(reportHeadline(r), /^Finished with notes · 1 step done · 1 failed · 1 waiting for you/);
  assert.match(reportMemoryNote(r), /Task: "send it"/);
  assert.match(reportMemoryNote(r), /✓ Opened Mail; … Clicked “Send”; ✗ Searched the web for flights/);
});

test("the phone hears when nothing was done, and why", async () => {
  const { buildReport, remoteEnd } = await import("../src/lib/report.ts");
  const turn = (state: "done" | "declined" | "failed") => [{ id: 1, who: "Nexo", text: "", tools: [{ kind: "screen_ui", target: "x", state, error: state === "done" ? undefined : "Screen is off." }] }] as never;
  assert.deepEqual(remoteEnd(buildReport("g", turn("declined"), 0)), { state: "failed", outcome: "Screen is off." });
  assert.deepEqual(remoteEnd(buildReport("g", turn("done"), 0)), { state: "done", outcome: "Done." });
});
