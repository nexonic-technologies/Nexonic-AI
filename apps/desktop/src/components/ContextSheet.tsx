import { useRef, useState } from "react";
import { Icon, type IconName } from "./Icon";
import type { FoundFile } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { trapDialogTabKey, useDialogFocusTrap } from "../lib/a11y";

/** Something the user is about to hand to Nexo. */
export interface PendingContext {
  icon: IconName;
  /** Sheet title, e.g. "Look at my screen". */
  title: string;
  /** Where it came from, e.g. "Safari · Docs" or "plan.pdf · 3 pages". */
  source: string;
  /** Label on the message in the chat. */
  label: string;
  text: string;
  truncated: boolean;
  /** Screen or camera: a small picture for the user's eyes; never sent or kept. */
  preview?: string;
  /** Question used when the user types none. */
  ask?: string;
}

/**
 * The user checks what would be sent, can remove anything, adds a question
 * and decides. Only the text is sent; with a cloud brain the button names
 * the provider it goes to.
 */
export function ContextSheet({
  ctx,
  question,
  brain,
  cloud,
  pictures,
  onAsk,
  onClose,
}: {
  ctx: PendingContext;
  question: string;
  brain: string;
  cloud: boolean;
  /** The brain can look at pictures. */
  pictures?: boolean;
  onAsk: (question: string, text: string, image?: string) => void;
  onClose: () => void;
}) {
  const [q, setQ] = useState(question);
  const [text, setText] = useState(ctx.text);
  const canSee = !!ctx.preview && !!pictures;
  const [withPicture, setWithPicture] = useState(canSee);
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(true, dialogRef);
  const sendPicture = canSee && withPicture;
  const fallbackQ = ctx.ask ?? "What do you make of this? Help me with it.";
  const ask = () => { if (text.trim() || sendPicture) onAsk(q.trim() || fallbackQ, text, sendPicture ? ctx.preview : undefined); };
  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="about-dialog intel-dialog screen-dialog" role="dialog" aria-modal="true" aria-label={ctx.title} onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        <header>
          <Icon name={ctx.icon} size={22} />
          <div>
            <h3>{ctx.title}</h3>
            <small>{ctx.source}</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
        {ctx.preview && <img className="screen-preview" src={ctx.preview} alt={`${ctx.title}: the picture as captured`} />}
        <label className="screen-text">
          <span>Text read on this computer{ctx.truncated ? " (shortened)" : ""} · you can remove anything before sending</span>
          <textarea value={text} onChange={(e) => setText(e.target.value)} rows={7} spellCheck={false}
            placeholder="No text was found." />
        </label>
        <div className="brain-row">
          <input value={q} onChange={(e) => setQ(e.target.value)} aria-label="Your question about it"
            placeholder={fallbackQ} autoFocus onKeyDown={(e) => { if (e.key === "Enter") ask(); }} />
        </div>
        {canSee && (
          <label className="picture-choice">
            <input type="checkbox" checked={withPicture} onChange={(e) => setWithPicture(e.target.checked)} />
            Let them look at the picture too
          </label>
        )}
        <p className={cloud ? "screen-note warn" : "screen-note"}>
          {cloud
            ? `${ai()} uses ${brain}: the text above${sendPicture ? " and the picture" : ""} will be sent to ${brain}.${ctx.preview && !sendPicture ? " The picture is not sent." : ""}`
            : `${ai()} uses ${brain}: the text stays on this computer.${ctx.preview ? " The picture is not sent anywhere." : ""}`}
          {ctx.preview && !pictures && cloud ? ` ${brain} reads text only; choose a brain that sees pictures (e.g. GPT-4o, Claude, Gemini, or a free OpenRouter vision model) to send pictures.` : ""}
        </p>
        <div className="screen-actions">
          <button className="ghost" onClick={onClose}>Cancel</button>
          <button className="secondary" onClick={ask} disabled={!text.trim() && !sendPicture}>
            {cloud ? `Send to ${brain}` : `Ask ${ai()}`}
          </button>
        </div>
      </div>
    </div>
  );
}

/** Search your files (Spotlight on macOS, home folder search on Windows/Linux), then open one result. */
export function SearchSheet({
  onSearch,
  onOpen,
  onClose,
}: {
  onSearch: (q: string) => Promise<FoundFile[] | null>;
  onOpen: (f: FoundFile) => void;
  onClose: () => void;
}) {
  const [q, setQ] = useState("");
  const [results, setResults] = useState<FoundFile[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    if (!q.trim()) return;
    setBusy(true);
    setError(null);
    try {
      setResults(await onSearch(q));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(true, dialogRef);
  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="about-dialog intel-dialog search-dialog" role="dialog" aria-modal="true" aria-label="Search your files" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        <header>
          <Icon name="search" size={22} />
          <div>
            <h3>Search your files</h3>
            <small>Documents in your home folder (Spotlight on macOS)</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
        <div className="brain-row">
          <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder="Words in the file's name or text"
            aria-label="Search words" onKeyDown={(e) => { if (e.key === "Enter") void run(); }} />
          <button className="secondary" onClick={() => void run()} disabled={busy || !q.trim()}>{busy ? "Searching…" : "Search"}</button>
        </div>
        {error && <p className="chat-error" role="alert">{error}</p>}
        {results && (results.length === 0
          ? <p className="muted">Nothing found. Try other words.</p>
          : (
            <ul className="found-list">
              {results.map((f) => (
                <li key={f.path}>
                  <button onClick={() => onOpen(f)} title={f.path}>
                    <Icon name="file" size={16} />
                    <span><b>{f.name}</b><small>{f.folder}</small></span>
                  </button>
                </li>
              ))}
            </ul>
          ))}
        <p className="muted intel-foot">Text files, Markdown, PDF, Word, RTF and web pages. Only the file you open is read, and only its text is sent when you ask.</p>
      </div>
    </div>
  );
}

/** Paste a web address; the page is read once. */
export function WebsiteSheet({ onRead, onClose }: { onRead: (url: string) => Promise<void>; onClose: () => void }) {
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    if (!url.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await onRead(url);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(true, dialogRef);
  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="about-dialog intel-dialog" role="dialog" aria-modal="true" aria-label="Read a website" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        <header>
          <Icon name="world" size={22} />
          <div>
            <h3>Read a website</h3>
            <small>The page is fetched once from this computer</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
        <div className="brain-row">
          <input autoFocus value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/article"
            aria-label="Web address" spellCheck={false} onKeyDown={(e) => { if (e.key === "Enter") void go(); }} />
          <button className="secondary" onClick={() => void go()} disabled={busy || !url.trim()}>{busy ? "Reading…" : "Read"}</button>
        </div>
        {error && <p className="chat-error" role="alert">{error}</p>}
        <p className="muted intel-foot">Pages that need a sign-in or a browser to load may show little or no text.</p>
      </div>
    </div>
  );
}
