/** Watchers (M70, M119): Nexo looks out for something, and does what you wrote when it happens. */

import { useState, type Dispatch, type FormEvent, type SetStateAction } from "react";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";
import {
  createWebTrigger,
  TRIGGER_KIND_LABEL,
  TRIGGER_PLACEHOLDER,
  validateWebTriggerInput,
} from "../lib/activityView";
import { inDesktop, ipc, type EventTrigger, type TriggerKind, type TriggersState } from "../lib/ipc";

const WHEN: Record<TriggerKind, string> = {
  new_mail: "a new email comes",
  folder_watch: "something changes in a folder",
  web_diff: "a web page changes",
  before_meeting: "a meeting is about to start",
  countdown: "a date and time is reached",
};

const IDEA: Record<TriggerKind, string> = {
  new_mail: "Sum it up in two lines and draft an answer",
  folder_watch: "Read the new file and tell me what it is",
  web_diff: "Tell me only if the price or a date changed",
  before_meeting: "Tell me who is coming and what we last wrote about",
  countdown: "Remind me to send the report",
};

/** "Email from ali@example.com": a name when you gave none. */
export function watcherTitle(kind: TriggerKind, target: string): string {
  const t = target.trim();
  if (kind === "new_mail") return !t || /^any$/i.test(t) ? "New email" : `Email ${t}`;
  if (kind === "folder_watch") return `Folder ${t.split(/[/\\]/).filter(Boolean).pop() ?? t}`;
  if (kind === "web_diff") return `Page ${t.replace(/^https?:\/\//i, "").split("/")[0]}`;
  if (kind === "before_meeting") return "Before meetings";
  return "Countdown";
}

function what(t: EventTrigger): string {
  if (t.kind === "new_mail") return t.target === "any" ? "every email" : t.target;
  if (t.kind === "before_meeting") return `${t.target} minutes before`;
  if (t.kind === "countdown" && /^\d+$/.test(t.target)) return new Date(Number(t.target) * 1000).toLocaleString();
  return t.target;
}

export function WatchersCard({ ts, setTs, thinks, onPrivacy, log }: {
  ts: TriggersState;
  setTs: Dispatch<SetStateAction<TriggersState>>;
  /** Background reasoning is on, so the work can be done. */
  thinks: boolean;
  onPrivacy: () => void;
  log: (text: string) => void;
}) {
  const [kind, setKind] = useState<TriggerKind>("new_mail");
  const [target, setTarget] = useState("");
  const [order, setOrder] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const optional = kind === "new_mail" || kind === "before_meeting";

  const run = (p: Promise<TriggersState | null>, then?: () => void) => {
    setBusy(true);
    setErr("");
    void p.then((r) => { if (r) setTs(r); then?.(); }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };
  const change = (id: string, part: Partial<EventTrigger>) =>
    setTs((c) => ({ ...c, triggers: c.triggers.map((x) => (x.id === id ? { ...x, ...part } : x)) }));

  const add = (e: FormEvent) => {
    e.preventDefault();
    const title = watcherTitle(kind, target);
    const cleared = () => { setTarget(""); setOrder(""); log(`Watching: ${title}`); };
    if (!inDesktop()) {
      const msg = validateWebTriggerInput(kind, title, target);
      if (msg) { setErr(msg); return; }
      setErr("");
      setTs((c) => ({ ...c, triggers: [...c.triggers, createWebTrigger(title, kind, target, order)] }));
      cleared();
      return;
    }
    run(ipc.triggersAdd(title, kind, target, order), cleared);
  };

  const on = ts.triggers.filter((t) => t.enabled && !t.paused).length;
  return (
    <article className="card wide">
      <header>
        <Icon name="radar" size={17} />
        <h3>When something happens</h3>
        <span className="card-meta"><span className={`tag tag-${ts.stopped || ts.watcherPaused || !on ? "off" : "live"}`}>{ts.stopped ? "Emergency stop" : ts.watcherPaused ? "Paused" : `${on} watching`}</span></span>
      </header>
      <p className="muted small">{ai()} looks out for new email, files, page changes or meetings, and does what you wrote when it happens. It only looks things up by itself; what it wants to send or change waits under Goals for your yes. You can also just say it: “when an email from Ali comes, sum it up”.</p>
      {!thinks && ts.triggers.some((t) => t.actionPrompt) && (
        <p className="small">Background reasoning is off, so {ai()} only tells you that something happened. <button type="button" className="link" onClick={onPrivacy}>Turn it on in Privacy</button></p>
      )}

      <form className="profile-form" onSubmit={add}>
        <div className="profile-row">
          <label className="profile-field">When
            <select value={kind} onChange={(e) => { setKind(e.target.value as TriggerKind); setTarget(""); }}>
              {(Object.keys(WHEN) as TriggerKind[]).map((k) => <option key={k} value={k}>{WHEN[k]}</option>)}
            </select>
          </label>
          <label className="profile-field">{kind === "new_mail" ? "From or about (empty: every email)" : kind === "before_meeting" ? "Minutes before" : "Which"}
            <input className="field" value={target} required={!optional} placeholder={TRIGGER_PLACEHOLDER[kind]} onChange={(e) => setTarget(e.target.value)} />
          </label>
        </div>
        <label className="profile-field">What should {ai()} do then? (empty: just tell me)
          <input className="field" value={order} maxLength={1000} placeholder={IDEA[kind]} onChange={(e) => setOrder(e.target.value)} />
        </label>
        <div className="profile-actions">
          <button type="submit" className="primary-btn" disabled={busy || (!optional && !target.trim())}>Watch</button>
          {ts.triggers.length > 0 && <>
            <button type="button" className="secondary" disabled={busy || ts.stopped || !inDesktop()} onClick={() => run(ipc.triggersRunNow())}>{busy ? "Checking…" : "Check now"}</button>
            <button type="button" className="ghost" disabled={busy} onClick={() => inDesktop() ? run(ipc.triggersPause("__all__", !ts.watcherPaused)) : setTs((c) => ({ ...c, watcherPaused: !c.watcherPaused }))}>{ts.watcherPaused ? "Resume all" : "Pause all"}</button>
          </>}
        </div>
      </form>
      {err && <p className="chat-error" role="alert">{err}</p>}

      {ts.triggers.length > 0 && (
        <ul className="list trigger-list">
          {ts.triggers.map((t) => {
            const active = t.enabled && !t.paused;
            return (
              <li key={t.id}>
                <span className={`tag tag-${t.problem ? "partial" : active ? "live" : "off"}`}>{TRIGGER_KIND_LABEL[t.kind]}</span>
                <div className="sug-copy">
                  <b>{t.title}</b>
                  <small>{what(t)} · {t.fireCount ? `happened ${t.fireCount}×` : "nothing yet"}{active ? "" : t.kind === "countdown" && t.fireCount ? " · over" : " · paused"}</small>
                  {t.actionPrompt && <small>Then: {t.actionPrompt}</small>}
                  {t.problem && <small className="chat-error">{t.problem}</small>}
                </div>
                <button type="button" className="secondary" disabled={busy} onClick={() => {
                  if (!inDesktop()) { change(t.id, { paused: active, enabled: true }); return; }
                  // Switched off in an older version: on again, and not paused.
                  run(active ? ipc.triggersPause(t.id, true) : ipc.triggersToggle(t.id, true).then(() => ipc.triggersPause(t.id, false)));
                }}>{active ? "Pause" : "Resume"}</button>
                <button type="button" className="icon-btn" aria-label={`Stop watching ${t.title}`} disabled={busy} onClick={() => inDesktop() ? run(ipc.triggersDelete(t.id)) : setTs((c) => ({ ...c, triggers: c.triggers.filter((x) => x.id !== t.id) }))}>
                  <Icon name="x" size={12} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </article>
  );
}
