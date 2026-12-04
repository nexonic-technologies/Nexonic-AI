/** Pure helpers for M73 Ollama & LM Studio Localhost Model Runtimes. */

import type { LocalRuntimeProbe, LocalRuntimeView } from "./ipc";

export const DEFAULT_LOCAL_RUNTIMES: LocalRuntimeView[] = [
  { id: "ollama", name: "Ollama", baseUrl: "http://127.0.0.1:11434", model: "" },
  { id: "lmstudio", name: "LM Studio", baseUrl: "http://127.0.0.1:1234", model: "" },
];

export const DEFAULT_LOCAL_PROBES: LocalRuntimeProbe[] = [
  { id: "ollama", name: "Ollama", baseUrl: "http://127.0.0.1:11434", online: false, models: [] },
  { id: "lmstudio", name: "LM Studio", baseUrl: "http://127.0.0.1:1234", online: false, models: [] },
];

export function isLoopbackUrl(raw: string): boolean {
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== "http:" && u.protocol !== "https:") return false;
    const h = u.hostname.toLowerCase();
    return h === "127.0.0.1" || h === "localhost" || h === "::1" || h === "[::1]";
  } catch {
    return false;
  }
}

export function validateLocalRuntimeInput(baseUrl: string, model: string): string | null {
  if (!isLoopbackUrl(baseUrl)) {
    return "Local runtime URL must stay on loopback (http://127.0.0.1 or http://localhost).";
  }
  const m = model.trim();
  if (!m) return "Enter or select a local model name (e.g. llama3.2).";
  if (/\s/.test(m)) return "Model identifier must not contain spaces.";
  return null;
}
