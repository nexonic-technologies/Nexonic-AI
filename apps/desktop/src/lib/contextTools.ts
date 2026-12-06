import type { IconName } from "../components/Icon";
import type { PendingContext } from "../components/ContextSheet";
import type { BrainStatus, Capability, ContextText, PermissionsView, Seen } from "./ipc";

export type ContextKind = "screen" | "selection" | "file" | "camera" | "website";
export type ContextAction = "look" | "selection" | "camera" | "search" | "website";
export type ContextMenuChoice = ContextAction | "file";

export interface ContextNotice {
  text: string;
  action?: { label: string; run: () => void };
}

export const CONTEXT_FILE_ACCEPT =
  ".txt,.md,.markdown,.csv,.tsv,.json,.log,.xml,.yaml,.yml,.pdf,.docx,.doc,.rtf,.odt,.html,.htm";

export const CONTEXT_MENU_ITEMS: {
  id: ContextMenuChoice;
  icon: IconName;
  title: string;
  subtitle: string;
  cap: Capability;
  capLabel: string;
}[] = [
  { id: "look", icon: "screen", title: "Look at my screen", subtitle: "The window you are working in, once", cap: "Screen", capLabel: "Screen" },
  { id: "selection", icon: "apps", title: "Selected text", subtitle: "What you selected in another app", cap: "Applications", capLabel: "Applications" },
  { id: "file", icon: "file", title: "A file…", subtitle: "PDF, Word (.docx), ODT, text, Markdown, HTML, RTF", cap: "FilesAndFolders", capLabel: "Files & Folders" },
  { id: "search", icon: "search", title: "Search your files…", subtitle: "Documents in your home folder", cap: "FilesAndFolders", capLabel: "Files & Folders" },
  { id: "website", icon: "world", title: "A website…", subtitle: "Paste a link", cap: "WebsiteContext", capLabel: "Website context" },
  { id: "camera", icon: "camera", title: "Show something to the camera", subtitle: "One photo of a page or note, now", cap: "Camera", capLabel: "Camera" },
];

/** Builds a PendingContext draft from extracted text (file, selection, website). */
export function contextFromText(icon: IconName, title: string, c: ContextText): PendingContext {
  const source = c.label.replace(/^[^·]+·\s*/, "");
  return { icon, title, source, label: c.label, text: c.text, truncated: c.truncated, preview: c.preview };
}

/** Builds a PendingContext draft from a one-off ScreenCaptureKit capture. */
export function contextFromScreen(s: Seen): PendingContext {
  const where = s.title ? `${s.app} — ${s.title}` : s.app;
  return {
    icon: "crosshair",
    title: "Look at my screen",
    source: where,
    label: `Screen · ${where}`,
    text: s.text,
    truncated: s.truncated,
    preview: s.preview,
    ask: "What do you see on my screen? Help me with it.",
  };
}

/** Builds a PendingContext draft from a single camera snapshot. */
export function contextFromCamera(c: ContextText): PendingContext {
  return {
    ...contextFromText("camera", "Show something to the camera", c),
    source: "One photo, taken just now",
    ask: "What does this say? Help me with it.",
  };
}

/** Returns display name and cloud status for the ContextSheet disclosure banner. */
export function contextBrainSummary(brain: BrainStatus | null): { name: string; cloud: boolean } {
  if (!brain || brain.active === "local") {
    return { name: `${brain?.local.name ?? "the brain"} on this device`, cloud: false };
  }
  const rt = brain.localRuntimes?.find((r) => r.id === brain.active);
  if (rt) {
    return {
      name: `${rt.name}${rt.model ? ` · ${rt.model}` : ""} (localhost)`,
      cloud: false,
    };
  }
  return { name: brain.providers.find((p) => p.id === brain.active)?.name ?? brain.active, cloud: true };
}

/** Checks whether a required Awareness permission is enabled in the desktop app. */
export function checkContextPermission(
  desktop: boolean,
  perms: PermissionsView | null,
  cap: Capability,
): "ok" | "not_desktop" | "stopped" | "denied" {
  if (!desktop) return "not_desktop";
  if (perms?.stopped) return "stopped";
  const allowed = !!perms && perms.items.some((i) => i.capability === cap && i.granted);
  return allowed ? "ok" : "denied";
}
