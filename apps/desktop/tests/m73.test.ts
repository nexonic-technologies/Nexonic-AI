import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_LOCAL_PROBES,
  DEFAULT_LOCAL_RUNTIMES,
  isLoopbackUrl,
  validateLocalRuntimeInput,
} from "../src/lib/localRuntimes.ts";
import { buildFallbackChain, describeActiveBrain } from "../src/lib/brainUi.ts";
import type { BrainStatus } from "../src/lib/ipc.ts";

test("isLoopbackUrl permits only localhost / 127.0.0.1 / [::1] and blocks remote URLs", () => {
  assert.equal(isLoopbackUrl("http://127.0.0.1:11434"), true);
  assert.equal(isLoopbackUrl("http://localhost:1234"), true);
  assert.equal(isLoopbackUrl("http://[::1]:11434"), true);
  assert.equal(isLoopbackUrl("https://api.openai.com/v1"), false);
  assert.equal(isLoopbackUrl("http://10.0.0.5:11434"), false);
  assert.equal(DEFAULT_LOCAL_RUNTIMES.length, 2);
  assert.equal(DEFAULT_LOCAL_PROBES.length, 2);
});

test("validateLocalRuntimeInput checks loopback URL and model identifier", () => {
  assert.ok(validateLocalRuntimeInput("https://example.com", "llama3.2"));
  assert.ok(validateLocalRuntimeInput("http://127.0.0.1:11434", ""));
  assert.ok(validateLocalRuntimeInput("http://127.0.0.1:11434", "bad model"));
  assert.equal(validateLocalRuntimeInput("http://127.0.0.1:11434", "llama3.2:latest"), null);
});

test("describeActiveBrain and buildFallbackChain surface Ollama and LM Studio cleanly", () => {
  const status: BrainStatus = {
    active: "ollama",
    ready: true,
    local: {
      name: "Qwen3.5 2B",
      licence: "Apache-2.0",
      sizeBytes: 1280835840,
      installed: true,
      supported: true,
      loaded: false,
      embeddings: true,
    },
    localRuntimes: [
      { id: "ollama", name: "Ollama", baseUrl: "http://127.0.0.1:11434", model: "qwen2.5-coder:7b" },
      { id: "lmstudio", name: "LM Studio", baseUrl: "http://127.0.0.1:1234", model: "" },
    ],
    providers: [],
    fallbackAny: false,
    pictures: false,
    openrouterAllowPaid: false,
    showReasoning: true,
  };
  const summary = describeActiveBrain(status);
  assert.equal(summary.label, "Ollama · qwen2.5-coder:7b");
  assert.equal(summary.ready, true);
  assert.equal(summary.privacyTag, "Offline · localhost");

  const chain = buildFallbackChain(status);
  assert.deepEqual(chain, ["Ollama · qwen2.5-coder:7b (localhost)", "Qwen3.5 2B (offline)"]);
});
