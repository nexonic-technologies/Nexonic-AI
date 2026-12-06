import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  checkContextPermission,
  CONTEXT_FILE_ACCEPT,
  CONTEXT_MENU_ITEMS,
  contextBrainSummary,
  contextFromCamera,
  contextFromScreen,
  contextFromText,
} from "../src/lib/contextTools.ts";
import type { BrainStatus, PermissionsView } from "../src/lib/ipc.ts";

const SRC_ROOT = resolve(import.meta.dirname, "..", "src");

test("contextTools exposes all 6 Phase D / M14 capabilities and enforces emergency stop & permission gates", () => {
  const ids = CONTEXT_MENU_ITEMS.map((item) => item.id);
  assert.deepEqual(ids, ["look", "selection", "file", "search", "website", "camera"]);
  assert.ok(CONTEXT_FILE_ACCEPT.includes(".pdf") && CONTEXT_FILE_ACCEPT.includes(".md"));

  const permsGranted: PermissionsView = {
    stopped: false,
    items: [
      { capability: "Screen", granted: true },
      { capability: "FilesAndFolders", granted: true },
    ],
  };
  assert.equal(checkContextPermission(false, permsGranted, "Screen"), "not_desktop");
  assert.equal(checkContextPermission(true, { ...permsGranted, stopped: true }, "Screen"), "stopped");
  assert.equal(checkContextPermission(true, permsGranted, "Screen"), "ok");
  assert.equal(checkContextPermission(true, permsGranted, "Camera"), "denied");
});

test("context formatters and brain disclosure handle screen, selection, website, camera, local & cloud brains", () => {
  const scr = contextFromScreen({
    app: "Safari",
    title: "Release Checklist",
    text: "All 14 checks passed",
    truncated: false,
    preview: "data:image/jpeg;base64,AAA",
  });
  assert.equal(scr.label, "Screen · Safari — Release Checklist");
  assert.equal(scr.source, "Safari — Release Checklist");
  assert.equal(scr.preview, "data:image/jpeg;base64,AAA");
  assert.match(scr.ask ?? "", /on my screen/i);

  const web = contextFromText("world", "A website", {
    label: "Website · example.com",
    text: "Clean text",
    truncated: true,
  });
  assert.equal(web.source, "example.com");
  assert.equal(web.truncated, true);

  const cam = contextFromCamera({ label: "Camera · 1 photo", text: "Whiteboard notes", truncated: false });
  assert.equal(cam.source, "One photo, taken just now");
  assert.match(cam.ask ?? "", /What does this say/);

  const localBrain: BrainStatus = {
    active: "local",
    ready: true,
    local: { name: "Qwen3.5 2B", licence: "Apache-2.0", sizeBytes: 1_280_000_000, installed: true, supported: true, loaded: true, contextTokens: 16_384, embeddings: true },
    providers: [{ id: "anthropic", name: "Claude", connected: true, note: "" }],
    fallbackAny: false,
    pictures: false,
    openrouterAllowPaid: false,
    showReasoning: true,
  };
  assert.deepEqual(contextBrainSummary(localBrain), { name: "Qwen3.5 2B on this device", cloud: false });
  assert.deepEqual(contextBrainSummary({ ...localBrain, active: "anthropic" }), { name: "Claude", cloud: true });
});

test("Ambient.tsx and App.tsx share useContextCapture, ContextTrigger, and ContextDialogs", () => {
  const ambientSrc = readFileSync(resolve(SRC_ROOT, "Ambient.tsx"), "utf8");
  const appSrc = readFileSync(resolve(SRC_ROOT, "App.tsx"), "utf8");
  for (const src of [ambientSrc, appSrc]) {
    assert.match(src, /useContextCapture/);
    assert.match(src, /<ContextTrigger\b/);
    assert.match(src, /<ContextDialogs\b/);
  }
  assert.match(ambientSrc, /closeAnyModal/);
  assert.match(ambientSrc, /onDrop=/);
});
