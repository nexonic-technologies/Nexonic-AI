import { useState } from "react";
import { Icon } from "./Icon";
import type { Seen } from "../lib/ipc";

/**
 * What Sharee and Nexa would see. The user checks the picture and the text
 * read from it, can trim the text, and decides whether to send it. Only the
 * text is sent; the picture is shown here and then discarded.
 */
export function ScreenSheet({
  seen,
  question,
  brain,
  cloud,
  onAsk,
  onClose,
}: {
  seen: Seen;
  question: string;
  /** Name of the brain that would read it, e.g. "Qwen3.5 2B on this Mac" or "OpenAI". */
  brain: string;
  /** The brain is a cloud provider: the text leaves the Mac. */
  cloud: boolean;
  onAsk: (question: string, text: string) => void;
  onClose: () => void;
}) {
  const [q, setQ] = useState(question);
  const [text, setText] = useState(seen.text);
  const where = seen.title ? `${seen.app} · ${seen.title}` : seen.app;
  const ask = () => onAsk(q.trim() || "What do you see on my screen? Help me with it.", text);
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog screen-dialog" role="dialog" aria-label="Look at my screen" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="crosshair" size={22} />
          <div>
            <h3>Look at my screen</h3>
            <small>{where}</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
        {seen.preview && <img className="screen-preview" src={seen.preview} alt={`The ${seen.app} window as captured`} />}
        <label className="screen-text">
          <span>Text read from it on this Mac{seen.truncated ? " (shortened)" : ""} · you can remove anything before sending</span>
          <textarea value={text} onChange={(e) => setText(e.target.value)} rows={7} spellCheck={false}
            placeholder="No text was found in this window." />
        </label>
        <div className="brain-row">
          <input value={q} onChange={(e) => setQ(e.target.value)} aria-label="Your question about the screen"
            placeholder="What do you see on my screen? Help me with it." autoFocus
            onKeyDown={(e) => { if (e.key === "Enter") ask(); }} />
        </div>
        <p className={cloud ? "screen-note warn" : "screen-note"}>
          {cloud
            ? `Sharee and Nexa use ${brain}: the text above will be sent to ${brain}. The picture is not sent.`
            : `Sharee and Nexa use ${brain}: the text stays on this Mac. The picture is not sent anywhere.`}
        </p>
        <div className="screen-actions">
          <button className="ghost" onClick={onClose}>Cancel</button>
          <button className="secondary" onClick={ask} disabled={!text.trim()}>
            {cloud ? `Send to ${brain}` : "Ask Sharee and Nexa"}
          </button>
        </div>
      </div>
    </div>
  );
}
