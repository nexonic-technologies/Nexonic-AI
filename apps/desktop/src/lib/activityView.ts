/** Helpers for M70 Live Activity View Timeline & Event-Driven Triggers. */

import type { EventTrigger, TimelineCategory, TimelineEvent, TriggerKind, TriggersState } from "./ipc";

export const TRIGGER_KIND_LABEL: Record<TriggerKind, string> = {
  new_mail: "Email",
  folder_watch: "Folder",
  web_diff: "Web page",
  before_meeting: "Meetings",
  countdown: "Countdown",
};

export const TRIGGER_PLACEHOLDER: Record<TriggerKind, string> = {
  new_mail: "from ali@example.com",
  before_meeting: "15",
  folder_watch: "~/Downloads",
  web_diff: "https://nexonictechnologies.com",
  countdown: "2026-12-31T18:00:00",
};

export const WEB_EMPTY_TRIGGERS: TriggersState = {
  triggers: [],
  timeline: [],
  stopped: false,
  watcherPaused: false,
};

export function validateWebTriggerInput(kind: TriggerKind, rawTitle: string, rawTarget: string): string | null {
  if (!rawTitle.trim()) return "Trigger title cannot be empty.";
  const target = rawTarget.trim();
  if (kind === "new_mail" || kind === "before_meeting") return null;
  if (!target) return "Trigger target cannot be empty.";
  if (kind === "folder_watch") {
    if (target.includes("..")) return "Folder path must stay inside your home folder.";
    return null;
  }
  if (kind === "web_diff") {
    if (!/^https?:\/\/[^/\s]+/i.test(target) || /^https?:\/\/(localhost|127\.|10\.|192\.168\.|169\.254\.)/i.test(target)) {
      return "Only public http(s) URLs are allowed.";
    }
    return null;
  }
  if (Number.isNaN(Date.parse(target)) && !/^\d{9,}$/.test(target)) {
    return "Enter a valid timestamp or date/time (e.g. 2026-12-31T18:00:00).";
  }
  return null;
}

export function filterTimelineEvents(
  timeline: TimelineEvent[],
  filter: "all" | TimelineCategory,
): TimelineEvent[] {
  const ordered = [...timeline].sort((a, b) => b.at - a.at);
  return filter === "all" ? ordered : ordered.filter((e) => e.category === filter);
}

export function createWebTrigger(
  title: string,
  kind: TriggerKind,
  target: string,
  actionPrompt: string,
): EventTrigger {
  const now = Math.floor(Date.now() / 1000);
  return {
    id: `tr-${now}-${Math.random().toString(36).slice(2, 6)}`,
    title: title.trim(),
    kind,
    target: target.trim(),
    actionPrompt: actionPrompt.trim(),
    enabled: true,
    paused: false,
    lastChecked: now,
    fireCount: 0,
  };
}
