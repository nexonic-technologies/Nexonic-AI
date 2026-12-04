import type { BrainStatus } from "./ipc.ts";

export interface ActiveBrainSummary {
  label: string;
  ready: boolean;
  privacyTag: string;
  visionTag: string;
  nextAction: "desktop" | "download" | "key" | "ready";
}

/** Summarises the active brain's readiness, privacy, vision, and next setup step. */
export function describeActiveBrain(status: BrainStatus | null): ActiveBrainSummary {
  if (!status) {
    return {
      label: "Desktop app required",
      ready: false,
      privacyTag: "Browser preview",
      visionTag: "—",
      nextAction: "desktop",
    };
  }
  if (status.active === "local") {
    const ready = status.local.installed && status.local.supported;
    return {
      label: `${status.local.name} (On-device)`,
      ready,
      privacyTag: "Offline · private",
      visionTag: "Text only",
      nextAction: ready ? "ready" : "download",
    };
  }
  const rt = status.localRuntimes?.find((r) => r.id === status.active);
  if (rt) {
    const hasModel = rt.model.trim().length > 0;
    return {
      label: hasModel ? `${rt.name} · ${rt.model}` : `${rt.name} (localhost)`,
      ready: hasModel,
      privacyTag: "Offline · localhost",
      visionTag: "Text only",
      nextAction: hasModel ? "ready" : "download",
    };
  }
  const active = status.providers.find((p) => p.id === status.active);
  if (!active) {
    return {
      label: status.active,
      ready: false,
      privacyTag: "Unknown brain",
      visionTag: "Text only",
      nextAction: "key",
    };
  }
  const privacyTag = active.free
    ? status.openrouterAllowPaid
      ? "Cloud · paid allowed"
      : "Cloud · free-only guard"
    : "Cloud · your key";
  return {
    label: `${active.name} · ${active.model}`,
    ready: active.hasKey,
    privacyTag,
    visionTag: active.seesPictures ? "Sees pictures" : "Text only",
    nextAction: active.hasKey ? "ready" : "key",
  };
}

/** Mirrors Rust `fallback_order` for the Intelligence screen preview. */
export function buildFallbackChain(status: BrainStatus | null): string[] {
  if (!status) return [];
  const labelFor = (id: string) => {
    if (id === "local") return `${status.local.name} (offline)`;
    const rt = status.localRuntimes?.find((r) => r.id === id);
    if (rt) return `${rt.name}${rt.model ? ` · ${rt.model}` : ""} (localhost)`;
    return status.providers.find((p) => p.id === id)?.name ?? id;
  };
  const chain: string[] = [labelFor(status.active)];
  const localReady = status.local.installed && status.local.supported;
  if (status.active !== "local" && localReady) {
    chain.push(labelFor("local"));
  }
  if (status.fallbackAny) {
    for (const p of status.providers) {
      if (p.hasKey && p.id !== status.active) {
        chain.push(p.name);
      }
    }
  }
  return chain;
}
