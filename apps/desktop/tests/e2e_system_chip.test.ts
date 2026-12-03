import test from "node:test";
import assert from "node:assert/strict";
import { chipShort, isAppleOs, systemTooltip } from "../src/lib/systemChip.ts";

test("isAppleOs enables the Apple glyph only on macOS/Darwin", () => {
  assert.equal(isAppleOs("Darwin"), true);
  assert.equal(isAppleOs("macOS"), true);
  assert.equal(isAppleOs("Android"), false);
  assert.equal(isAppleOs("Windows"), false);
  assert.equal(isAppleOs("Linux"), false);
});

test("chipShort summarizes Silicon, mobile, desktop, and fallback labels cleanly", () => {
  assert.equal(chipShort("Apple M5", "Darwin"), "M5");
  assert.equal(chipShort("Apple M4 Max", "macOS"), "M4 Max");
  assert.equal(chipShort("Qualcomm Snapdragon 8 Gen 3", "Android"), "Snapdragon 8");
  assert.equal(chipShort("Unknown processor", "Android"), "Android");
  assert.equal(chipShort("Unknown processor", "Windows"), "Win");
  assert.equal(chipShort("Unknown processor", "Linux"), "Linux");
  assert.equal(chipShort("AMD Ryzen 7 7840U", "Windows"), "Ryzen 7");
  assert.equal(chipShort("Intel Core i7-1360P", "Linux"), "Core i7");
});

test("systemTooltip uses unified memory on Apple hosts and memory elsewhere", () => {
  const macTip = systemTooltip(
    {
      chip: "Apple M5",
      cpuCores: 10,
      memoryBytes: 16e9,
      osName: "Darwin",
      osVersion: "25.0",
      arch: "aarch64",
      appVersion: "0.3.0",
    },
    "16.0 GB",
  );
  assert.ok(macTip?.includes("unified memory"));

  const androidTip = systemTooltip(
    {
      chip: "Unknown processor",
      cpuCores: 8,
      memoryBytes: 8e9,
      osName: "Android",
      osVersion: "15",
      arch: "aarch64",
      appVersion: "0.3.0",
    },
    "8.0 GB",
  );
  assert.ok(androidTip && !androidTip.includes("unified memory"));
  assert.ok(androidTip?.includes("8.0 GB memory"));
});
