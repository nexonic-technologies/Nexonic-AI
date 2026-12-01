import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { SCREENS } from "../src/screens/meta.ts";

const ROOT = resolve(import.meta.dirname, "../../..");

test("every frontend invoke() command in ipc.ts is registered in Rust generate_handler!", () => {
  const ipcSrc = readFileSync(resolve(ROOT, "apps/desktop/src/lib/ipc.ts"), "utf8");
  const libRsSrc = readFileSync(resolve(ROOT, "apps/desktop/src-tauri/src/lib.rs"), "utf8");

  const handlerMatch = /invoke_handler\(tauri::generate_handler!\[([\s\S]*?)\]\)/.exec(libRsSrc);
  assert.ok(handlerMatch, "Expected tauri::generate_handler![...] in lib.rs");

  const registered = new Set(
    handlerMatch[1]!
      .split(",")
      .map((entry) => entry.trim())
      .filter(Boolean)
      .map((entry) => entry.split("::").pop()!.trim()),
  );
  assert.ok(registered.size >= 40, `Expected >=40 registered Tauri commands, got ${registered.size}`);

  const invoked = [...ipcSrc.matchAll(/\b(?:call|invoke)(?:<[^>]*>)?\(\s*"([a-z0-9_]+)"/g)].map((m) => m[1]!);
  assert.ok(invoked.length >= 40, `Expected >=40 IPC calls in ipc.ts, got ${invoked.length}`);

  const missing = [...new Set(invoked)].filter((cmd) => !registered.has(cmd));
  assert.deepEqual(missing, [], `Frontend invokes unregistered Rust commands: ${missing.join(", ")}`);
});

test("all 20 design coverage matrix screens match screens/meta.ts", () => {
  assert.equal(SCREENS.length, 20);
  const nums = SCREENS.map((s) => s.n);
  const ids = SCREENS.map((s) => s.id);
  assert.equal(new Set(nums).size, 20);
  assert.equal(new Set(ids).size, 20);
  assert.equal(nums[0], "01");
  assert.equal(nums[19], "20");

  const matrix = readFileSync(resolve(ROOT, "docs/DESIGN_COVERAGE_MATRIX.md"), "utf8");
  for (const screen of SCREENS) {
    assert.ok(
      matrix.includes(`| ${screen.n} |`),
      `Screen ${screen.n} (${screen.title}) missing from docs/DESIGN_COVERAGE_MATRIX.md`,
    );
  }
});

test("personalization palettes align across CSS design tokens and Rust backend validation", () => {
  const tokensCss = readFileSync(resolve(ROOT, "packages/design-system/src/tokens.css"), "utf8");
  const personalizeRs = readFileSync(resolve(ROOT, "apps/desktop/src-tauri/src/personalize.rs"), "utf8");

  for (const accent of ["aurora", "cobalt", "violet"]) {
    assert.ok(tokensCss.includes(`[data-accent="${accent}"]`), `Missing CSS tokens for accent "${accent}"`);
    assert.ok(tokensCss.includes(`[data-theme="light"][data-accent="${accent}"]`), `Missing Light theme CSS tokens for "${accent}"`);
    assert.ok(personalizeRs.includes(`"${accent}"`), `Missing Rust validation for accent "${accent}"`);
  }
  assert.ok(personalizeRs.includes(`"classic"`), 'Missing Rust validation for "classic" accent');
});
