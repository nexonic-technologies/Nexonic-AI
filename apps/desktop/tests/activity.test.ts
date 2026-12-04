import test from "node:test";
import assert from "node:assert/strict";
import {
  TRIGGER_KIND_LABEL,
  createWebTrigger,
  filterTimelineEvents,
  validateWebTriggerInput,
} from "../src/lib/activityView.ts";
import type { TimelineEvent } from "../src/lib/ipc.ts";

test("event trigger input validation enforces safe folder/web/countdown boundaries", () => {
  assert.equal(validateWebTriggerInput("folder_watch", "Watch Downloads", "~/Downloads"), null);
  assert.ok(validateWebTriggerInput("folder_watch", "Traversal", "~/../etc"));

  assert.equal(validateWebTriggerInput("web_diff", "Nexonic Site", "https://nexonictechnologies.com"), null);
  assert.ok(validateWebTriggerInput("web_diff", "Localhost", "http://127.0.0.1:1420"));
  assert.ok(validateWebTriggerInput("web_diff", "Metadata", "http://169.254.169.254/latest"));

  assert.equal(validateWebTriggerInput("countdown", "Launch", "2026-12-31T18:00:00"), null);
  assert.ok(validateWebTriggerInput("countdown", "Bad date", "tomorrowish"));
});

test("filterTimelineEvents sorts newest first and filters by category", () => {
  const events: TimelineEvent[] = [
    { id: "1", at: 100, category: "tool", title: "Old tool", detail: "", status: "done" },
    { id: "2", at: 300, category: "trigger", title: "New trigger", detail: "", status: "done" },
    { id: "3", at: 200, category: "rule", title: "Blocked rule", detail: "", status: "blocked" },
  ];
  assert.deepEqual(
    filterTimelineEvents(events, "all").map((e) => e.id),
    ["2", "3", "1"],
  );
  assert.deepEqual(
    filterTimelineEvents(events, "trigger").map((e) => e.id),
    ["2"],
  );
});

test("createWebTrigger initializes enabled unpaused watcher metadata", () => {
  const tr = createWebTrigger("PDF watch", "folder_watch", "~/Downloads", "Summarize PDFs");
  assert.equal(TRIGGER_KIND_LABEL[tr.kind], "Folder");
  assert.equal(tr.enabled, true);
  assert.equal(tr.paused, false);
  assert.equal(tr.fireCount, 0);
});
