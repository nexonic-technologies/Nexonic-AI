import test from "node:test";
import assert from "node:assert/strict";
import { activeTelemetryNode, resolveNodeTelemetry, type TelemetryInput } from "../src/lib/telemetry.ts";

const BASE: TelemetryInput = {
  desktop: true,
  brain: {
    active: "local",
    ready: true,
    local: { name: "Qwen3.5 2B", licence: "Apache-2.0", sizeBytes: 1_280_000_000, installed: true, supported: true, loaded: true, contextTokens: 16_384, embeddings: true },
    providers: [],
    fallbackAny: false,
    pictures: false,
  },
  perms: {
    stopped: false,
    items: [
      { capability: "Microphone", granted: true },
      { capability: "Screen", granted: true },
      { capability: "AutomaticMemoryLearning", granted: true },
      { capability: "AutomaticSkillAcquisition", granted: true },
      { capability: "ComputerAutomation", granted: true },
    ],
  },
  memoryInfo: { userVisible: 14, encrypted: true, persistent: true },
  memConsent: true,
  activeRoutines: 2,
  convoBusy: false,
  convoWaiting: null,
  convoSpeaking: null,
  convoActiveBrain: null,
  hearing: false,
  reading: null,
  actionActive: false,
};

test("resolveNodeTelemetry reports real local brain, memory, learning, and automation status when desktop is active", () => {
  const map = resolveNodeTelemetry(BASE);
  assert.match(map.Reasoning.status, /Qwen3\.5 2B/);
  assert.equal(map.Reasoning.ready, true);
  assert.equal(map.Reasoning.active, false);

  assert.match(map.Perception.status, /2 awareness switches granted/);
  assert.match(map.Memory.status, /14 stored · sealed NXDBV1 vault · saving conversations/);
  assert.match(map.Planning.status, /2 active routines/);
  assert.match(map.Learning.status, /memory learning · skills active/);
  assert.match(map.Action.status, /Confirmed apps, typing, clicks/);
  assert.equal(activeTelemetryNode(BASE), null);
});

test("live subsystem activity drives active node focus in priority order without faking idle events", () => {
  assert.equal(activeTelemetryNode({ ...BASE, convoWaiting: "Nexo", convoBusy: true }), "Reasoning");
  assert.equal(activeTelemetryNode({ ...BASE, convoSpeaking: "Nexo", convoBusy: true }), "Planning");
  assert.equal(activeTelemetryNode({ ...BASE, hearing: true, convoBusy: true }), "Perception");
  assert.equal(activeTelemetryNode({ ...BASE, actionActive: true, hearing: true }), "Action");

  const fallbackReasoning = resolveNodeTelemetry({
    ...BASE,
    convoWaiting: "Nexo",
    convoBusy: true,
    convoActiveBrain: "Anthropic · fallback",
  });
  assert.equal(fallbackReasoning.Reasoning.status, "Nexo reasoning (Anthropic · fallback)");

  const stopped = resolveNodeTelemetry({
    ...BASE,
    perms: { stopped: true, items: [] },
    brain: null,
    desktop: false,
  });
  assert.match(stopped.Reasoning.status, /Browser preview/);
  assert.match(stopped.Perception.status, /emergency stop/i);
  assert.match(stopped.Learning.status, /emergency stop/i);
  assert.match(stopped.Action.status, /emergency stop/i);
});

test("M109: a real pulse lights its node, says what it just did and becomes the focus", () => {
  const now = 1_000_000_000;
  const input: TelemetryInput = {
    ...BASE,
    live: { Memory: { count: 42, last: { label: "Saved this conversation into the core", at: now / 1000 - 1 } } },
    nowMs: now,
  };
  const map = resolveNodeTelemetry(input);
  assert.equal(map.Memory.active, true);
  assert.match(map.Memory.status, /Saved this conversation into the core · just now · 42 so far/);
  assert.equal(map.Learning.active, false);
  assert.equal(activeTelemetryNode(input), "Memory");
  const later = { ...input, nowMs: now + 10_000 };
  assert.equal(resolveNodeTelemetry(later).Memory.active, false);
  assert.equal(activeTelemetryNode(later), null);
});
