/** M114: calendars from any service through their private link. */

import { useEffect, useState, type FormEvent } from "react";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";
import { inDesktop, ipc, type CalendarLink } from "../lib/ipc";

export function CalendarCard() {
  const [list, setList] = useState<CalendarLink[]>([]);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  useEffect(() => { if (inDesktop()) void ipc.calendarLinks().then((l) => l && setList(l)).catch(() => undefined); }, []);
  const run = (p: Promise<CalendarLink[] | null>, after?: () => void) => {
    setBusy(true);
    setErr("");
    void p.then((l) => { if (l) setList(l); after?.(); }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };
  const add = (e: FormEvent) => {
    e.preventDefault();
    run(ipc.calendarLinkAdd(name, url), () => { setName(""); setUrl(""); });
  };
  return (
    <article className="card">
      <header>
        <Icon name="bell" size={17} />
        <h3>Calendars</h3>
        <span className="card-meta"><small className={`pill ${list.length ? "on" : ""}`}>{list.length ? `${list.length} connected` : "None yet"}</small></span>
      </header>
      <p className="muted small">{ai()} reads your events for briefings, reminders and questions like “when am I free?”. It cannot change anything there. On a Mac the Calendar app works without this.</p>
      {list.length > 0 && (
        <ul className="list">
          {list.map((c) => (
            <li key={c.id} className="split-row">
              <span className="small"><b>{c.name}</b> <span className="muted">· {c.host}</span></span>
              <button type="button" className="ghost danger" disabled={busy} onClick={() => run(ipc.calendarLinkRemove(c.id))}>Remove</button>
            </li>
          ))}
        </ul>
      )}
      <form className="profile-form" onSubmit={add}>
        <label className="profile-field">Name
          <input value={name} maxLength={40} required placeholder="Work" onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="profile-field">Private link (.ics)
          <input type="password" value={url} required autoComplete="off" placeholder="https://calendar.google.com/calendar/ical/…/basic.ics" onChange={(e) => setUrl(e.target.value)} />
        </label>
        <button type="submit" className="secondary" disabled={busy || !inDesktop() || !name.trim() || !url.trim()}>{busy ? "Reading it…" : "Connect"}</button>
      </form>
      <details>
        <summary className="small">Where do I find the link?</summary>
        <ul className="muted small">
          <li>Google: Calendar on the web, Settings, your calendar, “Secret address in iCal format”.</li>
          <li>Outlook: Calendar on the web, Settings, Shared calendars, Publish a calendar, copy the ICS link.</li>
          <li>iCloud: share the calendar as a public calendar and copy its link.</li>
        </ul>
        <p className="muted small">Whoever has the link can read that calendar, so treat it like a password. It is kept encrypted here.</p>
      </details>
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
