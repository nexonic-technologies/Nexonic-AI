import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_SANDBOX_STEPS,
  WEB_DEFAULT_CONNECTORS,
  countEnabledConnectors,
  isPublicHttpsUrl,
  maskSecretPreview,
  validateConnectorForm,
  validateSandboxForm,
  validateVaultSecret,
} from "../src/lib/cuaAndConnectors.ts";

test("isPublicHttpsUrl rejects insecure http and local/private SSRF hosts", () => {
  assert.equal(isPublicHttpsUrl("https://github.com/nexonic-technologies"), true);
  assert.equal(isPublicHttpsUrl("http://example.com"), false);
  assert.equal(isPublicHttpsUrl("https://localhost:3000"), false);
  assert.equal(isPublicHttpsUrl("https://127.0.0.1/admin"), false);
  assert.equal(isPublicHttpsUrl("https://169.254.169.254/latest"), false);
});

test("validateSandboxForm enforces goal, HTTPS URL, and <= 8 step cap", () => {
  const step = { kind: "extract_dom" as const, target: "main" };
  assert.ok(validateSandboxForm("", "https://example.com", [step]));
  assert.ok(validateSandboxForm("Inspect", "http://127.0.0.1", [step]));
  assert.ok(validateSandboxForm("Inspect", "https://example.com", []));
  assert.equal(validateSandboxForm("Inspect", "https://example.com", [step]), null);

  assert.equal(MAX_SANDBOX_STEPS, 8);
  assert.ok(validateSandboxForm("Inspect", "https://example.com", Array(9).fill(step)));
});

test("zero-exposure vault helpers validate domain and mask raw secret strings", () => {
  assert.ok(validateVaultSecret("A", "github.com", "pw"));
  assert.ok(validateVaultSecret("GitHub", "localhost", "pw"));
  assert.ok(validateVaultSecret("GitHub", "github.com", "  "));
  assert.equal(validateVaultSecret("GitHub", "github.com", "secret-token-12345"), null);

  const masked = maskSecretPreview("secret-token-12345");
  assert.equal(masked.includes("token"), false);
  assert.equal(masked, "secr…2345");
  assert.equal(maskSecretPreview("short"), "••••");
});

test("connectors start offline/disabled by default and require public HTTPS endpoints", () => {
  assert.equal(WEB_DEFAULT_CONNECTORS.offlineDefault, true);
  assert.equal(WEB_DEFAULT_CONNECTORS.connectors.length, 6);
  assert.equal(countEnabledConnectors(WEB_DEFAULT_CONNECTORS.connectors), 0);
  assert.ok(validateConnectorForm("http://slack.com/api"));
  assert.equal(validateConnectorForm("https://slack.com/api"), null);
});
