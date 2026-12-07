import test from "node:test";
import assert from "node:assert/strict";
import { splitReply } from "../src/lib/conversation.ts";

test("browser, document and sheet tools are parsed", () => {
  const r = splitReply("Let me check.\nTOOL: browser click | <Sign in>\nTOOL: document replace | old | new\nTOOL: sheet read | A1:C5", true);
  assert.deepEqual(r.tools?.map((t) => [t.kind, t.target]), [
    ["browser", "click | Sign in"],
    ["document", "replace | old | new"],
    ["sheet", "read | A1:C5"],
  ]);
});

test("click at a point is an action", () => {
  const r = splitReply("ACTION: click at 640,410 | Send button", true);
  assert.equal(r.action?.kind, "click");
  assert.equal(r.action?.target, "at 640,410 | Send button");
});
