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

test("on a slow computer the pictures leave most of the time free, on a fast one they never do", async () => {
  const { Pacer } = await import("../src/lib/pace.ts");
  /** Frames as they really come: `cost` ms after one that was drawn, 16 ms after one that was not. */
  const run = (cost: number, calm: boolean) => {
    const p = new Pacer();
    let now = 0;
    let drawn = 0;
    let busy = 0;
    while (now < 20_000) {
      const yes = p.due(now, calm);
      assert.equal(p.due(now, calm), yes, "the same answer for every picture of a frame");
      if (yes) { drawn += 1; busy += cost; }
      now += yes ? cost : 16;
    }
    return { fps: drawn / 20, busy: busy / now };
  };
  assert.ok(run(16.7, false).fps > 59, "full speed");
  assert.ok(run(16.7, true).fps <= 10.5, "calm");
  const slow = run(250, false);
  assert.ok(slow.busy < 0.35 && slow.fps > 0.5, JSON.stringify(slow));
  assert.ok(run(60, false).busy < 0.4);
});
