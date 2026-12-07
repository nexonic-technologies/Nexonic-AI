import type { BrainStatus, Capability, MemorySummary, PermissionsView } from "./ipc";
import { ai } from "./assistant";

export type CognitiveNodeId = "Reasoning" | "Perception" | "Memory" | "Planning" | "Learning" | "Action";

export type NodeTelemetryState = {
  id: CognitiveNodeId;
  status: string;
  active: boolean;
  ready: boolean;
};

export interface TelemetryInput {
  desktop: boolean;
  brain: BrainStatus | null;
  perms: PermissionsView | null;
  memoryInfo: MemorySummary | null;
  memConsent: boolean | null;
  activeRoutines: number;
  convoBusy: boolean;
  convoWaiting: "Nexo" | null;
  convoSpeaking: "Nexo" | null;
  convoActiveBrain: string | null;
  hearing: boolean;
  reading: string | null;
  actionActive: boolean;
  /** M109: real pulses per faculty (from the `cognition` stream). */
  live?: Partial<Record<CognitiveNodeId, { count: number; last: { label: string; at: number } | null }>>;
  /** Wall clock in ms, for pulse ages (tests pass a fixed value). */
  nowMs?: number;
}

/** A pulse this recent lights its node as working. */
export const LIVE_SECS = 4;
/** A pulse this recent is what the node says it just did. */
const RECENT_SECS = 90;

function age(input: TelemetryInput, id: CognitiveNodeId): number {
  const last = input.live?.[id]?.last;
  return last ? Math.max(0, (input.nowMs ?? Date.now()) / 1000 - last.at) : Infinity;
}

/** M109: overlay what each faculty really just did on its summary. */
function withLive(input: TelemetryInput, n: NodeTelemetryState): NodeTelemetryState {
  const l = input.live?.[n.id];
  if (!l) return n;
  const a = age(input, n.id);
  const lifetime = l.count > 0 ? ` · ${l.count.toLocaleString()} so far` : "";
  return {
    ...n,
    active: n.active || a < LIVE_SECS,
    ready: n.ready || l.count > 0,
    status: a < RECENT_SECS && l.last ? `${l.last.label} · just now${lifetime}` : `${n.status}${lifetime}`,
  };
}

const AWARENESS_CAPS: Capability[] = [
  "Microphone",
  "Screen",
  "Camera",
  "FilesAndFolders",
  "Applications",
  "WebsiteContext",
];

function isGranted(perms: PermissionsView | null, cap: Capability): boolean {
  return Boolean(perms && !perms.stopped && perms.items.some((i) => i.capability === cap && i.granted));
}

function brainName(brain: BrainStatus | null): string {
  if (!brain) return "No brain loaded";
  if (brain.active === "local") return `${brain.local.name} · on device`;
  const rt = brain.localRuntimes?.find((r) => r.id === brain.active);
  if (rt) return `${rt.name}${rt.model ? ` · ${rt.model}` : ""} (localhost)`;
  return brain.providers.find((p) => p.id === brain.active)?.name ?? brain.active;
}

/** Computes live, honest telemetry summaries and active flags for all six cognitive nodes. */
export function resolveNodeTelemetry(input: TelemetryInput): Record<CognitiveNodeId, NodeTelemetryState> {
  const { desktop, brain, perms, memoryInfo, memConsent, activeRoutines, convoBusy, convoWaiting, convoSpeaking, convoActiveBrain, hearing, reading, actionActive } = input;
  const stopped = Boolean(perms?.stopped);

  const liveReasoningBrain = convoActiveBrain ?? brainName(brain);
  const reasoningActive = Boolean(convoWaiting || convoSpeaking);
  const reasoningStatus = convoWaiting
    ? `${convoWaiting} reasoning (${liveReasoningBrain})`
    : convoSpeaking
      ? `${convoSpeaking} replying (${liveReasoningBrain})`
      : brain?.ready
        ? `Ready · ${brainName(brain)}`
        : !desktop
          ? "Browser preview · launch desktop app for local inference"
          : "Choose a local or cloud brain in Intelligence";

  const perceptionGrants = AWARENESS_CAPS.filter((c) => isGranted(perms, c)).length;
  const perceptionActive = Boolean(hearing || reading);
  const perceptionStatus = hearing
    ? "Listening through microphone"
    : reading
      ? `Reading ${reading} on request`
      : stopped
        ? "Paused by emergency stop"
        : perceptionGrants > 0
          ? `${perceptionGrants} awareness switch${perceptionGrants === 1 ? "" : "es"} granted (on-demand)`
          : "Camera, microphone and screen are off";

  const count = memoryInfo?.userVisible ?? null;
  const memoryStatus = memoryInfo?.storage_error
    ? "Temporary store · encrypted storage unavailable (see Memory panel)"
    : memoryInfo?.persistent
      ? `${count ?? 0} stored · sealed NXDBV1 vault${memConsent ? " · saving conversations" : ""}`
      : desktop
        ? "Isolation active · encrypted SQLite"
        : "Browser preview · desktop storage unavailable";

  const planningActive = Boolean(convoBusy && !hearing);
  const planningStatus = convoBusy
    ? `Planning ${ai()} response turn`
    : activeRoutines > 0
      ? `${activeRoutines} active routine${activeRoutines === 1 ? "" : "s"} · ready for workflows`
      : brain?.ready
        ? "Ready for tasks, routines & multi-step plans"
        : "Waiting for a brain or active routine";

  const memLearnOn = isGranted(perms, "AutomaticMemoryLearning");
  const skillAcqOn = isGranted(perms, "AutomaticSkillAcquisition");
  const learningCount = [memLearnOn, skillAcqOn].filter(Boolean).length;
  const learningStatus = stopped
    ? "Paused by emergency stop"
    : learningCount > 0
      ? `${[
          memLearnOn ? "memory learning" : "",
          skillAcqOn ? "skills" : "",
        ].filter(Boolean).join(" · ")} active`
      : "On-device learning paused — enable in Evolution or Awareness";

  const autoGranted = isGranted(perms, "ComputerAutomation");
  const actionStatus = actionActive
    ? "Executing confirmed desktop workflow step"
    : stopped
      ? "Paused by emergency stop"
      : autoGranted
        ? "Confirmed apps, typing, clicks & 1–8 step workflows ready"
        : "Computer automation is off";

  const out: Record<CognitiveNodeId, NodeTelemetryState> = {
    Reasoning: { id: "Reasoning", status: reasoningStatus, active: reasoningActive, ready: Boolean(brain?.ready) },
    Perception: { id: "Perception", status: perceptionStatus, active: perceptionActive, ready: perceptionGrants > 0 },
    Memory: { id: "Memory", status: memoryStatus, active: false, ready: Boolean(memoryInfo?.persistent) },
    Planning: { id: "Planning", status: planningStatus, active: planningActive, ready: Boolean(brain?.ready || activeRoutines > 0) },
    Learning: { id: "Learning", status: learningStatus, active: false, ready: learningCount > 0 },
    Action: { id: "Action", status: actionStatus, active: actionActive, ready: autoGranted },
  };
  for (const k of Object.keys(out) as CognitiveNodeId[]) out[k] = withLive(input, out[k]);
  return out;
}

/** Returns the highest-priority currently active cognitive node for Core focus bands. */
export function activeTelemetryNode(input: TelemetryInput): CognitiveNodeId | null {
  if (input.actionActive) return "Action";
  if (input.hearing || input.reading) return "Perception";
  if (input.convoWaiting) return "Reasoning";
  if (input.convoSpeaking || input.convoBusy) return "Planning";
  // M109: otherwise the faculty that most recently did real work, briefly
  let best: CognitiveNodeId | null = null;
  let bestAge = 2.5;
  for (const id of Object.keys(input.live ?? {}) as CognitiveNodeId[]) {
    const a = age(input, id);
    if (a < bestAge) { best = id; bestAge = a; }
  }
  return best;
}
