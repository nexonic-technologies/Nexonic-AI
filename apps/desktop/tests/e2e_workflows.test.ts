import test from "node:test";
import assert from "node:assert/strict";
import { historyFor, responders, splitAction, splitReply, withContext, type Turn } from "../src/lib/conversation.ts";
import { check, describe as describeRoutine, dueAt, settled, type Routine } from "../src/lib/routines.ts";
import { DEFAULT_VOICE_PREFS, engineVoiceFor, speakable, takeSentences, withDefaults } from "../src/lib/voice.ts";
import { pickLocale } from "../src/lib/listen.ts";

test("splitAction parses single steps, capped 8-step workflows, and suppresses incomplete ACTION lines while streaming", () => {
  // Partial prefix hidden mid-stream
  const streamingPartial = splitAction("Let me open Notes.\nACTION:", false);
  assert.equal(streamingPartial.text, "Let me open Notes.");
  assert.equal(streamingPartial.action, undefined);

  // Single confirmed step
  const single = splitAction('Sure.\nACTION: open app "Safari"', true);
  assert.equal(single.text, "Sure.");
  assert.deepEqual(single.action, { kind: "app", target: "Safari", state: "ask" });

  // Multi-step workflow capped at 8 validated steps
  const nineLines = [
    "Running workflow:",
    "ACTION: open app TextEdit",
    'ACTION: type "Hello Nexonic"',
    "ACTION: press return",
    "ACTION: click Save",
    "ACTION: wait 1",
    "ACTION: open url https://example.com",
    "ACTION: open file ~/notes.md",
    "ACTION: open folder ~/Documents",
    "ACTION: open app Preview", // 9th step must be truncated at 8
  ].join("\n");
  const workflow = splitAction(nineLines, true);
  assert.equal(workflow.text, "Running workflow:");
  assert.equal(workflow.action?.kind, "workflow");
  assert.equal(workflow.action?.target, "8 steps");
  assert.equal(workflow.action?.steps?.length, 8);
  assert.equal(workflow.action?.steps?.[1]?.target, "Hello Nexonic");
  assert.equal(workflow.action?.steps?.[7]?.kind, "folder");
});

test("single Sharee agent turn routing and conversation history behave deterministically", () => {
  assert.deepEqual(responders("Plan my afternoon"), ["Sharee"]);
  assert.deepEqual(responders("Brainstorm a launch headline"), ["Sharee"]);

  const turns: Turn[] = [
    { id: 1, who: "You", text: "Review our Q4 roadmap" },
    { id: 2, who: "Sharee", text: "Keep scope tight and hit launch dates." },
  ];

  const forSharee = historyFor("Sharee", turns);
  assert.deepEqual(forSharee, [
    { role: "user", content: "Review our Q4 roadmap" },
    { role: "assistant", content: "Keep scope tight and hit launch dates." },
  ]);

  assert.equal(
    withContext({ text: "Summarize", context: { label: "Screen", text: "Notes body" } }),
    "Summarize\n\n[Screen]\nNotes body",
  );
});

test("voice defaults migrate legacy engines cleanly and speakable/takeSentences handle English + Urdu prose", () => {
  const migrated = withDefaults({ engine: "kokoro" as unknown as "local", rate: 2.5 });
  assert.equal(migrated.engine, "local");
  assert.equal(migrated.rate, 1.2);
  assert.equal(engineVoiceFor(DEFAULT_VOICE_PREFS, "local", "Sharee"), "M4");

  const cleaned = speakable("Check `npm test` and [docs](https://example.com):\n```sh\necho hi\n```\n**Great work!** 🚀");
  assert.equal(cleaned, "Check npm test and docs: Great work!");

  const [sentences, rest] = takeSentences("Welcome back Sharee. یہاں سب ٹھیک ہے؟ Pending tail");
  assert.deepEqual(sentences, ["Welcome back Sharee.", "یہاں سب ٹھیک ہے؟"]);
  assert.equal(rest, "Pending tail");

  assert.equal(
    pickLocale(
      {
        available: true,
        reason: "",
        speech: "authorized",
        microphone: "authorized",
        preferred: ["ur-PK", "en-US"],
        locales: [
          { id: "en_US", name: "English", onDevice: true },
          { id: "ur_PK", name: "Urdu", onDevice: true },
        ],
      },
      null,
    ),
    "ur_PK",
  );
});

test("routine scheduler detects due vs missed runs and disables completed one-time reminders", () => {
  const now = new Date("2026-12-01T10:30:00");
  const dueSoon: Routine = { id: "r1", kind: "remind", text: "Standup", time: "10:15", repeat: "daily", enabled: true };
  const tooLate: Routine = { id: "r2", kind: "ask", text: "Morning plan", time: "08:00", repeat: "weekdays", enabled: true };
  const oneTime: Routine = { id: "r3", kind: "remind", text: "Call Sara", time: "10:25", repeat: "once", date: "2026-12-01", enabled: true };

  assert.ok(dueAt(dueSoon, now));
  assert.ok(dueAt(tooLate, now));
  const res = check([dueSoon, tooLate, oneTime], now);
  assert.deepEqual(res.run.map((r) => r.id), ["r1", "r3"]);
  assert.deepEqual(res.missed.map((r) => r.id), ["r2"]);

  const afterOnce = settled(oneTime, now);
  assert.equal(afterOnce.enabled, false);
  assert.equal(afterOnce.lastRun, "2026-12-01");
  assert.equal(describeRoutine(dueSoon), "Every day · 10:15");
});

test("splitReply isolates <think> reasoning and PLAN steps cleanly during streaming and completion", () => {
  const midThink = splitReply("<think>\n1. Check constraints\n2. Verify file", false);
  assert.equal(midThink.text, "");
  assert.equal(midThink.reasoning, "1. Check constraints\n2. Verify file");

  const partialTag = splitReply("Checking now.\n<thi", false);
  assert.equal(partialTag.text, "Checking now.");

  const finished = splitReply(
    "<think>\nVerified path inside home.\n</think>\nPLAN: [✓] Confirm folder path\nPLAN: [ ] Open Finder\nReady when you are.\nACTION: open folder ~/Documents",
    true,
  );
  assert.equal(finished.reasoning, "Verified path inside home.");
  assert.deepEqual(finished.plan, [
    { checked: true, text: "Confirm folder path" },
    { checked: false, text: "Open Finder" },
  ]);
  assert.equal(finished.text, "Ready when you are.");
  assert.deepEqual(finished.action, { kind: "folder", target: "~/Documents", state: "ask" });

  const withTool = splitReply("Let me inspect your notes.\nTOOL: read file ~/Documents/todo.md", true);
  assert.equal(withTool.text, "Let me inspect your notes.");
  assert.deepEqual(withTool.tool, { kind: "read_file", target: "~/Documents/todo.md", state: "ask" });

  const partialTool = splitReply("Checking web...\nTOO", false);
  assert.equal(partialTool.text, "Checking web...");
  assert.equal(partialTool.tool, undefined);

  const withCalendar = splitReply("Looking at your schedule.\nTOOL: calendar today", true);
  assert.deepEqual(withCalendar.tool, { kind: "calendar", target: "today", state: "ask" });
});
