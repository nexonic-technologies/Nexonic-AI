import test from "node:test";
import assert from "node:assert/strict";
import { applyPulse, coreMass, FACULTY_ORDER, isFaculty } from "../src/lib/cognition.ts";

const empty = () => {
  const f = {} as Record<string, { count: number; last: null }>;
  for (const id of FACULTY_ORDER) f[id] = { count: 0, last: null };
  return { faculties: f, recent: [], coreMemories: 10 } as never;
};

test("a real pulse counts on its own faculty and is kept as the newest", () => {
  const s = applyPulse(empty(), { faculty: "Action", label: "Dark Mode on", at: 100, stored: true });
  assert.equal(s.faculties.Action.count, 1);
  assert.equal(s.faculties.Action.last?.label, "Dark Mode on");
  assert.equal(s.faculties.Memory.count, 0);
  assert.equal(s.recent[0]?.label, "Dark Mode on");
  assert.equal(s.coreMemories, 11);
});

test("unknown faculties are ignored and memory pulses do not double count the core", () => {
  const a = applyPulse(empty(), { faculty: "Dreaming", label: "x", at: 1, stored: true });
  assert.equal(a.recent.length, 0);
  const b = applyPulse(empty(), { faculty: "Memory", label: "Kept: x", at: 1, stored: true });
  assert.equal(b.coreMemories, 10);
  assert.ok(isFaculty("Learning") && !isFaculty("learning"));
});

test("core mass grows with memories and stays within 0..1", () => {
  assert.equal(coreMass(0), 0);
  assert.ok(coreMass(100) > coreMass(10));
  assert.equal(coreMass(1e9), 1);
});
