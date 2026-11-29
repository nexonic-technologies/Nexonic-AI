/** The Ambient Assistant: a small floating window above other apps (⌘⇧Space).
 *  Same brain, voices, memory and permissions as the main window; it only
 *  answers what is typed here. */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./components/Icon";
import { ActionChip } from "./components/ActionChip";
import { inDesktop, ipc, type BrainStatus, type PermissionsView, type VoiceStatus } from "./lib/ipc";
import { useConversation } from "./lib/conversation";
import { useListening } from "./lib/listen";
import { usePersisted } from "./lib/store";
import { DEFAULT_VOICE_PREFS, useSpeaker, withDefaults, type VoicePrefs } from "./lib/voice";
import shareeNeutral from "./assets/characters/sharee.webp";
import nexaNeutral from "./assets/characters/nexa.webp";
import "./styles/ambient.css";

export function Ambient() {
  const [theme] = usePersisted<"dark" | "light">("theme", "dark");
  const [stored] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const prefs = useMemo(() => withDefaults(stored), [stored]);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [perms, setPerms] = useState<PermissionsView | null>(null);
  const [voice, setVoice] = useState<VoiceStatus | null>(null);
  const [note, setNote] = useState("");
  const [draft, setDraft] = useState("");
  const input = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLLIElement>(null);
  const permsRef = useRef(perms);
  permsRef.current = perms;

  // Settings can change in the main window: read them again whenever this window is shown.
  const refresh = useCallback(() => {
    void ipc.brainStatus().then(setBrain).catch(() => undefined);
    void ipc.permissions().then(setPerms).catch(() => undefined);
    void ipc.voiceStatus().then(setVoice).catch(() => undefined);
    window.setTimeout(() => input.current?.focus(), 30);
  }, []);
  useEffect(() => {
    refresh();
    window.addEventListener("focus", refresh);
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { void ipc.listenCancel().catch(() => undefined); void ipc.ambientHide(); } };
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("focus", refresh); window.removeEventListener("keydown", esc); };
  }, [refresh]);
  useEffect(() => { document.documentElement.dataset.theme = theme; document.body.classList.add("ambient-body"); }, [theme]);

  const speaker = useSpeaker(prefs, () => undefined, (reason) => setNote(`Answering in text. ${reason}`), (m) => setNote(`The voice could not speak: ${m}`),
    (engine) => !voice || voice[engine].available);
  const banter = () => !!permsRef.current && !permsRef.current.stopped && permsRef.current.items.some((i) => i.capability === "InterAgentCommunication" && i.granted);
  const convo = useConversation(undefined, speaker.feed, banter);
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [convo.turns]);
  // The message box grows with what is typed or heard (up to its max height).
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [draft]);

  const sendText = (text: string) => {
    const t = text.trim();
    if (!t || convo.busy) return;
    if (!brain?.ready) { setNote("Choose a brain in the main window (Intelligence) first."); return; }
    setNote("");
    speaker.stop();
    setDraft("");
    void convo.send(t);
  };
  const send = () => sendText(draft);
  const [level, setLevel] = useState(0);
  const listening = useListening({
    locale: prefs.listenLocale,
    autoSend: prefs.autoSend,
    onHeard: (text) => setDraft(text),
    onFinal: (text) => { if (prefs.autoSend) sendText(text); else setDraft(text); },
    onLevel: setLevel,
  });
  const micOn = !!perms && !perms.stopped && perms.items.some((i) => i.capability === "Microphone" && i.granted);
  const hearing = listening.phase === "listening" || listening.phase === "finishing" || listening.phase === "starting";
  const talk = () => {
    if (hearing) { listening.stop(); return; }
    if (!micOn) { setNote("Turn on the Microphone in Awareness (main window) to talk here."); return; }
    setNote("");
    speaker.stop();
    void listening.start();
  };
  const who = convo.speaking ?? convo.waiting;

  return (
    <div className="ambient">
      <header className="amb-head" data-tauri-drag-region>
        <div className="amb-faces" data-tauri-drag-region>
          <img src={shareeNeutral} alt="Sharee" className={who === "Sharee" ? "on" : ""} />
          <img src={nexaNeutral} alt="Nexa" className={who === "Nexa" ? "on" : ""} />
        </div>
        <div className="amb-title" data-tauri-drag-region>
          <b>Sharee & Nexa</b>
          <small>{who ? `${who} is ${convo.speaking ? "answering" : "thinking"}…` : brain?.ready ? "Ask anything · Esc hides" : "No brain chosen yet"}</small>
        </div>
        <button className="icon-btn" title="Open Nexonic AI" aria-label="Open Nexonic AI" onClick={() => void ipc.ambientOpenMain()}><Icon name="external" size={14} /></button>
        <button className="icon-btn" title="Hide (Esc)" aria-label="Hide" onClick={() => void ipc.ambientHide()}><Icon name="x" size={14} /></button>
      </header>

      <ul className="amb-chat" aria-live="polite">
        {convo.turns.length === 0 && (
          <li className="amb-empty">
            <p>Hi, I'm right here while you work.</p>
            <small>{inDesktop() ? "Ask Sharee something, or name Nexa to talk to her." : "The ambient window works in the Mac app."}</small>
          </li>
        )}
        {convo.turns.map((t) => (
          <li key={t.id} className={`amb-turn ${t.who.toLowerCase()}`}>
            <b>{t.who}</b>
            {t.text ? <p>{t.text}</p> : t.streaming ? <p className="muted">Thinking…</p> : null}
            {t.action && t.who !== "You" && <ActionChip who={t.who} action={t.action} onSettle={(a) => convo.settle(t.id, a)} />}
            {t.error && <p className="chat-error">{t.error}</p>}
          </li>
        ))}
        <li ref={end} aria-hidden="true" />
      </ul>

      {(note || listening.error) && <p className="amb-note" role="status">{listening.error ?? note}</p>}
      <form className="amb-input" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <button type="button" className={`icon-btn mic ${hearing ? "on" : ""}`} aria-pressed={hearing}
          aria-label={hearing ? "Stop listening" : "Talk"} title={hearing ? "Stop listening" : "Talk"} onClick={talk}
          style={{ ["--lvl" as string]: level.toFixed(2) }}><Icon name="mic" size={14} /></button>
        <textarea ref={input} rows={1} value={draft} placeholder={hearing ? "Listening…" : "Ask Sharee…"} aria-label="Message"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } }} />
        {convo.busy || speaker.talking
          ? <button type="button" className="icon-btn" aria-label="Stop" onClick={() => { convo.stop(); speaker.stop(); }}><Icon name="stop" size={13} /></button>
          : <button type="submit" className="icon-btn send" aria-label="Send" disabled={!draft.trim()}><Icon name="play" size={13} /></button>}
      </form>
    </div>
  );
}
