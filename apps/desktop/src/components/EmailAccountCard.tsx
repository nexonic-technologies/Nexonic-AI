/** M88: Email account card — lets Nexo really send email from the user's own account. */

import { useEffect, useState, type FormEvent } from "react";
import { inDesktop, ipc, type MailAccount, type MailAccountView, type SentMail } from "../lib/ipc";
import { Icon } from "./Icon";

/** Common providers: server settings filled in for the user. */
const MAIL_PRESETS: { id: string; label: string; host: string; port: number; security: MailAccount["security"]; help: string }[] = [
  { id: "gmail", label: "Gmail / Google Workspace", host: "smtp.gmail.com", port: 587, security: "starttls", help: "Use an app password: myaccount.google.com/apppasswords (needs 2-Step Verification)." },
  { id: "outlook", label: "Outlook / Microsoft 365", host: "smtp.office365.com", port: 587, security: "starttls", help: "Your Microsoft password or an app password if 2-step sign-in is on." },
  { id: "icloud", label: "iCloud Mail", host: "smtp.mail.me.com", port: 587, security: "starttls", help: "Create an app-specific password at account.apple.com." },
  { id: "yahoo", label: "Yahoo Mail", host: "smtp.mail.yahoo.com", port: 465, security: "tls", help: "Generate an app password in Yahoo Account Security." },
  { id: "zoho", label: "Zoho Mail", host: "smtp.zoho.com", port: 465, security: "tls", help: "Your Zoho password or an application-specific password." },
  { id: "hostinger", label: "Hostinger Email", host: "smtp.hostinger.com", port: 465, security: "tls", help: "The mailbox password from hPanel → Emails." },
  { id: "custom", label: "Other (custom SMTP)", host: "", port: 587, security: "starttls", help: "Your provider's SMTP server, port and security." },
];

const EMPTY: MailAccount = {
  host: "smtp.gmail.com",
  port: 587,
  security: "starttls",
  username: "",
  fromAddress: "",
  fromName: "",
  sendDirect: true,
  readInbox: false,
  imapHost: "",
};

export function EmailAccountCard() {
  const [view, setView] = useState<MailAccountView | null>(null);
  const [form, setForm] = useState<MailAccount>(EMPTY);
  const [preset, setPreset] = useState("gmail");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [sent, setSent] = useState<SentMail[]>([]);

  const load = (v: MailAccountView | null) => {
    setView(v);
    if (v?.account) {
      setForm(v.account);
      setPreset(MAIL_PRESETS.find((p) => p.host === v.account!.host)?.id ?? "custom");
    }
  };

  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.mailAccountGet().then(load).catch(() => undefined);
    void ipc.mailSentList().then((s) => setSent(s ?? [])).catch(() => undefined);
  }, []);

  const choose = (id: string) => {
    setPreset(id);
    const p = MAIL_PRESETS.find((x) => x.id === id);
    if (p && p.id !== "custom") setForm((f) => ({ ...f, host: p.host, port: p.port, security: p.security, imapHost: "" }));
  };

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    setErr(null);
    setMsg(null);
    try {
      await fn();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  const save = (e: FormEvent) => {
    e.preventDefault();
    void run(async () => {
      const next = await ipc.mailAccountSet({ ...form, username: form.username || form.fromAddress }, password || undefined);
      setPassword("");
      load(next);
      setMsg("Email account saved.");
    });
  };

  const help = MAIL_PRESETS.find((p) => p.id === preset)?.help ?? "";
  const ready = !!view?.account && view.hasPassword;

  return (
    <article className="card email-account-card">
      <header>
        <Icon name="mail" size={17} />
        <h3>Email account</h3>
        <span className="card-meta">
          <small className={`pill ${ready && form.sendDirect ? "on" : ""}`}>{ready ? (form.sendDirect ? "Sends directly" : "Drafts only") : "Not set up"}</small>
        </span>
      </header>
      <p className="muted small">
        Connect your own mailbox so Nexo can really send email after you click Confirm, and read your inbox if you allow it. Without it, Nexo opens a draft in your mail app. Your password stays in this computer's secure key store.
      </p>
      {!inDesktop() ? (
        <p className="muted small">Available in the desktop app.</p>
      ) : (
        <form className="profile-form" onSubmit={save}>
          <label className="profile-field">
            Provider
            <select value={preset} onChange={(e) => choose(e.target.value)} disabled={busy}>
              {MAIL_PRESETS.map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
            </select>
          </label>
          <div className="profile-row">
            <label className="profile-field">
              Your email address
              <input type="email" required value={form.fromAddress} onChange={(e) => setForm({ ...form, fromAddress: e.target.value })} placeholder="you@example.com" autoComplete="email" />
            </label>
            <label className="profile-field">
              Name shown to people
              <input value={form.fromName} maxLength={64} onChange={(e) => setForm({ ...form, fromName: e.target.value })} placeholder="Your name" />
            </label>
          </div>
          <label className="profile-field">
            Password or app password {view?.hasPassword && <small className="muted">(saved — leave empty to keep it)</small>}
            <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="off" placeholder={view?.hasPassword ? "••••••••" : "App password"} />
          </label>
          {help && <p className="muted small">{help}</p>}
          {preset === "custom" && (
            <div className="profile-row">
              <label className="profile-field">
                SMTP server
                <input value={form.host} onChange={(e) => setForm({ ...form, host: e.target.value })} placeholder="smtp.example.com" />
              </label>
              <label className="profile-field">
                Port
                <input type="number" min={1} max={65535} value={form.port} onChange={(e) => setForm({ ...form, port: Number(e.target.value) || 0 })} />
              </label>
              <label className="profile-field">
                Security
                <select value={form.security} onChange={(e) => setForm({ ...form, security: e.target.value as MailAccount["security"] })}>
                  <option value="starttls">STARTTLS (587)</option>
                  <option value="tls">TLS (465)</option>
                </select>
              </label>
            </div>
          )}
          <label className="profile-check">
            <input type="checkbox" checked={form.sendDirect} onChange={(e) => setForm({ ...form, sendDirect: e.target.checked })} />
            Send directly from this account (you still confirm every email)
          </label>
          <label className="profile-check">
            <input type="checkbox" checked={form.readInbox} onChange={(e) => setForm({ ...form, readInbox: e.target.checked })} />
            Let Nexo read my inbox (only looking: nothing is marked, moved or deleted)
          </label>
          {form.readInbox && preset === "outlook" && <p className="muted small">Microsoft no longer lets other apps read mail with a password, so this works for sending only.</p>}
          {form.readInbox && preset === "custom" && (
            <label className="profile-field">
              Server for reading (IMAP, port 993)
              <input value={form.imapHost} onChange={(e) => setForm({ ...form, imapHost: e.target.value })} placeholder="imap.example.com (empty: found from the SMTP server)" />
            </label>
          )}
          <div className="profile-actions">
            <button type="submit" className="primary-btn" disabled={busy}>{busy ? "Saving…" : "Save"}</button>
            <button type="button" className="secondary" disabled={busy || !view?.account} onClick={() => void run(async () => { setMsg((await ipc.mailAccountTest()) ?? null); })}>
              Test sign-in
            </button>
            <button type="button" className="secondary" disabled={busy || !view?.account} onClick={() => void run(async () => { load(await ipc.mailAccountClear()); setForm(EMPTY); setPreset("gmail"); setMsg("Email account removed."); })}>
              Remove
            </button>
          </div>
          {msg && <p className="small" role="status">{msg}</p>}
          {err && <p className="chat-error" role="alert">{err}</p>}
          {sent.length > 0 && (
            <details>
              <summary className="small">Sent by Nexo ({sent.length})</summary>
              <ul className="link-list small">
                {sent.slice(0, 10).map((m) => (
                  <li key={`${m.at}-${m.to}`}>{new Date(m.at * 1000).toLocaleString()} · {m.to} · {m.subject}</li>
                ))}
              </ul>
            </details>
          )}
        </form>
      )}
    </article>
  );
}
