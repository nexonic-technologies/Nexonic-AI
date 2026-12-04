import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_PARALLEL_WORKERS,
  WEB_EMPTY_SPACES,
  createWebParallelRun,
  validateParallelSteps,
  validateSpaceInput,
} from "../src/lib/spacesAndParallel.ts";

test("validateSpaceInput requires at least 2 non-whitespace characters", () => {
  assert.ok(validateSpaceInput(""));
  assert.ok(validateSpaceInput(" a "));
  assert.equal(validateSpaceInput("Q4 Launch"), null);
  assert.deepEqual(WEB_EMPTY_SPACES, { spaces: [], activeSpaceId: null, stream: [] });
});

test("validateParallelSteps enforces 1..4 non-empty worker steps and goal", () => {
  assert.ok(validateParallelSteps("", [{ kind: "list_folder", target: "~/Desktop" }]));
  assert.ok(validateParallelSteps("Audit repo", []));
  assert.ok(validateParallelSteps("Audit repo", [{ kind: "read_file", target: "   " }]));

  assert.equal(MAX_PARALLEL_WORKERS, 4);
  const four = [
    { kind: "list_folder" as const, target: "~/Desktop" },
    { kind: "read_file" as const, target: "~/Desktop/a.md" },
    { kind: "read_file" as const, target: "~/Desktop/b.md" },
    { kind: "fetch_web" as const, target: "https://example.com" },
  ];
  assert.equal(validateParallelSteps("Audit notes", four), null);

  const five = [...four, { kind: "list_folder" as const, target: "~/Downloads" }];
  assert.ok(validateParallelSteps("Audit notes", five));
});

test("createWebParallelRun builds unified One Nexo summary with read-only steps", () => {
  const run = createWebParallelRun("  Summarize release docs  ", [
    { kind: "read_file", target: "~/Desktop/notes.md" },
    { kind: "fetch_web", target: "https://nexonictechnologies.com" },
  ]);
  assert.equal(run.goal, "Summarize release docs");
  assert.equal(run.status, "done");
  assert.equal(run.tasks.length, 2);
  assert.ok(run.consolidated.includes("One Nexo"));
  assert.equal(run.tasks[0].kind, "read_file");
  assert.equal(run.tasks[1].target, "https://nexonictechnologies.com");
});
