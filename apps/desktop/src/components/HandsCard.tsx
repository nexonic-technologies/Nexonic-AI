/** Settings for how Nexo works beside you: the small window's shortcut and Nexo's own pointer. */

import { useEffect, useState, type KeyboardEvent } from "react";
import { ai } from "../lib/assistant";
import { inDesktop, ipc, type ShortcutView } from "../lib/ipc";

const MAC = /Mac/i.test(typeof navigator === "undefined" ? "" : navigator.platform || navigator.userAgent);

/** "CmdOrCtrl+Shift+Space" → the keys as this computer names them. */
function shortcutKeys(shortcut: string, mac = MAC): string[] {
  const names: Record<string, string> = mac
    ? { cmdorctrl: "⌘", super: "⌘", cmd: "⌘", command: "⌘", ctrl: "⌃", control: "⌃", shift: "⇧", alt: "⌥", option: "⌥" }
    : { cmdorctrl: "Ctrl", control: "Ctrl", super: "Win", cmd: "Win" };
  return shortcut.split("+").map((k) => names[k.trim().toLowerCase()] ?? k.trim().replace(/^(Key|Digit)/, ""));
}

/** The combination that is held down, as the app stores it; null while only modifiers are. */
function shortcutFrom(e: Pick<KeyboardEvent, "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">): string | null {
  if (/^(Meta|Control|Shift|Alt|OS)/.test(e.code) || !e.code) return null;
  const mods = [e.metaKey && "Super", e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
  return [...mods, e.code].join("+");
}

/** Shows a shortcut and lets you press a new one. */
export function ShortcutRow({ what = "window", says }: { what?: "window" | "talk"; says: string }) {
  const [view, setView] = useState<ShortcutView | null>(null);
  const [asking, setAsking] = useState(false);
  const [err, setErr] = useState("");
  useEffect(() => { void ipc.ambientShortcut(what).then(setView).catch(() => undefined); }, [what]);
  const save = (s: string) => {
    setErr("");
    void ipc.ambientShortcutSet(s, what).then((v) => { if (v) setView(v); setAsking(false); }).catch((e) => setErr(String(e)));
  };
  const keys = shortcutKeys(view?.shortcut ?? (what === "talk" ? "Alt+Shift+Space" : "CmdOrCtrl+Shift+Space"));
  return (
    <>
      <div className="kbd-row">
        {asking
          ? <input className="field" autoFocus readOnly value="" placeholder="Press the new shortcut…" aria-label="Press the new shortcut"
              onBlur={() => setAsking(false)}
              onKeyDown={(e) => {
                e.preventDefault();
                e.stopPropagation();
                if (e.key === "Escape") { setAsking(false); return; }
                const s = shortcutFrom(e);
                if (s) save(s);
              }} />
          : keys.map((k) => <kbd key={k}>{k}</kbd>)}
        <span className="muted">{says}</span>
        {inDesktop() && !asking && <button type="button" className="ghost" onClick={() => { setErr(""); setAsking(true); }}>Change</button>}
        {view && !view.isDefault && !asking && <button type="button" className="ghost" onClick={() => save("")}>Reset</button>}
      </div>
      {view && !view.works && inDesktop() && <p className="chat-error">Another app already uses this shortcut. Choose a different one with Change.</p>}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </>
  );
}

/** Nexo's own pointer on your screen: on or off. */
export function PointerRow() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => { void ipc.pointerPrefs().then((p) => p && setOn(p.enabled)).catch(() => undefined); }, []);
  return (
    <label className="inline-switch">Show {ai()}'s pointer where it clicks, and let it point things out on screen
      <button type="button" className={`pill ${on ? "on" : ""}`} role="switch" aria-checked={!!on} aria-label={`${ai()}'s pointer`} disabled={on === null}
        onClick={() => void ipc.pointerSet(!on).then((p) => p && setOn(p.enabled)).catch(() => undefined)}>
        {on ? "On" : "Off"}
      </button>
    </label>
  );
}
