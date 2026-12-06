/** Review what Nexo remembers: search, filter by area, correct,
 *  delete and export. Everything here is the real encrypted store. */

import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { inDesktop, ipc, type MemoryView, type SpacesState } from "../lib/ipc";
import { validateSpaceInput, WEB_EMPTY_SPACES } from "../lib/spacesAndParallel";
import { trapDialogTabKey, useDialogFocusTrap } from "../lib/a11y";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";

type Area = "all" | "collective" | "nexo" | "spaces" | "stream";
const AREAS: { id: Area; label: string }[] = [
  { id: "all", label: "All" },
  { id: "collective", label: "Shared" },
  { id: "nexo", get label() { return ai(); } },
  { id: "spaces", label: "Spaces" },
  { id: "stream", label: "Stream" },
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

export function MemoryReview({
  onClose,
  onChanged,
  embedded = false,
}: {
  onClose: () => void;
  onChanged: () => void;
  embedded?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(!embedded, dialogRef);
  const [query, setQuery] = useState("");
  const [area, setArea] = useState<Area>("all");
  const [items, setItems] = useState<MemoryView[] | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [spaces, setSpaces] = useState<SpacesState>(WEB_EMPTY_SPACES);
  const [spaceName, setSpaceName] = useState("");
  const [spaceDesc, setSpaceDesc] = useState("");
  const [spaceNote, setSpaceNote] = useState("");
  const [streamEditId, setStreamEditId] = useState<string | null>(null);
  const [streamDraft, setStreamDraft] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const loadSpaces = useCallback(async () => {
    if (!inDesktop()) return;
    try {
      const s = await ipc.spacesState();
      if (s) setSpaces(s);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const load = useCallback(async () => {
    if (area === "spaces" || area === "stream") {
      await loadSpaces();
      return;
    }
    try {
      setItems(await ipc.memorySearch(query, area));
    } catch (e) {
      setError(String(e));
    }
  }, [query, area, loadSpaces]);

  useEffect(() => {
    void loadSpaces();
  }, [loadSpaces]);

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
  const activeSpace = spaces.spaces.find((s) => s.id === spaces.activeSpaceId) ?? null;
  const qNorm = query.trim().toLowerCase();
  const filteredSpaces = qNorm
    ? spaces.spaces.filter((s) => s.name.toLowerCase().includes(qNorm) || s.description.toLowerCase().includes(qNorm))
    : spaces.spaces;
  const filteredStream = [...spaces.stream]
    .reverse()
    .filter((o) => !qNorm || o.title.toLowerCase().includes(qNorm) || o.note.toLowerCase().includes(qNorm));

  const createSpace = async () => {
    setError(null);
    setNote(null);
    const v = validateSpaceInput(spaceName);
    if (v) { setError(v); return; }
    try {
      if (inDesktop()) {
        const next = await ipc.spacesCreate(spaceName.trim(), spaceDesc.trim());
        if (next) setSpaces(next);
      } else {
        const id = `sp-${Date.now()}`;
        const nextSpace = { id, name: spaceName.trim(), description: spaceDesc.trim(), notes: [], updatedAt: Math.floor(Date.now() / 1000) };
        setSpaces((cur) => ({ ...cur, activeSpaceId: id, spaces: [...cur.spaces, nextSpace] }));
      }
      setSpaceName("");
      setSpaceDesc("");
      setNote("Project Space created and selected without altering core Nexo memory.");
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const selectSpace = async (id: string | null) => {
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.spacesSelect(id);
        if (next) setSpaces(next);
      } else {
        setSpaces((cur) => ({ ...cur, activeSpaceId: id }));
      }
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const addNoteToActive = async () => {
    if (!activeSpace || !spaceNote.trim()) return;
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.spacesAddNote(activeSpace.id, spaceNote.trim(), "user");
        if (next) setSpaces(next);
      } else {
        const n = { id: `sn-${Date.now()}`, at: Math.floor(Date.now() / 1000), text: spaceNote.trim(), source: "user" };
        setSpaces((cur) => ({
          ...cur,
          spaces: cur.spaces.map((s) => (s.id === activeSpace.id ? { ...s, notes: [...s.notes, n], updatedAt: n.at } : s)),
        }));
      }
      setSpaceNote("");
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const resetSpace = async (spaceId: string) => {
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.spacesReset(spaceId);
        if (next) setSpaces(next);
      } else {
        setSpaces((cur) => ({
          ...cur,
          spaces: cur.spaces.map((s) => (s.id === spaceId ? { ...s, notes: [], updatedAt: Math.floor(Date.now() / 1000) } : s)),
        }));
      }
      setNote("Project Space cleared. Core Nexo memory stayed untouched.");
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const deleteSpace = async (spaceId: string) => {
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.spacesDelete(spaceId);
        if (next) setSpaces(next);
      } else {
        setSpaces((cur) => ({
          ...cur,
          activeSpaceId: cur.activeSpaceId === spaceId ? null : cur.activeSpaceId,
          spaces: cur.spaces.filter((s) => s.id !== spaceId),
        }));
      }
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const saveStreamEdit = async (id: string) => {
    if (!streamDraft.trim()) return;
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.streamEditNote(id, streamDraft.trim());
        if (next) setSpaces(next);
      } else {
        setSpaces((cur) => ({
          ...cur,
          stream: cur.stream.map((o) => (o.id === id ? { ...o, note: streamDraft.trim(), edited: true } : o)),
        }));
      }
      setStreamEditId(null);
      onChanged();
    } catch (e) { setError(String(e)); }
  };

  const deleteStreamNote = async (id: string) => {
    setError(null);
    try {
      if (inDesktop()) {
        const next = await ipc.streamDeleteNote(id);
        if (next) setSpaces(next);
      } else {
        setSpaces((cur) => ({ ...cur, stream: cur.stream.filter((o) => o.id !== id) }));
      }
      onChanged();
    } catch (e) { setError(String(e)); }
  };
  const body = (
    <>
      {!embedded && (
        <header>
          <Icon name="memory" size={22} />
          <div>
            <h3>Memory</h3>
            <small>What {ai()} remembers · encrypted on this device</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
      )}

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

        {area === "spaces" ? (
          <Fragment>
            <div className="memrev-note" style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", justifyContent: "space-between" }}>
              <span>Active Project Space: <b>{activeSpace ? activeSpace.name : "Core global only"}</b></span>
              {activeSpace && (
                <button type="button" className="ghost" onClick={() => void selectSpace(null)}>Use Core global only</button>
              )}
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", margin: "8px 0" }}>
              <input type="text" placeholder="New space name (e.g. Q4 Launch)" aria-label="New project space name"
                value={spaceName} onChange={(e) => setSpaceName(e.target.value)} style={{ flex: "1 1 160px" }} />
              <input type="text" placeholder="Goal / scope note (optional)" aria-label="Project space description"
                value={spaceDesc} onChange={(e) => setSpaceDesc(e.target.value)} style={{ flex: "1 1 200px" }} />
              <button type="button" className="secondary" onClick={() => void createSpace()}>Create Space</button>
            </div>
            {filteredSpaces.length === 0 ? (
              <p className="muted">No scoped project spaces yet. Create one to isolate notes per goal and reset them in one click without touching {ai()}&rsquo;s core memory.</p>
            ) : (
              <ul className="memrev-list">
                {filteredSpaces.map((sp) => {
                  const isActive = spaces.activeSpaceId === sp.id;
                  return (
                    <li key={sp.id}>
                      <div className="memrev-meta">
                        <span className={`mem-tag ${isActive ? "collective" : "nexo"}`}>{isActive ? "Active Space" : "Project Space"}</span>
                        <span className="memrev-kind">{sp.notes.length} notes</span>
                        <span className="memrev-when">{when(sp.updatedAt)}</span>
                      </div>
                      <div className="memrev-row">
                        <div>
                          <p><b>{sp.name}</b>{sp.description ? ` — ${sp.description}` : ""}</p>
                        </div>
                        <div className="memrev-actions">
                          {!isActive && <button type="button" className="secondary" onClick={() => void selectSpace(sp.id)}>Activate</button>}
                          <button type="button" className="ghost" disabled={sp.notes.length === 0} onClick={() => void resetSpace(sp.id)}>Reset notes</button>
                          <button type="button" className="ghost danger" onClick={() => void deleteSpace(sp.id)}>Delete</button>
                        </div>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
            {activeSpace && (
              <div style={{ marginTop: 10 }}>
                <div style={{ display: "flex", gap: 8, marginBottom: 8 }}>
                  <input type="text" placeholder={`Add scoped note to ${activeSpace.name}…`} aria-label="Add note to active space"
                    value={spaceNote} onChange={(e) => setSpaceNote(e.target.value)} style={{ flex: 1 }} />
                  <button type="button" className="secondary" disabled={!spaceNote.trim()} onClick={() => void addNoteToActive()}>Add note</button>
                </div>
                {activeSpace.notes.length > 0 && (
                  <ul className="memrev-list">
                    {[...activeSpace.notes].reverse().map((n) => (
                      <li key={n.id}>
                        <div className="memrev-meta">
                          <span className="memrev-kind">{n.source}</span>
                          <span className="memrev-when">{when(n.at)}</span>
                        </div>
                        <p>{n.text}</p>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </Fragment>
        ) : area === "stream" ? (
          filteredStream.length === 0 ? (
            <p className="muted">No proactive stream observations yet. Background watch alerts and research summaries appear here and can be edited or removed anytime.</p>
          ) : (
            <ul className="memrev-list">
              {filteredStream.map((o) => (
                <li key={o.id}>
                  <div className="memrev-meta">
                    <span className="mem-tag collective">{o.source}</span>
                    {o.edited && <span className="memrev-kind">Edited</span>}
                    <span className="memrev-when">{when(o.at)}</span>
                  </div>
                  {streamEditId === o.id ? (
                    <div className="memrev-edit">
                      <textarea value={streamDraft} onChange={(e) => setStreamDraft(e.target.value)} rows={3} aria-label="Edit stream observation" autoFocus />
                      <div className="memrev-actions">
                        <button type="button" className="secondary" disabled={!streamDraft.trim()} onClick={() => void saveStreamEdit(o.id)}>Save</button>
                        <button type="button" className="ghost" onClick={() => setStreamEditId(null)}>Cancel</button>
                      </div>
                    </div>
                  ) : (
                    <div className="memrev-row">
                      <p><b>{o.title}:</b> {o.note}</p>
                      <div className="memrev-actions">
                        <button type="button" className="ghost" onClick={() => { setStreamEditId(o.id); setStreamDraft(o.note); }}>Edit</button>
                        <button type="button" className="ghost danger" onClick={() => void deleteStreamNote(o.id)}>Delete</button>
                      </div>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )
        ) : !desktop ? (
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
        <p className="muted intel-foot">{area === "spaces" ? `${filteredSpaces.length} spaces shown. Resetting a space never clears ${ai()}'s core memory.` : area === "stream" ? `${filteredStream.length} stream notes shown.` : `${desktop ? `${items.length} shown. ` : ""}Shared memories stay separate from ${ai()}'s private domain. Edits replace the text; deleting removes it and everything derived from it.`}</p>
    </>
  );

  if (embedded) {
    return (
      <section className="about-dialog intel-dialog memrev" aria-label="Memory">
        {body}
      </section>
    );
  }

  return (
    <div className="scrim" onClick={onClose}>
      <div
        ref={dialogRef}
        className="about-dialog intel-dialog memrev"
        role="dialog"
        aria-modal="true"
        aria-label="Memory"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}
      >
        {body}
      </div>
    </div>
  );
}
