import test from "node:test";
import assert from "node:assert/strict";
import { splitReply, type TurnTool } from "../src/lib/conversation.ts";
import {
  AGENT_MAX_STEPS,
  AgentChain,
  MAX_TOOLS_PER_REPLY,
  batchAutoContinues,
  batchResult,
  batchSettled,
  continuationPrompt,
} from "../src/lib/agent.ts";

const done = (kind: TurnTool["kind"], target: string, content = "ok"): TurnTool => ({
  kind,
  target,
  state: "done",
  output: { kind, target, title: `${kind} · ${target}`, content, truncated: false },
});

test("one reply can ask for several tools (capped, de-duplicated)", () => {
  const r = splitReply(
    [
      "Let me check a few things.",
      "TOOL: web search rust 1.97 release",
      "TOOL: find file budget",
      "TOOL: web search rust 1.97 release",
      "TOOL: calendar today",
      "TOOL: see screen",
      "TOOL: screen ui",
    ].join("\n"),
    true,
  );
  assert.equal(r.text, "Let me check a few things.");
  assert.equal(r.tools?.length, MAX_TOOLS_PER_REPLY);
  assert.deepEqual(
    r.tools?.map((t) => t.kind),
    ["web_search", "find_file", "calendar", "see_screen"],
  );
  assert.equal(r.tool?.kind, "web_search");
});

test("read-only batches continue on their own; email/settings and declines do not", () => {
  const reads = [done("web_search", "a"), done("find_file", "b")];
  assert.ok(batchSettled(reads));
  assert.ok(batchAutoContinues(reads));

  const waiting: TurnTool[] = [done("web_search", "a"), { kind: "find_file", target: "b", state: "ask" }];
  assert.equal(batchSettled(waiting), false);
  assert.equal(batchAutoContinues(waiting), false);

  assert.equal(batchAutoContinues([done("send_email", "a@b.co | hi | x")]), false);
  assert.equal(batchAutoContinues([done("web_search", "a"), { kind: "fetch_web", target: "x", state: "declined" }]), false);

  const failedOnly: TurnTool[] = [{ kind: "web_search", target: "x", state: "failed", error: "offline" }];
  assert.equal(batchAutoContinues(failedOnly), false);
  assert.equal(batchResult(failedOnly), null);
});

test("searching your files, research and reading an open page continue on their own", () => {
  assert.ok(batchAutoContinues([done("search_files", "contract"), done("research", "best routers")]));
  assert.ok(batchAutoContinues([done("browser", "read"), done("sheet", "read | A1:D20")]));
  assert.equal(batchAutoContinues([done("browser", "click | Send")]), false);
  assert.equal(batchAutoContinues([done("document", "replace | read | write")]), false);
});

test("while operating, an approved change hands its result back so the task goes on", () => {
  const changed = [done("system_setting", "dark_mode | on")];
  assert.equal(batchAutoContinues(changed), false);
  assert.ok(batchAutoContinues(changed, true));
  assert.equal(batchAutoContinues([{ kind: "file_op", target: "trash | ~/a", state: "declined" }], true), false);
});

test("batch results keep order and explain failures", () => {
  const r = batchResult([
    done("web_search", "a", "result A"),
    { kind: "fetch_web", target: "https://x.test", state: "failed", error: "timed out" },
  ]);
  assert.ok(r);
  assert.equal(r.label, "1 tool result");
  assert.match(r.text, /\[1\] web_search · a\nresult A/);
  assert.match(r.text, /\[2\] fetch_web https:\/\/x\.test\n\(Failed: timed out\)/);
});

test("step budget, repeat guard and halt", () => {
  const chain = new AgentChain();
  chain.start("plan my trip");
  assert.equal(chain.goal, "plan my trip");
  assert.equal(chain.noteCalls([done("web_search", "flights")]), true);
  assert.equal(chain.noteCalls([done("web_search", "  Flights ")]), false, "same call, other spacing/case");
  for (let i = 1; i <= AGENT_MAX_STEPS; i++) assert.deepEqual(chain.next(), { ok: true, step: i });
  assert.equal(chain.next().ok, false);

  chain.start("new request");
  assert.equal(chain.used, 0);
  assert.equal(chain.noteCalls([done("web_search", "flights")]), true, "fresh request forgets old calls");
  chain.halt();
  assert.equal(chain.next().ok, false);
});

test("continuation prompt carries the goal and the remaining budget", () => {
  const p = continuationPrompt(3, "find my tax file", false);
  assert.match(p, /Step 3 of 8/);
  assert.match(p, /find my tax file/);
  assert.match(p, /5 steps left/);
  assert.match(continuationPrompt(AGENT_MAX_STEPS, "", false), /last automatic step/);
});

test("watch mode: bigger step budget, operating guide and per-step prompts", async () => {
  const { WATCH_MAX_STEPS, OPERATE_GUIDE, watchPrompt, actionOutcome } = await import("../src/lib/agent.ts");
  const chain = new AgentChain();
  chain.start("rename the file in Finder", WATCH_MAX_STEPS);
  assert.equal(chain.max, 40);
  assert.ok(chain.active);
  for (let i = 0; i < 40; i++) assert.ok(chain.next().ok);
  assert.equal(chain.next().ok, false);
  assert.equal(chain.active, false);
  chain.start("x", 999);
  assert.equal(chain.max, WATCH_MAX_STEPS, "budget is capped");

  assert.match(OPERATE_GUIDE, /up to 5, one per line/);
  assert.match(OPERATE_GUIDE, /sends, buys, deletes/);
  assert.equal(actionOutcome({ kind: "click", target: "Save", state: "done", result: "Clicked 'Save'" }), "Action done: click Save → Clicked 'Save'.");
  assert.match(actionOutcome({ kind: "type", target: "hi", state: "failed", result: "No window" }), /^Action failed/);
  const p = watchPrompt(3, 20, "rename it", { kind: "click", target: "Rename", state: "done" }, true);
  assert.match(p, /step 3 of 20/);
  assert.match(p, /attached/);
  const same = { title: "Finder", text: "", changed: false, sparse: false };
  assert.match(watchPrompt(3, 20, "", { kind: "click", target: "Rename", state: "done", after: same }, true), /Nothing readable on screen changed/);
  assert.match(watchPrompt(20, 20, "", { kind: "press", target: "cmd+s", state: "done" }, false), /last step/);
});

test("M95 audit fixes: conversation busy lock stays synced, Watch finishes in mascot, and glass CSS preserves contrast & tilt", async () => {
  const { readFileSync } = await import("node:fs");
  const convo = readFileSync(new URL("../src/lib/conversation.ts", import.meta.url), "utf8");
  const mascot = readFileSync(new URL("../src/components/NexoMascot.tsx", import.meta.url), "utf8");
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  const skin = readFileSync(new URL("../src/styles/skin.css", import.meta.url), "utf8");
  const screensCss = readFileSync(new URL("../src/screens/screens.css", import.meta.url), "utf8");

  assert.match(convo, /busy:\s*sending\s*\|\|\s*speaking !== null\s*\|\|\s*waiting !== null/);
  assert.match(mascot, /if \(!leadsOn\(lastMascotTurn\)\) agent\.finish\(\)/);
  assert.match(mascot, /window\.innerHeight - 580/);
  assert.ok(!app.includes('className="c-core">S<'), "no legacy S initial in empty state");
  assert.match(app, /className="watch-wrap"/);
  assert.match(skin, /color:\s*var\(--on-core,\s*#fff\)/);
  assert.match(skin, /animation:\s*gl-in var\(--gl-med\) var\(--gl-ease\) backwards/);
  assert.match(skin, /\.pill:not\(\[role="switch"\],\s*\.on\)/);
  assert.match(screensCss, /\.seg\s*\{[^}]*justify-self:\s*start/);
});

test("M112: several actions in one reply, with the new kinds, and what each of them did", async () => {
  const { actionOutcome } = await import("../src/lib/agent.ts");
  const r = splitReply("On it.\nACTION: double click Report.pdf\nACTION: right-click Desktop\nACTION: scroll down 5\nACTION: click Double Room", true);
  assert.deepEqual(r.action?.steps?.map((x) => [x.kind, x.target]), [["double", "Report.pdf"], ["right", "Desktop"], ["scroll", "down 5"], ["click", "Double Room"]]);
  const steps = r.action!.steps!;
  steps[0]!.state = "done";
  steps[1]!.state = "failed";
  steps[1]!.result = "No text \"Desktop\"";
  assert.equal(
    actionOutcome({ ...r.action!, state: "failed" }),
    'Your actions: 1. double Report.pdf: done; 2. right Desktop: FAILED (No text "Desktop"); 3. scroll down 5: not done; 4. click Double Room: not done.',
  );
});

test("M112: pointing needs no click, and the operation ends once everything is pointed at", async () => {
  const { leadsOn, runsWithoutAsking } = await import("../src/lib/agent.ts");
  const r = splitReply("Here it is.\nTOOL: show circle | Save | Click here", true);
  assert.equal(r.tool?.kind, "show");
  assert.equal(r.tool?.target, "circle | Save | Click here");
  assert.ok(runsWithoutAsking({ kind: "show", target: "x" }, false, { readOnly: true }));
  assert.ok(runsWithoutAsking({ kind: "screen_ui", target: "x" }, true, { readOnly: true }) && !runsWithoutAsking({ kind: "screen_ui", target: "x" }, false, { readOnly: true }));
  assert.ok(!runsWithoutAsking({ kind: "fetch_web", target: "x" }, true, { readOnly: true }), "a web address can carry data out: it still asks");
  const pointed = done("show", "circle | Save");
  assert.equal(leadsOn({ tools: [pointed] }), false);
  assert.ok(leadsOn({ tools: [pointed, { kind: "show", target: "box | X", state: "failed" }] }), "one was not found: try again");
  assert.ok(leadsOn({ tools: [{ ...pointed, state: "ask" }] }));
  assert.equal(leadsOn({}), false);
});

test("M112: every way to write a tool is understood", async () => {
  const { readToolLine } = await import("../src/lib/conversation.ts");
  const cases: [string, string, string][] = [
    ["TOOL: mcp github.search | {\"q\":1}", "mcp", "github.search | {\"q\":1}"],
    ["TOOL: undo last", "undo", "last"],
    ["tool: search my files rent contract", "search_files", "rent contract"],
    ["TOOL: find files budget", "find_file", "budget"],
    ["TOOL: open browser https://a.b", "browse_web", "https://a.b"],
    ["TOOL: browser read", "browser", "read"],
    ["TOOL: calendar", "calendar", "upcoming"],
    ["TOOL: Calendar Today", "calendar", "today"],
    ["TOOL: screen ui", "screen_ui", "accessibility tree"],
    ["TOOL: file trash | ~/a", "file_op", "trash | ~/a"],
    ["TOOL: clipboard", "clipboard", "read"],
    ["TOOL: system setting volume | 20", "system_setting", "volume | 20"],
  ];
  for (const [line, kind, target] of cases) assert.deepEqual(readToolLine(line), { kind, target }, line);
  assert.equal(readToolLine("TOOL: dance"), null);
  assert.equal(readToolLine("The TOOL: calendar"), null);
});

test("M112: only a plain stop stops the work", async () => {
  const { isStop } = await import("../src/lib/voiceConversation.ts");
  for (const t of ["stop", "Stop it", "ruko", "bas karo", "رکو", "cancel"]) assert.ok(isStop(t), t);
  for (const t of ["stop the music", "wait, use the second one", "رکو دوسرا والا کھولو", "open the last one"]) assert.ok(!isStop(t), t);
});
