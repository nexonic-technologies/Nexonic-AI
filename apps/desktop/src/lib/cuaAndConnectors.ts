/** Pure helpers & validation for M72 Sandboxed CUA Browser, Zero-Exposure Vault & Opt-In Connectors. */

import type { ConnectorConfig, ConnectorsState, SandboxState, SandboxStepInput } from "./ipc";

export const MAX_SANDBOX_STEPS = 8;

export const WEB_EMPTY_SANDBOX: SandboxState = {
  sessions: [],
  activeId: null,
  vault: [],
};

export const WEB_DEFAULT_CONNECTORS: ConnectorsState = {
  offlineDefault: true,
  connectors: [
    {
      id: "email",
      label: "Email (IMAP / OAuth)",
      category: "Messaging",
      description: "Opt-in inbox digest & draft preparation. Never sends externally without explicit confirmation.",
      enabled: false,
      connected: false,
      endpoint: "https://mail.example.com",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default (offline zero-install mode)",
    },
    {
      id: "calendar",
      label: "Calendar (CalDAV / ICS)",
      category: "Schedule",
      description: "Read-only schedule awareness across remote ICS/CalDAV calendars.",
      enabled: false,
      connected: false,
      endpoint: "https://calendar.example.com",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default (local system Calendar already supported)",
    },
    {
      id: "slack",
      label: "Slack Workspace",
      category: "Team Chat",
      description: "Opt-in channel allowlist & webhook alerts. Writes obey Custom Rules approval.",
      enabled: false,
      connected: false,
      endpoint: "https://slack.com/api",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default",
    },
    {
      id: "teams",
      label: "Microsoft Teams",
      category: "Team Chat",
      description: "Opt-in Graph/webhook integration restricted to approved channels.",
      enabled: false,
      connected: false,
      endpoint: "https://graph.microsoft.com/v1.0",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default",
    },
    {
      id: "github",
      label: "GitHub",
      category: "Docs & Code",
      description: "Monitor allowed repositories, PR statuses, and issues via scoped token.",
      enabled: false,
      connected: false,
      endpoint: "https://api.github.com",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default",
    },
    {
      id: "drive",
      label: "Google Drive",
      category: "Docs & Code",
      description: "Opt-in folder-allowlisted read access for synced notes & docs.",
      enabled: false,
      connected: false,
      endpoint: "https://www.googleapis.com/drive/v3",
      accountHint: "",
      allowlist: [],
      readOnlyDefault: true,
      maskedToken: "",
      lastCheckedAt: 0,
      statusNote: "Off by default",
    },
  ],
};

export function isPublicHttpsUrl(raw: string): boolean {
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== "https:") return false;
    const host = u.hostname.toLowerCase();
    if (!host || host === "localhost" || host.endsWith(".local")) return false;
    if (host.startsWith("127.") || host.startsWith("10.") || host.startsWith("192.168.") || host.startsWith("169.254.")) return false;
    return true;
  } catch {
    return false;
  }
}

export function validateSandboxForm(goal: string, url: string, steps: SandboxStepInput[]): string | null {
  if (!goal.trim()) return "Describe the goal for the sandboxed browser workflow.";
  if (!isPublicHttpsUrl(url)) return "Enter a public https:// URL (local/private addresses are blocked).";
  if (steps.length === 0) return "Add at least 1 sandbox step.";
  if (steps.length > MAX_SANDBOX_STEPS) return `Sandboxed CUA runs at most ${MAX_SANDBOX_STEPS} steps.`;
  return null;
}

export function validateVaultSecret(label: string, domain: string, secret: string): string | null {
  if (label.trim().length < 2) return "Vault entry label must be at least 2 characters.";
  if (!domain.trim().includes(".") || domain.trim().includes(" ")) return "Enter a valid domain (e.g. github.com).";
  if (!secret.trim()) return "Secret value must not be empty.";
  return null;
}

export function validateConnectorForm(endpoint: string): string | null {
  if (!isPublicHttpsUrl(endpoint)) return "Connector endpoint must be a public https:// URL.";
  return null;
}

export function maskSecretPreview(raw: string): string {
  const t = raw.trim();
  if (t.length <= 8) return "••••";
  return `${t.slice(0, 4)}…${t.slice(-4)}`;
}

export function countEnabledConnectors(list: ConnectorConfig[]): number {
  return list.filter((c) => c.enabled).length;
}
