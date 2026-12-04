import { test } from "node:test";
import assert from "node:assert/strict";
import { ai, DEFAULT_ASSISTANT_NAME, setAssistantName } from "../src/lib/assistant.ts";

test("assistant name defaults to Nexo, follows the user's choice, and restores on blank", () => {
  assert.equal(DEFAULT_ASSISTANT_NAME, "Nexo");
  assert.equal(ai(), "Nexo");
  assert.equal(setAssistantName("  Nova  "), true);
  assert.equal(ai(), "Nova");
  assert.equal(setAssistantName("Nova"), false);
  assert.equal(setAssistantName(""), true);
  assert.equal(ai(), "Nexo");
  assert.equal(setAssistantName(undefined), false);
});
