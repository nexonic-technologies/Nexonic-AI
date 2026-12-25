import { ipc } from "./ipc";
import { localStamp } from "./when";

/** What Nexo read from the app you were working in (browser, document, editor, any app). */
export interface WorkContext {
  app: string;
  title: string;
  text: string;
  image?: string;
}

/**
 * Whether a question is about what you're working on right now ("explain this",
 * "fix this error", "summarise this page", "reply to this email" …). Only those
 * questions read the screen, so ordinary questions stay fast and private.
 */
export function refersToWork(question: string): boolean {
  const q = ` ${question.toLowerCase()} `;
  if (/\b(this|these|here|above|below|selected|highlighted)\b/.test(q)) return true;
  if (/\b(my|the) (screen|page|tab|site|website|document|doc|file|sheet|spreadsheet|email|mail|code|error|window|app|slide|deck|pdf|form|chat|message)\b/.test(q)) return true;
  if (/\b(on|in) (my )?(screen|browser|chrome|safari|edge|firefox|word|excel|docs|sheets|vs ?code|xcode|figma|notion|outlook|gmail|slack|teams|terminal)\b/.test(q)) return true;
  if (/\b(what am i|where am i|what('s| is) (on|in) (my|the))\b/.test(q)) return true;
  return false;
}

const DO = /^(?:(?:hey |ok(?:ay)? )?nexo[,:]? )?(?:please |now |then |(?:can|could|would|will) you (?:please )?|i (?:want|need) you to |help me )*(open|close|click|tap|press|type|write|enter|fill|go to|play|pause|turn|switch|search|find|create|make|add|insert|move|rename|select|copy|paste|scroll|change|set|reply|answer the|draw|book|order|buy|install|download|save|export|start|show me how|teach me|kholo|likho)\b/i;

/** Whether this asks Nexo to do something in an app, so that a look at the screen helps at once. */
export function wantsHands(request: string): boolean {
  return DO.test(request.trim());
}

/** The controls of the app you are in, for the first step. Nothing when Screen is off. */
export async function firstLook(): Promise<{ label: string; text: string } | undefined> {
  const ui = await ipc.seeScreenUi().catch(() => null);
  if (!ui?.summary.trim()) return undefined;
  return asTurnContext({ app: ui.app || "Active app", title: ui.title, text: ui.summary.slice(0, 8000) });
}

/** Reads the frontmost app that is not Nexonic AI: structured UI first, then OCR. */
export async function readActiveWork(): Promise<WorkContext | null> {
  const ui = await ipc.seeScreenUi().catch(() => null);
  if (ui && ui.summary.trim().length > 40) {
    return { app: ui.app || "Active app", title: ui.title, text: ui.summary };
  }
  const seen = await ipc.seeScreen().catch(() => null);
  if (seen && (seen.text.trim() || seen.preview)) {
    return { app: seen.app || "Active app", title: seen.title, text: seen.text, image: seen.preview || undefined };
  }
  return null;
}

/** The context pill attached to the question. */
export function asTurnContext(w: WorkContext): { label: string; text: string; image?: string } {
  const label = w.title ? `${w.app} · ${w.title}` : w.app;
  return {
    label: label.slice(0, 80),
    text: `The user is working in ${w.app}${w.title ? ` ("${w.title}")` : ""}. What is visible there:\n${w.text.slice(0, 12000)}`,
    image: w.image,
  };
}

/**
 * A short, dated memory of what you were working on and what you asked, so Nexo
 * can recall it later ("what was that article I read this morning?"). Kept on
 * this device; only written while "Remember our conversations" is on (the default).
 */
export function workMemoryNote(w: WorkContext, question: string, at = new Date()): string {
  const when = localStamp(at);
  const excerpt = w.text.replace(/\s+/g, " ").trim().slice(0, 600);
  return `[${when}] Working in ${w.app}${w.title ? ` — ${w.title}` : ""}. Asked: "${question.trim().slice(0, 200)}". On screen: ${excerpt}`;
}
