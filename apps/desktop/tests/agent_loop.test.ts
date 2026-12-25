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
  assert.equal(chain.max, 20);
  assert.ok(chain.active);
  for (let i = 0; i < 20; i++) assert.ok(chain.next().ok);
  assert.equal(chain.next().ok, false);
  assert.equal(chain.active, false);
  chain.start("x", 999);
  assert.equal(chain.max, WATCH_MAX_STEPS, "budget is capped");

  assert.match(OPERATE_GUIDE, /exactly ONE action/);
  assert.match(OPERATE_GUIDE, /sends, buys, deletes/);
  assert.equal(actionOutcome({ kind: "click", target: "Save", state: "done", result: "Clicked 'Save'" }), "Action done: click Save → Clicked 'Save'.");
  assert.match(actionOutcome({ kind: "type", target: "hi", state: "failed", result: "No window" }), /^Action failed/);
  const p = watchPrompt(3, 20, "rename it", { kind: "click", target: "Rename", state: "done" }, true);
  assert.match(p, /step 3 of 20/);
  assert.match(p, /attached/);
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
  assert.match(mascot, /if \(!lastMascotTurn\.action && !pendingTool\) agent\.finish\(\)/);
  assert.match(mascot, /window\.innerHeight - 580/);
  assert.ok(!app.includes('className="c-core">S<'), "no legacy S initial in empty state");
  assert.match(app, /className="watch-wrap"/);
  assert.match(skin, /color:\s*var\(--on-core,\s*#fff\)/);
  assert.match(skin, /animation:\s*gl-in var\(--gl-med\) var\(--gl-ease\) backwards/);
  assert.match(skin, /\.pill:not\(\[role="switch"\],\s*\.on\)/);
  assert.match(screensCss, /\.seg\s*\{[^}]*justify-self:\s*start/);
});
