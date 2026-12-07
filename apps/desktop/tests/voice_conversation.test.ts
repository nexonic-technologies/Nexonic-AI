import test from "node:test";
import assert from "node:assert/strict";
import { isConversationEnd, isInterruption } from "../src/lib/voiceConversation.ts";

test("closing phrases end the voice conversation", () => {
  for (const t of ["Thanks", "thank you!", "Thanks, that's all.", "ok bye", "That's all for now", "never mind", "stop", "shukriya", "bas", "Allah hafiz", "go to sleep Nexo", "no thanks"]) {
    assert.ok(isConversationEnd(t), t);
  }
});

test("real follow-ups keep the conversation going", () => {
  for (const t of ["thanks, now open my email", "stop the music", "ok", "what's next on my calendar", "done with the report, send it to Ali", "", "thank you for the summary can you shorten it"]) {
    assert.ok(!isConversationEnd(t), t);
  }
});

test("interruptions are recognised", () => {
  assert.ok(isInterruption("stop"));
  assert.ok(isInterruption("wait, not that one"));
  assert.ok(!isInterruption("what about tomorrow"));
});
