import test from "node:test";
import assert from "node:assert/strict";
import { EMPTY_GROWTH, describeGrowth, growthFrom } from "../src/lib/growth.ts";

test("growth levels start at zero and rise on a log scale without saturating early", () => {
  assert.equal(EMPTY_GROWTH.memoryK, 0);
  const small = growthFrom(10, 2, 0, 5);
  const big = growthFrom(400, 90, 10, 300);
  assert.ok(small.memoryK > 0.3 && small.memoryK < 0.5);
  assert.ok(big.memoryK === 1 && big.knowledgeK === 1 && big.experienceK === 1);
  assert.ok(growthFrom(10000, 0, 0, 0).memoryK <= 1);
  assert.ok(growthFrom(-5, 0, 0, 0).memoryK === 0);
});

test("growth description names every real count", () => {
  assert.equal(describeGrowth(growthFrom(3, 1, 2, 7)), "3 memories · 1 things learned · 2 skills · 7 tasks done");
});
