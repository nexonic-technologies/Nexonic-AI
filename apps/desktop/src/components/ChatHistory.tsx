/** Earlier conversations: find one, go on with it, or delete it. */

import { useEffect, useRef, useState } from "react";
import { ipc, type SavedChat } from "../lib/ipc";
import { dayOf, fromSaved } from "../lib/chats";
import type { Turn } from "../lib/conversation";
import { Icon } from "./Icon";

export function ChatHistory({ current, saving, onOpen, onGone, onClose }: {
  current: string;
  /** "Remember conversations" is on. */
  saving: boolean;
  onOpen: (id: string, turns: Turn[]) => void;
  /** The chat on screen was deleted. */
  onGone: () => void;
  onClose: () => void;
}) {
  const [list, setList] = useState<SavedChat[] | null>(null);
  const [q, setQ] = useState("");
  const [err, setErr] = useState("");
  const [sure, setSure] = useState<string | null>(null);
  const turn = useRef(0);
  useEffect(() => {
    const mine = ++turn.current;
    const t = window.setTimeout(() => {
      ipc.chatsList(q).then((l) => { if (mine === turn.current) setList(l ?? []); }).catch((e) => setErr(String(e)));
    }, q ? 200 : 0);
    return () => window.clearTimeout(t);
  }, [q]);
  const open = (id: string) => {
    setErr("");
    ipc.chatsOpen(id).then((raw) => onOpen(id, fromSaved(raw))).catch((e) => setErr(String(e)));
  };
  const forget = (id: string) => {
    // The first click asks, the second deletes.
    if (sure !== id) { setSure(id); return; }
    setSure(null);
    ipc.chatsForget(id).then(() => {
      if (id === "all" || id === current) onGone();
      return ipc.chatsList(id === "all" ? "" : q);
    }).then((l) => setList(l ?? [])).catch((e) => setErr(String(e)));
  };
  let day = "";
  return (
    <div className="chat-history">
      <div className="chat-history-top">
        <input className="field" type="search" placeholder="Search your conversations" aria-label="Search your conversations" value={q} autoFocus
          onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }} />
        <button type="button" className="ghost" onClick={onClose}>Back</button>
      </div>
      {!saving && <p className="muted small">New conversations are not kept while “Remember conversations” is off (Memory).</p>}
      {err && <p className="chat-error">{err}</p>}
      {list && !list.length && <p className="muted">{q ? "Nothing found." : "No earlier conversations yet."}</p>}
      <ul>
        {list?.map((c) => {
          const d = dayOf(c.at);
          const head = d !== day ? (day = d) : null;
          return (
            <li key={c.id}>
              {head && <small className="chat-history-day">{head}</small>}
              <div className={c.id === current ? "on" : ""}>
                <button type="button" className="chat-history-open" onClick={() => open(c.id)}>
                  <span dir="auto">{c.title || "Conversation"}</span>
                  <small dir="auto">{c.found ? `…${c.found}…` : `${c.count} message${c.count === 1 ? "" : "s"}`}</small>
                </button>
                <button type="button" className={sure === c.id ? "danger-btn" : "icon-btn"} aria-label={`Delete “${c.title}”`} onBlur={() => setSure(null)} onClick={() => forget(c.id)}>{sure === c.id ? "Delete?" : <Icon name="x" size={12} />}</button>
              </div>
            </li>
          );
        })}
      </ul>
      {!!list?.length && !q && <button type="button" className="link" onBlur={() => setSure(null)} onClick={() => forget("all")}>{sure === "all" ? "Click again to delete all conversations" : "Delete all"}</button>}
    </div>
  );
}
