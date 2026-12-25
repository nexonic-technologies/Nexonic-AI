import { useCallback, useEffect, useRef } from "react";
import type { Turn } from "./conversation";
import { newChatId, titleOf, toSave } from "./chats";
import { inDesktop, ipc } from "./ipc";

interface Convo { turns: Turn[]; busy: boolean; clear: () => void; open: (t: Turn[]) => boolean }

/** Keeps this window's conversation (chats.rs), so you can come back to it. */
export function useSavedChat(convo: Convo, onError?: (why: string) => void) {
  const id = useRef(newChatId());
  /** The turns as they were saved or opened: only a change is saved. */
  const kept = useRef<Turn[]>(convo.turns);
  const failed = useRef(false);
  const { turns, busy, clear, open: show } = convo;
  const save = useCallback((list: Turn[]) => {
    if (!inDesktop() || list === kept.current || !list.some((t) => t.who === "You" && !t.internal)) return;
    kept.current = list;
    void ipc.chatsSave(id.current, titleOf(list), toSave(list)).catch((e) => {
      // Once is enough: the chat itself goes on.
      if (!failed.current) onError?.(`This conversation could not be saved: ${String(e)}`);
      failed.current = true;
    });
  }, [onError]);
  useEffect(() => {
    if (busy) return;
    const t = window.setTimeout(() => save(turns), 1200);
    return () => window.clearTimeout(t);
  }, [turns, busy, save]);
  const latest = useRef(turns);
  latest.current = turns;
  /** An empty page for something new; the old one stays in the list. */
  const fresh = useCallback(() => {
    save(latest.current);
    clear();
    id.current = newChatId();
  }, [clear, save]);
  const open = useCallback((chat: string, list: Turn[]): boolean => {
    save(latest.current);
    if (!show(list)) return false;
    id.current = chat;
    kept.current = list;
    return true;
  }, [save, show]);
  /** The conversation on screen was deleted: it is not written again. */
  const gone = useCallback(() => {
    kept.current = latest.current;
    clear();
    id.current = newChatId();
  }, [clear]);
  return { id, fresh, open, gone };
}
