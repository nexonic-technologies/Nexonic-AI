/** The Ambient Assistant: a small floating window above other apps (⌘⇧Space).
 *  Shares brain, voices, memory, permissions, and Phase D context tools
 *  (screen, selection, file, Spotlight search, website, camera) with the main window. */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./components/Icon";
import { ActionChip } from "./components/ActionChip";
import { ToolBatch } from "./components/ToolChip";
import { ContextDialogs, ContextTrigger, useContextCapture } from "./components/ContextDialogs";
import { contextBrainSummary, type ContextNotice } from "./lib/contextTools";
import { inDesktop, ipc, type BrainStatus, type PermissionsView, type VoiceStatus } from "./lib/ipc";
import { useConversation } from "./lib/conversation";
import { useListening } from "./lib/listen";
import { usePersisted } from "./lib/store";
import { DEFAULT_VOICE_PREFS, useSpeaker, withDefaults, type VoicePrefs } from "./lib/voice";
import "./styles/ambient.css";
import { ai } from "./lib/assistant";
import { useAssistantName } from "./lib/useAssistantName";
import { useAgentChain } from "./lib/useAgentChain";
import { useSavedChat } from "./lib/useSavedChat";
import { Reply } from "./components/Reply";

const QUICK_TOOLS: { id: "look" | "selection" | "file" | "website"; icon: "screen" | "apps" | "file" | "world"; label: string }[] = [
  { id: "look", icon: "screen", label: "Screen" },
  { id: "selection", icon: "apps", label: "Selection" },
  { id: "file", icon: "file", label: "File" },
  { id: "website", icon: "world", label: "Website" },
];

export function Ambient() {
  // The assistant's chosen name, kept in step with the main window.
  useAssistantName();
  const [theme] = usePersisted<"dark" | "light">("theme", "dark");
  const [stored] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const prefs = useMemo(() => withDefaults(stored), [stored]);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [perms, setPerms] = useState<PermissionsView | null>(null);
  const [voice, setVoice] = useState<VoiceStatus | null>(null);
  const [notice, setNotice] = useState<ContextNotice | null>(null);
  const [draft, setDraft] = useState("");
  const [menuOpen, setMenuOpen] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLLIElement>(null);
  const permsRef = useRef(perms);
  permsRef.current = perms;

  const context = useContextCapture({ perms, onPerms: setPerms, onNotice: setNotice });
  const activeBrain = useMemo(() => contextBrainSummary(brain), [brain]);

  const closeOverlayRef = useRef<() => boolean>(() => false);
  closeOverlayRef.current = () => {
    if (menuOpen) { setMenuOpen(false); return true; }
    return context.closeAnyModal();
  };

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
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (closeOverlayRef.current()) return;
      void ipc.listenCancel().catch(() => undefined);
      void ipc.ambientHide();
    };
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("focus", refresh); window.removeEventListener("keydown", esc); };
  }, [refresh]);
  useEffect(() => { document.documentElement.dataset.theme = theme; document.body.classList.add("ambient-body"); }, [theme]);

  const speaker = useSpeaker(
    prefs,
    () => undefined,
    (reason) => setNotice({ text: `Answering in text. ${reason}` }),
    (m) => setNotice({ text: `The voice could not speak: ${m}` }),
    (engine) => !voice || voice[engine].available,
  );
  const convo = useConversation(undefined, speaker.feed);
  // The same step-by-step tools as the main window (search, files, calendar …).
  const agent = useAgentChain(convo.send);
  const chat = useSavedChat(convo);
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
    if (!brain?.ready) {
      setNotice({
        text: "Choose a brain in the main window (Intelligence) first.",
        action: inDesktop() ? { label: "Open Nexonic AI", run: () => void ipc.ambientOpenMain() } : undefined,
      });
      return;
    }
    setNotice(null);
    speaker.stop();
    setDraft("");
    void agent.ask(t);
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
    if (!micOn) {
      setNotice({
        text: permsRef.current?.stopped
          ? "Emergency stop is on. Resume in Awareness & System first."
          : "Turn on Microphone in Awareness & System to talk here.",
        action: !permsRef.current?.stopped && inDesktop()
          ? { label: "Turn on Microphone", run: () => void ipc.setPermission("Microphone", true).then((p) => { setPerms(p); setNotice(null); void listening.start(); }) }
          : undefined,
      });
      return;
    }
    setNotice(null);
    speaker.stop();
    void listening.start();
  };
  const who = convo.speaking ?? convo.waiting;
  const shownNotice = listening.error
    ? { text: listening.error }
    : notice;

  return (
    <div
      className={`ambient ${dragOver ? "drop-active" : ""}`}
      onDragOver={(e) => {
        if (e.dataTransfer?.types.includes("Files")) {
          e.preventDefault();
          setDragOver(true);
        }
      }}
      onDragLeave={(e) => {
        if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
        setDragOver(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        setDragOver(false);
        const file = e.dataTransfer?.files?.[0];
        if (file) context.openFile(file);
      }}
    >
      <header className="amb-head" data-tauri-drag-region>
        <div className={`amb-core-badge ${who ? "on" : ""}`} data-tauri-drag-region aria-hidden="true">
          <span className="amb-core-ring" />
          <Icon name="spark" size={16} />
        </div>
        <div className="amb-title" data-tauri-drag-region>
          <b>{ai()}</b>
          <small>{who ? (convo.speaking ? `${ai()} is answering…` : `${ai()} is thinking…`) : brain?.ready ? `Ask ${ai()} anything · Esc hides` : "No brain chosen yet"}</small>
        </div>
        {!convo.busy && convo.turns.length > 0 && (
          <button type="button" className="ghost amb-clear" onClick={chat.fresh}>New</button>
        )}
        <button className="icon-btn" title="Open Nexonic AI" aria-label="Open Nexonic AI" onClick={() => void ipc.ambientOpenMain()}><Icon name="external" size={14} /></button>
        <button className="icon-btn" title="Hide (Esc)" aria-label="Hide" onClick={() => void ipc.ambientHide()}><Icon name="x" size={14} /></button>
      </header>

      <ul className="amb-chat" aria-live="polite">
        {convo.turns.length === 0 && (
          <li className="amb-empty">
            <p>Hi, I'm {ai()} — right here while you work.</p>
            <small>{inDesktop() ? `Ask ${ai()} anything, or share your screen, selection, file, or website.` : "Full desktop tools activate in the desktop app."}</small>
            <div className="amb-quick" role="group" aria-label="Quick context tools">
              {QUICK_TOOLS.map((tool) => (
                <button key={tool.id} type="button" className="amb-pill" onClick={() => context.pickMenu(tool.id)}>
                  <Icon name={tool.icon} size={13} />{tool.label}
                </button>
              ))}
            </div>
          </li>
        )}
        {convo.turns.map((t) => t.internal ? (
          <li key={t.id} className="amb-turn" aria-label="Agent step"><small className="amb-meta">{t.context?.label ?? "Tool results"}</small></li>
        ) : (
          <li key={t.id} className={`amb-turn ${t.who.toLowerCase()}`}>
            <b>{t.who}</b>
            {t.context && <small className="chat-attach" title={t.context.text.slice(0, 400)}><Icon name="crosshair" size={11} />{t.context.label}</small>}
            {t.context?.image && <img className="chat-pic" src={t.context.image} alt={`${t.context.label}: the picture sent`} />}
            {t.text ? (t.who === "You" ? <p dir="auto">{t.text}</p> : <Reply text={t.text} streaming={t.streaming} />) : t.streaming ? <p className="muted">Thinking…</p> : null}
            {t.tools && t.tools.length > 0 && t.who !== "You" && (
              <ToolBatch tools={t.tools} busyReply={convo.busy}
                onSettle={(i, next) => {
                  convo.settleTool(t.id, i, next);
                  if (next.state !== "ask") void ipc.outcomeRecord(next.kind, next.target, next.state, next.output?.title ?? next.error ?? "").catch(() => undefined);
                }}
                onContinue={agent.continueWith} />
            )}
            {t.action && t.who !== "You" && <ActionChip who={t.who} action={t.action} onSettle={(a) => convo.settle(t.id, a)} />}
            {t.error && <p className="chat-error">{t.error}</p>}
            {t.note && !t.streaming && <small className="amb-meta" title={t.note}>The chosen brain was unavailable; this one answered instead.</small>}
            {t.brain && !t.streaming && <small className="amb-meta">{t.brain}{t.remembered ? ` · remembered ${t.remembered} ${t.remembered === 1 ? "thing" : "things"}` : ""}</small>}
          </li>
        ))}
        {agent.note && <li className="amb-turn" role="status"><small className="amb-meta">{agent.note}</small></li>}
        <li ref={end} aria-hidden="true" />
      </ul>

      {shownNotice && (
        <p className="amb-note" role="status">
          {shownNotice.text}{" "}
          {shownNotice.action && <button type="button" className="link" onClick={shownNotice.action.run}>{shownNotice.action.label}</button>}
        </p>
      )}
      <form className="amb-input" onSubmit={(e) => { e.preventDefault(); send(); }}>
        <ContextTrigger
          reading={context.reading}
          onPick={context.pickMenu}
          menuOpen={menuOpen}
          onMenuOpen={setMenuOpen}
          buttonClassName="icon-btn focus-btn"
          iconSize={15}
        />
        <button type="button" className={`icon-btn mic ${hearing ? "on" : ""}`} aria-pressed={hearing}
          aria-label={hearing ? "Stop listening" : "Talk"} title={hearing ? "Stop listening" : "Talk"} onClick={talk}
          style={{ ["--lvl" as string]: level.toFixed(2) }}><Icon name="mic" size={14} /></button>
        <textarea ref={input} rows={1} value={draft} placeholder={hearing ? "Listening…" : `Ask ${ai()}…`} aria-label="Message"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } }} />
        {convo.busy || speaker.talking
          ? <button type="button" className="icon-btn" aria-label="Stop" onClick={() => { agent.halt(); convo.stop(); speaker.stop(); }}><Icon name="stop" size={13} /></button>
          : <button type="submit" className="icon-btn send" aria-label="Send" disabled={!draft.trim()}><Icon name="play" size={13} /></button>}
      </form>

      <ContextDialogs
        ctx={context.ctx}
        searchOpen={context.searchOpen}
        webOpen={context.webOpen}
        question={draft}
        brain={brain}
        brainLabel={activeBrain.name}
        cloud={activeBrain.cloud}
        fileRef={context.fileRef}
        onFile={context.openFile}
        onCloseCtx={() => context.setCtx(null)}
        onCloseSearch={() => context.setSearchOpen(false)}
        onCloseWeb={() => context.setWebOpen(false)}
        onOpenFound={context.openFoundFile}
        onReadWebsite={context.readWebsite}
        onAsk={(question, text, image) => {
          const label = context.ctx?.label;
          if (!label) return;
          context.setCtx(null);
          if (!brain?.ready) {
            setNotice({
              text: "Choose a brain in the main window (Intelligence) first.",
              action: inDesktop() ? { label: "Open Nexonic AI", run: () => void ipc.ambientOpenMain() } : undefined,
            });
            return;
          }
          speaker.stop();
          setDraft("");
          void agent.ask(question, { label, text, image });
        }}
      />
    </div>
  );
}
