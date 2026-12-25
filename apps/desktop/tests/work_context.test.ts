import test from "node:test";
import assert from "node:assert/strict";
import { asTurnContext, refersToWork, wantsHands, workMemoryNote } from "../src/lib/workContext.ts";

test("questions about the current page, document or app read the screen", () => {
  for (const q of [
    "explain this",
    "summarise this page",
    "fix the error on my screen",
    "reply to this email politely",
    "what does the highlighted paragraph mean",
    "help me with my spreadsheet",
    "what's on my screen",
    "translate the text in Chrome",
  ]) assert.ok(refersToWork(q), q);
});

test("ordinary questions and commands do not read the screen", () => {
  for (const q of ["what's the weather in Lahore", "open YouTube", "send an email to Sara", "who won the match", "set a reminder at 5pm"]) {
    assert.ok(!refersToWork(q), q);
  }
});

test("the attached context names the app and keeps the visible text", () => {
  const c = asTurnContext({ app: "Safari", title: "Rust book", text: "Ownership rules" });
  assert.equal(c.label, "Safari · Rust book");
  assert.match(c.text, /working in Safari \("Rust book"\)/);
  assert.match(c.text, /Ownership rules/);
});

test("the memory note is dated, short and says what was asked", () => {
  const note = workMemoryNote({ app: "Word", title: "Proposal.docx", text: "x ".repeat(2000) }, "tighten this intro", new Date(2026, 11, 7, 6, 50));
  assert.match(note, /^\[2026-12-07 06:50\] Working in Word — Proposal\.docx\. Asked: "tighten this intro"\./);
  assert.ok(note.length < 900);
});

test("only a request to do something takes a look at the screen along", () => {
  for (const q of [
    "open Notes and write a shopping list",
    "Hey Nexo, please click the blue button",
    "can you fill in this form",
    "I want you to search for flats in Lahore",
    "Show me how to mask a layer",
  ]) assert.ok(wantsHands(q), q);
  for (const q of ["what is the capital of Peru", "why does the open door squeak", "tell me a joke", "thanks", "I opened it already"]) assert.ok(!wantsHands(q), q);
});
