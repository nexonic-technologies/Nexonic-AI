import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_MASCOT_PREFS,
  HIT_ZONE_REACTIONS,
  computeGaze,
  sanitizeMascotPrefs,
  timeGreeting,
} from "../src/lib/mascot.ts";

test("mascot prefs defaults and sanitization preserve safe boundaries", () => {
  assert.equal(DEFAULT_MASCOT_PREFS.autoOnMinimize, true);
  assert.equal(DEFAULT_MASCOT_PREFS.cameraGaze, false);
  assert.equal(DEFAULT_MASCOT_PREFS.screenAccess, "ask");

  const sanitized = sanitizeMascotPrefs({
    enabled: false,
    autoOnMinimize: false,
    screenAccess: "unsafe_mode" as unknown as "off",
    side: "top" as unknown as "left",
    cameraGaze: true,
  });
  assert.equal(sanitized.enabled, false);
  assert.equal(sanitized.autoOnMinimize, false);
  assert.equal(sanitized.screenAccess, "ask");
  assert.equal(sanitized.side, "right");
  assert.equal(sanitized.cameraGaze, true);
});

test("computeGaze centers at origin and clamps eye & head tilt range", () => {
  const zero = computeGaze(0, 0);
  assert.deepEqual(zero, { ex: 0, ey: 0, tilt: 0 });

  const far = computeGaze(5000, -5000);
  assert.ok(Math.abs(far.ex) <= 6 && far.ex > 0);
  assert.ok(Math.abs(far.ey) <= 4.5 && far.ey < 0);
  assert.equal(far.tilt, 6);
});

test("hit zones cover full Nexo anatomy and timeGreeting personalizes Nexo", () => {
  for (const zone of ["antenna", "visor", "head", "chest", "armL", "armR", "feet"] as const) {
    assert.ok(HIT_ZONE_REACTIONS[zone].label.length > 0);
  }
  assert.match(timeGreeting("Nexo", 9), /Good morning!.*Nexo/);
  assert.match(timeGreeting("Nexo", 20), /Good evening!.*Nexo/);
});
