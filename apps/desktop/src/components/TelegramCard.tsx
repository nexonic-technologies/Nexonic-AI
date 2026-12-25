/** Settings › Phone: talk to Nexo from Telegram, without the app and without a relay (telegram.rs). */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type TelegramStatus } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { Icon } from "./Icon";

export function TelegramCard() {
  const [st, setSt] = useState<TelegramStatus | null>(null);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const load = () => void ipc.telegramStatus().then((v) => v && setSt(v)).catch(() => undefined);
  useEffect(() => {
    load();
    if (!inDesktop()) return;
    let off: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/event").then(({ listen }) => listen("telegram-changed", load).then((u) => { if (gone) u(); else off = u; })).catch(() => undefined);
    return () => { gone = true; off?.(); };
  }, []);
  const run = (p: Promise<TelegramStatus | null>) => {
    setErr("");
    setBusy(true);
    p.then((v) => { if (v) setSt(v); setToken(""); }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };
  return (
    <article className="card">
      <header><Icon name="chat" size={17} /><h3>Telegram</h3></header>
      <p className="muted small">Write to {ai()} from any phone, anywhere, without a server of your own. {ai()} asks with two buttons before it changes or sends anything, and tells you about reminders and goals. Only you can use the bot. Telegram itself can read these messages; the {ai()} Android app above is the private way.</p>
      {!st?.bot ? (
        <>
          <ol className="small">
            <li>In Telegram, open <a href="https://t.me/BotFather" target="_blank" rel="noreferrer">@BotFather</a>, send <code>/newbot</code> and pick a name.</li>
            <li>Copy the token it gives you and paste it here.</li>
          </ol>
          <form className="row-actions" onSubmit={(e) => { e.preventDefault(); if (token.trim()) run(ipc.telegramSetup(token)); }}>
            <input className="field" type="password" autoComplete="off" placeholder="123456789:AA…" aria-label="Bot token" value={token} onChange={(e) => setToken(e.target.value)} />
            <button type="submit" className="secondary" disabled={busy || !token.trim()}>{busy ? "Checking…" : "Connect"}</button>
          </form>
        </>
      ) : (
        <>
          <p className="small">Bot: <b>@{st.bot}</b> · {st.on ? "connected" : st.note ? "not connected" : "connecting…"}{st.linked ? <> · talks with <b>{st.who}</b></> : null}</p>
          {st.note && <p className="chat-error">{st.note}</p>}
          {st.link && st.code ? (
            <p className="small">{st.linked ? "To use another account: open" : "Now open"} <a href={st.link} target="_blank" rel="noreferrer">the bot in Telegram</a> and press Start, or send it this code from your phone: <b style={{ fontSize: 18, letterSpacing: 2 }}>{st.code}</b> <span className="muted">(10 minutes, once)</span></p>
          ) : (
            <button type="button" className="secondary" disabled={busy} onClick={() => run(ipc.telegramChange("link"))}>{st.linked ? "Link another account" : "Show a new code"}</button>
          )}
          {st.linked && (
            <label className="inline-switch">Tell me news there (reminders, goals, watched pages)
              <button type="button" className={`pill ${st.news ? "on" : ""}`} role="switch" aria-checked={st.news} aria-label="Tell me news on Telegram" onClick={() => run(ipc.telegramChange(st.news ? "news off" : "news on"))}>{st.news ? "On" : "Off"}</button>
            </label>
          )}
          <p><button type="button" className="link" disabled={busy} onClick={() => run(ipc.telegramChange("forget"))}>Remove the bot</button></p>
        </>
      )}
      {err && <p className="chat-error">{err}</p>}
    </article>
  );
}
