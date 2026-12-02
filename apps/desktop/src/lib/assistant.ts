/** The assistant's display name, chosen by the user in Settings (default
 *  "Sharee"). Only what people read changes; the internal agent id used for
 *  memory, voice and IPC stays "Sharee". */
export const DEFAULT_ASSISTANT_NAME = "Sharee";

let current = DEFAULT_ASSISTANT_NAME;

/** The current display name, read at render time. */
export function ai(): string {
  return current;
}

/** Sets the display name (blank restores the default). Returns true if it changed. */
export function setAssistantName(name: string | null | undefined): boolean {
  const next = (name ?? "").trim() || DEFAULT_ASSISTANT_NAME;
  if (next === current) return false;
  current = next;
  return true;
}
