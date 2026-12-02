import { test } from "node:test";
import assert from "node:assert/strict";
import { tiltFor } from "../src/lib/interact.ts";

test("tiltFor centres at zero, clamps to the max, and leans toward the cursor", () => {
  assert.deepEqual(tiltFor(50, 50, 100, 100, 6), { rx: 0, ry: 0 });
  const tl = tiltFor(0, 0, 100, 100, 6);
  assert.equal(tl.rx, 6); // top edge tips toward the viewer
  assert.equal(tl.ry, -6); // left edge tips toward the viewer
  const out = tiltFor(500, -500, 100, 100, 6);
  assert.equal(out.rx, 6);
  assert.equal(out.ry, 6);
  assert.deepEqual(tiltFor(10, 10, 0, 100, 6), { rx: 0, ry: 0 });
  assert.deepEqual(tiltFor(10, 10, 100, 100, 0), { rx: 0, ry: 0 });
});
