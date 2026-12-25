import test from "node:test";
import assert from "node:assert/strict";
import { runsWithoutAsking } from "../src/lib/agent.ts";
import { describeTool, waitingFor } from "../src/lib/answers.ts";
import { splitReply, type Turn } from "../src/lib/conversation.ts";
import { MCP_APPS } from "../src/lib/mcpImport.ts";

test("email, page and goal lines are understood", () => {
  const r = splitReply("On it.\nTOOL: email\nTOOL: email search invoice\nTOOL: page type | 3 | <rent> | enter\nTOOL: goal Flat | Find one | 6h", true);
  assert.deepEqual(r.tools?.map((t) => [t.kind, t.target]), [
    ["email", "inbox"],
    ["email", "search invoice"],
    ["page", "type | 3 | rent | enter"],
    ["goal", "Flat | Find one | 6h"],
  ]);
});

test("in its own browser Nexo goes on alone only while it operates, and never for what matters", () => {
  const plain = { readOnly: false, highImpact: false };
  assert.equal(runsWithoutAsking({ kind: "page", target: "click | 3" }, true, plain), true);
  assert.equal(runsWithoutAsking({ kind: "page", target: "click | 3" }, false, { readOnly: true }), false);
  assert.equal(runsWithoutAsking({ kind: "page", target: "click | 3" }, true, { readOnly: false, highImpact: true }), false);
  assert.equal(runsWithoutAsking({ kind: "page", target: "open | https://a.b/list" }, true, { readOnly: true }), true);
  assert.equal(runsWithoutAsking({ kind: "page", target: "open | https://a.b/?d=secret" }, true, { readOnly: true }), false);
  assert.equal(runsWithoutAsking({ kind: "email", target: "x" }, true, { readOnly: true }), true);
  assert.equal(runsWithoutAsking({ kind: "send_email", target: "x" }, true, plain), false);
  assert.equal(runsWithoutAsking({ kind: "goal", target: "x" }, true, plain), false);
});

test("the phone sees the step that waits, in the words the computer checks", () => {
  const tool = { kind: "page" as const, target: "click | 4", state: "ask" as const };
  const turn = (t: Partial<Turn>) => ({ who: "Nexo", text: "", ...t }) as Turn;
  assert.equal(waitingFor([turn({ tools: [{ ...tool, state: "done" }] })]), undefined);
  assert.equal(waitingFor([turn({ tools: [{ ...tool, state: "done" }, tool] })]), describeTool(tool));
  assert.equal(waitingFor([turn({ action: { kind: "click", target: "Send", state: "ask" } })]), "Click Send");
  assert.equal(
    waitingFor([turn({ action: { kind: "workflow", target: "", state: "ask", steps: [{ kind: "app", target: "Mail", state: "done" }, { kind: "press", target: "enter", state: "ask" }] } })]),
    "Press enter",
  );
});

test("steps left over after a failure do not wait forever", async () => {
  const { collectSteps } = await import("../src/lib/report.ts");
  const turns = [{ who: "Nexo", text: "", action: { kind: "workflow", target: "", state: "failed", steps: [{ kind: "type", target: "a", state: "failed", result: "no field" }, { kind: "click", target: "Save", state: "ask" }] } }] as unknown as Turn[];
  assert.equal(waitingFor(turns), undefined);
  assert.deepEqual(collectSteps(turns).map((s) => s.state), ["failed", "declined"]);
});

test("one-click apps sign in over https at a fixed address", () => {
  const ids = MCP_APPS.map((a) => a.server.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const { server } of MCP_APPS) {
    assert.match(server.url, /^https:\/\/[a-z.]+(\/[a-z0-9/]+)?$/);
    assert.equal(server.auth, "oauth");
    assert.equal(server.transport, "http");
  }
});

test("replies are split as in the background worker (agent.rs)", async () => {
  const { readFileSync } = await import("node:fs");
  const cases = JSON.parse(readFileSync(new URL("./tool-lines.json", import.meta.url), "utf8")) as { about: string; reply: string; text: string; tools: [string, string][] }[];
  for (const c of cases) {
    const r = splitReply(c.reply, true);
    assert.equal(r.text, c.text, c.about);
    assert.deepEqual((r.tools ?? []).map((t) => [t.kind, t.target]), c.tools, c.about);
  }
  // While it is still being written, the email is neither shown nor read aloud.
  assert.equal(splitReply("Sure.\nTOOL: send email a@b.co | Hi | Dear Ali,\nplease", false).text, "Sure.");
});

test("Nexo sees later which steps it took", async () => {
  const { historyFor } = await import("../src/lib/conversation.ts");
  const r = splitReply("TOOL: calendar\nACTION: open app Mail", true);
  const turns = [
    { id: 1, who: "You", text: "hi" },
    { id: 2, who: "Nexo", text: r.text, steps: r.steps },
  ] as Turn[];
  assert.deepEqual(historyFor("Nexo", turns)[1], { role: "assistant", content: "TOOL: calendar\nACTION: open app Mail" });
});
