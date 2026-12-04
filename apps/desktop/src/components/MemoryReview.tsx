/** Review what Nexo remembers: search, filter by area, correct,
 *  delete and export. Everything here is the real encrypted store. */

import { useCallback, useEffect, useRef, useState } from "react";
import { ipc, type MemoryView } from "../lib/ipc";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";

type Area = "all" | "collective" | "nexo";
const AREAS: { id: Area; label: string }[] = [
  { id: "all", label: "All" },
  { id: "collective", label: "Shared" },
  { id: "nexo", get label() { return ai(); } },
];
const AREA_LABEL: Record<string, string> = { collective: "Shared", get nexo() { return ai(); }, get sharee() { return ai(); } };
const KIND_LABEL: Record<string, string> = {
  episodic: "Conversation",
  semantic: "Fact",
  preference: "Preference",
  reflective: "Summary",
  procedural: "How-to",
  prospective: "Plan",
};

function when(secs: number): string {
  if (!secs) return "";
  return new Date(secs * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function MemoryReview({ onClose, onChanged }: { onClose: () => void; onChanged: () => void }) {
  const [query, setQuery] = useState("");
  const [area, setArea] = useState<Area>("all");
  const [items, setItems] = useState<MemoryView[] | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    try {
      setItems(await ipc.memorySearch(query, area));
    } catch (e) {
      setError(String(e));
    }
  }, [query, area]);

  useEffect(() => {
    const t = window.setTimeout(() => void load(), 160);
    return () => window.clearTimeout(t);
  }, [load]);
  useEffect(() => searchRef.current?.focus(), []);

  const save = async (id: number) => {
    setError(null);
    try {
      const updated = await ipc.memoryCorrect(id, draft);
      if (updated) setItems((cur) => cur?.map((m) => (m.id === id ? updated : m)) ?? cur);
      setEditing(null);
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  };
  const forget = async (id: number) => {
    setError(null);
    try {
      await ipc.forgetMemory(id);
      setItems((cur) => cur?.filter((m) => m.id !== id) ?? cur);
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  };
  const exportAll = async () => {
    setError(null);
    try {
      const path = await ipc.memoryExport();
      if (path) setNote(`Saved to ${path}. This file is not encrypted; keep it somewhere safe.`);
    } catch (e) {
      setError(String(e));
    }
  };

  const desktop = items !== null;
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog memrev" role="dialog" aria-modal="true" aria-label="Memory" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
        <header>
          <Icon name="memory" size={22} />
          <div>
            <h3>Memory</h3>
            <small>What {ai()} remembers · encrypted on this device</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>

        <div className="memrev-bar">
          <label className="memrev-search">
            <Icon name="search" size={14} />
            <input ref={searchRef} type="search" placeholder="Search memories…" aria-label="Search memories"
              value={query} onChange={(e) => setQuery(e.target.value)} spellCheck={false} />
          </label>
          <div className="memrev-areas" role="radiogroup" aria-label="Memory area">
            {AREAS.map((a) => (
              <button key={a.id} role="radio" aria-checked={area === a.id} className={`chip ${area === a.id ? "on" : ""}`}
                onClick={() => setArea(a.id)}>{a.label}</button>
            ))}
          </div>
          <button className="secondary" onClick={() => void exportAll()} disabled={!desktop}>Export</button>
        </div>

        {note && <p className="memrev-note" role="status">{note}</p>}
        {error && <p className="chat-error" role="alert">{error}</p>}

        {!desktop ? (
          <p className="muted">Memory review needs the desktop app.</p>
        ) : items.length === 0 ? (
          <p className="muted">{query || area !== "all" ? "Nothing matches." : "Nothing remembered yet. Turn on “Remember conversations” or say “remember that …”."}</p>
        ) : (
          <ul className="memrev-list">
            {items.map((m) => (
              <li key={m.id}>
                <div className="memrev-meta">
                  <span className={`mem-tag ${m.domain}`}>{AREA_LABEL[m.domain] ?? m.domain}</span>
                  <span className="memrev-kind">{KIND_LABEL[m.kind] ?? m.kind}</span>
                  <span className="memrev-when">{when(m.createdAt)}</span>
                </div>
                {editing === m.id ? (
                  <div className="memrev-edit">
                    <textarea value={draft} onChange={(e) => setDraft(e.target.value)} rows={3} aria-label="Memory text"
                      onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void save(m.id); if (e.key === "Escape") { e.stopPropagation(); setEditing(null); } }} autoFocus />
                    <div className="memrev-actions">
                      <button className="secondary" disabled={!draft.trim() || draft.trim() === m.text} onClick={() => void save(m.id)}>Save</button>
                      <button className="ghost" onClick={() => setEditing(null)}>Cancel</button>
                    </div>
                  </div>
                ) : (
                  <div className="memrev-row">
                    <p>{m.text}</p>
                    <div className="memrev-actions">
                      <button className="ghost" aria-label={`Edit memory ${m.id}`} onClick={() => { setEditing(m.id); setDraft(m.text); }}>Edit</button>
                      <button className="ghost danger" aria-label={`Delete memory ${m.id}`} onClick={() => void forget(m.id)}>Delete</button>
                    </div>
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}
        <p className="muted intel-foot">{desktop ? `${items.length} shown. ` : ""}Shared memories stay separate from {ai()}'s private domain. Edits replace the text; deleting removes it and everything derived from it.</p>
      </div>
    </div>
  );
}
