/** Conversations you can come back to (chats.rs keeps them encrypted on this computer). */

import type { Turn } from "./conversation";

const NOT_DONE = "Not decided in that conversation.";

/** What is kept of a conversation: no pictures, and not more of a page or a file than a start. */
export function toSave(turns: readonly Turn[]): Turn[] {
  return turns
    .filter((t) => !t.streaming)
    .map(({ reasoning: _r, ...t }) => ({
      ...t,
      ...(t.context ? { context: { label: t.context.label, text: t.context.text.slice(0, 6000) } } : {}),
      ...(t.tools ? { tools: t.tools.map((x) => (x.output ? { ...x, output: { ...x.output, content: x.output.content.slice(0, 2000) } } : x)) } : {}),
      ...(t.action?.after ? { action: { ...t.action, after: undefined } } : {}),
    }));
}

/** A saved conversation as it can be shown again. A step that still waited then is not taken now. */
export function fromSaved(raw: unknown): Turn[] {
  if (!Array.isArray(raw)) return [];
  return (raw as Turn[])
    .filter((t) => t && typeof t.id === "number" && typeof t.text === "string" && (t.who === "You" || t.who === "Nexo"))
    .map((t) => ({
      ...t,
      streaming: false,
      ...(t.tools ? { tools: t.tools.map((x) => (x.state === "ask" ? { ...x, state: "declined" as const, error: NOT_DONE } : x)) } : {}),
      ...(t.action?.state === "ask"
        ? { action: { ...t.action, state: "declined" as const, result: NOT_DONE, steps: t.action.steps?.map((s) => (s.state === "ask" ? { ...s, state: "declined" as const } : s)) } }
        : {}),
    }));
}

/** What a conversation is called: the first thing you said. */
export function titleOf(turns: readonly Turn[]): string {
  const first = turns.find((t) => t.who === "You" && !t.internal)?.text ?? "";
  const line = first.split("\n")[0]!.trim();
  return line.length > 70 ? `${line.slice(0, 69)}…` : line;
}

export const newChatId = () => `c${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;

/** "Today", "Yesterday" or the date. */
export function dayOf(at: number, now = new Date()): string {
  const d = new Date(at * 1000);
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const ago = Math.round((start(now) - start(d)) / 86_400_000);
  if (ago <= 0) return "Today";
  if (ago === 1) return "Yesterday";
  return d.toLocaleDateString(undefined, { day: "numeric", month: "long", ...(d.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }) });
}
