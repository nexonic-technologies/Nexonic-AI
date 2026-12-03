import test from "node:test";
import assert from "node:assert/strict";
import { buildFallbackChain, describeActiveBrain } from "../src/lib/brainUi.ts";
import type { BrainProvider, BrainStatus } from "../src/lib/ipc.ts";

function makeProvider(overrides: Partial<BrainProvider> = {}): BrainProvider {
  return {
    id: "gemini",
    name: "Google Gemini",
    free: false,
    note: "",
    keyUrl: "https://aistudio.google.com/apikey",
    defaultModel: "gemini-2.5-flash",
    model: "gemini-2.5-flash",
    presets: [{ id: "gemini-2.5-flash", label: "Fast + vision" }],
    seesPictures: true,
    hasKey: false,
    ...overrides,
  };
}

function makeStatus(overrides: Partial<BrainStatus> = {}): BrainStatus {
  return {
    active: "local",
    ready: true,
    local: {
      name: "Qwen3.5 2B",
      licence: "Apache-2.0",
      sizeBytes: 1_280_835_840,
      installed: true,
      supported: true,
      loaded: false,
      contextTokens: null,
      embeddings: true,
    },
    providers: [
      makeProvider({ id: "openrouter", name: "OpenRouter", free: true, model: "openrouter/free", hasKey: true }),
      makeProvider({ id: "gemini", name: "Google Gemini", hasKey: true }),
    ],
    fallbackAny: false,
    pictures: false,
    openrouterAllowPaid: false,
    showReasoning: true,
    ...overrides,
  };
}

test("describeActiveBrain guides download, key entry, and ready states accurately", () => {
  assert.equal(describeActiveBrain(null).nextAction, "desktop");

  const needsDownload = describeActiveBrain(
    makeStatus({
      active: "local",
      ready: false,
      local: { ...makeStatus().local, installed: false },
    }),
  );
  assert.equal(needsDownload.ready, false);
  assert.equal(needsDownload.nextAction, "download");
  assert.equal(needsDownload.privacyTag, "Offline · private");

  const localReady = describeActiveBrain(makeStatus({ active: "local", ready: true }));
  assert.equal(localReady.ready, true);
  assert.equal(localReady.nextAction, "ready");
  assert.equal(localReady.visionTag, "Text only");

  const openrouterFreeGuard = describeActiveBrain(
    makeStatus({
      active: "openrouter",
      openrouterAllowPaid: false,
    }),
  );
  assert.equal(openrouterFreeGuard.privacyTag, "Cloud · free-only guard");
  assert.equal(openrouterFreeGuard.visionTag, "Sees pictures");

  const missingKey = describeActiveBrain(
    makeStatus({
      active: "gemini",
      ready: false,
      providers: [makeProvider({ id: "gemini", hasKey: false })],
    }),
  );
  assert.equal(missingKey.ready, false);
  assert.equal(missingKey.nextAction, "key");
});

test("buildFallbackChain mirrors backend local-first and consent rules", () => {
  assert.deepEqual(buildFallbackChain(null), []);

  assert.deepEqual(
    buildFallbackChain(makeStatus({ active: "gemini", fallbackAny: false })),
    ["Google Gemini", "Qwen3.5 2B (offline)"],
  );

  assert.deepEqual(
    buildFallbackChain(makeStatus({ active: "gemini", fallbackAny: true })),
    ["Google Gemini", "Qwen3.5 2B (offline)", "OpenRouter"],
  );

  assert.deepEqual(
    buildFallbackChain(makeStatus({ active: "local", fallbackAny: false })),
    ["Qwen3.5 2B (offline)"],
  );
});
