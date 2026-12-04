/** Pure helpers for M71 Scoped Project Memory Spaces, Proactive Stream & Parallel Tasks. */

import type { ParallelGoalRun, ParallelStepInput, SpacesState } from "./ipc";

export const MAX_PARALLEL_WORKERS = 4;

export const WEB_EMPTY_SPACES: SpacesState = {
  spaces: [],
  activeSpaceId: null,
  stream: [],
};

export function validateSpaceInput(name: string): string | null {
  if (name.trim().length < 2) return "Project space name must be at least 2 characters.";
  return null;
}

export function validateParallelSteps(goal: string, steps: ParallelStepInput[]): string | null {
  if (!goal.trim()) return "Describe the multi-part goal for Nexo first.";
  if (steps.length === 0) return "Add at least 1 read-only task step.";
  if (steps.length > MAX_PARALLEL_WORKERS) return `Nexo runs at most ${MAX_PARALLEL_WORKERS} parallel workers per goal.`;
  if (steps.some((s) => !s.target.trim())) return "Every worker step needs a target path or URL.";
  return null;
}

export function createWebParallelRun(goal: string, steps: ParallelStepInput[]): ParallelGoalRun {
  const now = Math.floor(Date.now() / 1000);
  const tasks = steps.map((s, idx) => ({
    id: `wt-${idx + 1}`,
    kind: s.kind,
    target: s.target.trim(),
    status: "done",
    summary: `Preview read-only check (${s.kind} -> ${s.target.trim()}) ready in desktop app.`,
    elapsedMs: 12 + idx * 4,
  }));
  return {
    id: `prun-${now}`,
    goal: goal.trim(),
    startedAt: now,
    completedAt: now,
    status: "done",
    consolidated: `Nexo unified ${tasks.length}/${tasks.length} read-only worker checks under One Nexo.`,
    tasks,
  };
}
