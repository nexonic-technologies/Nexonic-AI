import { test } from "node:test";
import assert from "node:assert/strict";
import { ai, DEFAULT_ASSISTANT_NAME, setAssistantName } from "../src/lib/assistant.ts";

test("assistant name defaults to Sharee, follows the user's choice, and restores on blank", () => {
  assert.equal(DEFAULT_ASSISTANT_NAME, "Sharee");
  assert.equal(ai(), "Sharee");
  assert.equal(setAssistantName("  Nova  "), true);
  assert.equal(ai(), "Nova");
  assert.equal(setAssistantName("Nova"), false);
  assert.equal(setAssistantName(""), true);
  assert.equal(ai(), "Sharee");
  assert.equal(setAssistantName(undefined), false);
});
