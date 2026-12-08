import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "../../..");

test("Cargo workspace, desktop npm package, and tauri.conf.json share the exact release version", () => {
  const cargoToml = readFileSync(resolve(ROOT, "Cargo.toml"), "utf8");
  const pkgJson = JSON.parse(readFileSync(resolve(ROOT, "apps/desktop/package.json"), "utf8")) as {
    version: string;
    license: string;
  };
  const tauriConf = JSON.parse(
    readFileSync(resolve(ROOT, "apps/desktop/src-tauri/tauri.conf.json"), "utf8"),
  ) as {
    productName: string;
    version: string;
    identifier: string;
    app: { security: { csp: string } };
    bundle: {
      targets: string[];
      icon: string[];
      macOS: { minimumSystemVersion: string; entitlements: string };
    };
  };

  const cargoMatch = /\[workspace\.package\]\s+version\s*=\s*"([^"]+)"/.exec(cargoToml);
  assert.ok(cargoMatch, "Expected [workspace.package] version in Cargo.toml");
  assert.equal(tauriConf.version, cargoMatch[1]);
  assert.equal(pkgJson.version, cargoMatch[1]);
  assert.equal(pkgJson.license, "AGPL-3.0-only");
  assert.equal(tauriConf.identifier, "com.nexonictechnologies.ai");
  assert.deepEqual(tauriConf.bundle.targets, ["app", "dmg"]);
  assert.equal(tauriConf.bundle.macOS.minimumSystemVersion, "13.0");
  assert.ok(existsSync(resolve(ROOT, "apps/desktop/src-tauri", tauriConf.bundle.macOS.entitlements)));

  for (const relIcon of tauriConf.bundle.icon) {
    assert.ok(
      existsSync(resolve(ROOT, "apps/desktop/src-tauri", relIcon)),
      `Missing bundle icon: ${relIcon}`,
    );
  }

  const csp = tauriConf.app.security.csp;
  for (const directive of ["default-src 'self'", "base-uri 'self'", "object-src 'none'", "frame-ancestors 'none'", "form-action 'self'"]) {
    assert.ok(csp.includes(directive), `Missing CSP hardening directive: ${directive}`);
  }
});

test("model bundle config includes required runtime artifacts and excludes removed helpers", () => {
  const modelConf = JSON.parse(
    readFileSync(resolve(ROOT, "apps/desktop/src-tauri/tauri.model.conf.json"), "utf8"),
  ) as { bundle: { resources: Record<string, string> } };
  const values = Object.values(modelConf.bundle.resources);

  for (const required of [
    "models/qwen3.5-2b-q4_k_m.gguf",
    "models/multilingual-e5-small-q8_0.gguf",
    "helpers/nexonic-listen",
    "helpers/nexonic-see",
  ]) {
    assert.ok(values.includes(required), `Missing bundled resource in tauri.model.conf.json: ${required}`);
  }
  assert.ok(!values.some((v) => v.includes("nexonic-avatar")), "Removed nexonic-avatar helper must stay excluded");
  assert.ok(!values.some((v) => v.includes("nexonic-voice")), "Legacy nexonic-voice helper must stay excluded");

  const winConf = JSON.parse(
    readFileSync(resolve(ROOT, "apps/desktop/src-tauri/tauri.models-desktop.conf.json"), "utf8"),
  ) as { bundle: { resources: Record<string, string> } };
  const winValues = Object.values(winConf.bundle.resources);
  for (const required of [
    "models/qwen3.5-2b-q4_k_m.gguf",
    "models/multilingual-e5-small-q8_0.gguf",
  ]) {
    assert.ok(winValues.includes(required), `Missing bundled resource in tauri.models-desktop.conf.json: ${required}`);
  }
  assert.ok(!winValues.some((v) => v.includes("helpers/")), "macOS Swift helpers must stay excluded on Windows");
});

test("packaging and CI verification shell scripts pass bash syntax validation", () => {
  for (const rel of [
    "README.md",
    "docs/EVALUATION.md",
    "docs/WINDOWS_ROADMAP.md",
    "docs/MILESTONES.md",
    "docs/IMPLEMENTATION_STATUS.md",
    "scripts/verify-dmg.sh",
    "scripts/build-helpers.sh",
    "scripts/prepare-models.sh",
    "scripts/build-embed-model.sh",
    "scripts/owner-policy.sh",
    "scripts/release-preflight.sh",
  ]) {
    const abs = resolve(ROOT, rel);
    assert.ok(existsSync(abs), `Missing file: ${rel}`);
    if (rel.endsWith(".sh")) execFileSync("bash", ["-n", abs]);
  }
});
