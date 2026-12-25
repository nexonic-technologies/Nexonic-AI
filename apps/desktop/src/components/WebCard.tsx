/** M114: Nexo's own browser, with its own sign-ins. */

import { useEffect, useState, type FormEvent } from "react";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";
import { inDesktop, ipc, type SignIn, type WebState } from "../lib/ipc";

export function WebCard() {
  const [web, setWeb] = useState<WebState | null>(null);
  const [logins, setLogins] = useState<SignIn[]>([]);
  const [url, setUrl] = useState("");
  const [site, setSite] = useState("");
  const [user, setUser] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [note, setNote] = useState("");

  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.webState().then((w) => w && setWeb(w)).catch(() => undefined);
    void ipc.vaultList().then((l) => l && setLogins(l)).catch(() => undefined);
  }, []);

  const run = (p: Promise<void>, said = "") => {
    setBusy(true);
    setErr("");
    setNote("");
    void p.then(() => setNote(said)).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };
  const control = (what: "open" | "show" | "hide" | "clear", address?: string, said?: string) =>
    run(ipc.webControl(what, address).then((w) => { if (w) setWeb(w); }), said);

  const save = (e: FormEvent) => {
    e.preventDefault();
    run(ipc.vaultSave("", site, user, secret).then((l) => { if (l) setLogins(l); setSite(""); setUser(""); setSecret(""); }), "Saved in this computer's key store.");
  };

  const off = !inDesktop() || busy;
  return (
    <article className="card wide">
      <header>
        <Icon name="world" size={17} />
        <h3>{ai()}'s own browser</h3>
        <span className="card-meta"><span className={`tag tag-${web?.open ? "live" : "off"}`}>{web?.open ? (web.visible ? "Showing" : "Open in the background") : "Closed"}</span></span>
      </header>
      <p className="muted small">{ai()} opens pages here, reads them, clicks and fills in forms, without touching your browser: this one has its own cookies and sign-ins. Bring it to the front to watch, to sign in yourself, or to take over. Buying, sending and signing in always wait for your OK.</p>
      {web?.open && web.url && <p className="small">Now on: <b>{web.title || web.url}</b></p>}
      <form className="row-actions" onSubmit={(e) => { e.preventDefault(); if (url.trim()) control("open", url.trim()); }}>
        <input className="field" style={{ flex: "1 1 220px" }} placeholder="Open a website, e.g. to sign in" aria-label="Website address" value={url} onChange={(e) => setUrl(e.target.value)} />
        <button type="submit" className="secondary" disabled={off || !url.trim()}>{busy ? "Working…" : "Open"}</button>
        {web?.open && <button type="button" className="ghost" disabled={off} onClick={() => control(web.visible ? "hide" : "show")}>{web.visible ? "Put away" : "Show it"}</button>}
        <button type="button" className="ghost danger" disabled={off} onClick={() => control("clear", undefined, "Signed out everywhere in this browser.")}>Sign out everywhere</button>
      </form>

      <h4 className="section-h">Sign-ins {ai()} may fill in</h4>
      <p className="muted small">Only on the website they belong to, only over https, and only after your OK. The password stays in this computer's key store; no brain ever sees it.</p>
      {logins.length > 0 && (
        <ul className="list">
          {logins.map((l) => (
            <li key={l.id} className="split-row">
              <span className="small"><b>{l.domain}</b>{l.username ? ` · ${l.username}` : ""}</span>
              <button type="button" className="ghost danger" disabled={off} onClick={() => run(ipc.vaultDelete(l.id).then((x) => { if (x) setLogins(x); }))}>Remove</button>
            </li>
          ))}
        </ul>
      )}
      <form className="row-actions" onSubmit={save}>
        <input className="field" placeholder="Website, e.g. github.com" aria-label="Website" value={site} onChange={(e) => setSite(e.target.value)} required />
        <input className="field" placeholder="Name or email" aria-label="User name" autoComplete="off" value={user} onChange={(e) => setUser(e.target.value)} />
        <input className="field" type="password" placeholder="Password" aria-label="Password" autoComplete="new-password" value={secret} onChange={(e) => setSecret(e.target.value)} required />
        <button type="submit" className="secondary" disabled={off || !site.trim() || !secret}>Save</button>
      </form>
      {note && <p className="ok small" role="status">{note}</p>}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
