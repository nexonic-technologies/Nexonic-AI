/** M113: long goals. Nexo works on them by itself for days, keeps notes and asks when it needs you.
 *  The same list is used on the computer and on the paired phone. */

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";
import { inDesktop, ipc, type Goal, type GoalAsk, type GoalStep, type GoalsView } from "../lib/ipc";
import { TOOL_LABEL } from "../lib/toolNames";
import type { ToolKind } from "../lib/conversation";

export interface GoalsApi {
  load: () => Promise<GoalsView | null>;
  create: (title: string, detail: string, everyMinutes: number, until: number | null) => Promise<GoalsView | null>;
  control: (id: string, what: GoalStep) => Promise<GoalsView | null>;
  decide: (goal: string, ask: string, ok: boolean, text: string) => Promise<GoalsView | null>;
}

const HERE: GoalsApi = {
  load: ipc.goalsState,
  create: (t, d, e, u) => ipc.goalsCreate(t, d, e, u, 0),
  control: ipc.goalsControl,
  decide: ipc.goalsDecide,
};

const EVERY: [number, string][] = [[0, "When it makes sense"], [60, "Every hour"], [360, "Every 6 hours"], [1440, "Every day"], [10080, "Every week"]];
const time = (s: number) => new Date(s * 1000).toLocaleString([], { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

function status(g: Goal, working: boolean, off: boolean): string {
  if (working) return "Working on it now";
  if (g.state === "done") return "Finished";
  if (g.state === "paused") return `Paused${g.why ? `: ${g.why}` : ""}`;
  if (g.state === "waiting") return "Waiting for you";
  if (g.watcher && !g.events?.length) return "Rests until it happens again";
  if (off) return "Waiting: background reasoning is off";
  return `Next: ${time(g.nextAt)}${g.why ? ` (last time: ${g.why})` : ""}`;
}

function AskRow({ ask, busy, onDecide }: { ask: GoalAsk; busy: boolean; onDecide: (ok: boolean, text: string) => void }) {
  const [text, setText] = useState("");
  if (ask.kind === "question") {
    return (
      <form className="goal-ask" onSubmit={(e) => { e.preventDefault(); if (text.trim()) onDecide(true, text.trim()); }}>
        <p>{ask.target}</p>
        <div className="row-actions">
          <input className="field" aria-label="Your answer" placeholder="Your answer" value={text} onChange={(e) => setText(e.target.value)} />
          <button type="submit" className="primary-btn" disabled={busy || !text.trim()}>Answer</button>
        </div>
      </form>
    );
  }
  return (
    <div className="goal-ask">
      <p>{TOOL_LABEL[ask.kind as ToolKind] ?? ask.kind}: <b>{ask.target}</b></p>
      <div className="row-actions">
        <button type="button" className="primary-btn" disabled={busy} onClick={() => onDecide(true, "")}>Yes, do it</button>
        <button type="button" className="secondary" disabled={busy} onClick={() => onDecide(false, "")}>No</button>
      </div>
    </div>
  );
}

export function GoalsCard({ api = HERE, onPrivacy }: { api?: GoalsApi; onPrivacy?: () => void }) {
  const [view, setView] = useState<GoalsView | null>(null);
  const [adding, setAdding] = useState(false);
  const [title, setTitle] = useState("");
  const [detail, setDetail] = useState("");
  const [every, setEvery] = useState(0);
  const [until, setUntil] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const remote = api !== HERE;

  const run = useCallback((p: Promise<GoalsView | null>) => {
    setBusy(true);
    setErr("");
    return p.then((v) => { if (v) setView(v); return true; }).catch((e) => { setErr(String(e)); return false; }).finally(() => setBusy(false));
  }, []);

  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let off: (() => void) | undefined;
    const load = () => void api.load().then((v) => { if (!gone && v) setView(v); }).catch((e) => { if (!gone) setErr(String(e)); });
    load();
    // The phone has no events from the computer, so it looks now and then.
    const timer = remote ? window.setInterval(load, 15_000) : 0;
    if (!remote) {
      void import("@tauri-apps/api/event").then(({ listen }) =>
        listen<GoalsView>("goals-changed", (e) => { if (!gone) setView(e.payload); }).then((u) => { if (gone) u(); else off = u; }),
      ).catch(() => undefined);
    }
    return () => { gone = true; window.clearInterval(timer); off?.(); };
  }, [api, remote]);

  const add = (e: FormEvent) => {
    e.preventDefault();
    // The end of that day, here.
    const end = until ? Math.floor(new Date(`${until}T23:59:00`).getTime() / 1000) : null;
    void run(api.create(title.trim(), detail.trim(), every, end)).then((ok) => {
      if (!ok) return;
      setAdding(false);
      setTitle(""); setDetail(""); setEvery(0); setUntil("");
    });
  };

  const goals = [...(view?.goals ?? [])].sort((a, b) => Number(a.state === "done") - Number(b.state === "done") || b.nextAt - a.nextAt);
  const waiting = goals.filter((g) => g.state === "waiting").length;
  return (
    <article className="card wide goals-card">
      <header>
        <Icon name="target" size={17} />
        <h3>Goals</h3>
        <span className="card-meta"><span className={`tag tag-${waiting ? "partial" : goals.length ? "live" : "off"}`}>{waiting ? `${waiting} waiting for you` : goals.filter((g) => g.state === "active").length ? "Working" : "None running"}</span></span>
      </header>
      <p className="muted small">Something that takes days: “find a flat in Lahore under 2 crore”, “tell me when the visa form changes”. {ai()} works on it by itself in short rounds, keeps notes, and only looks things up on its own; sending, buying or changing something waits here for your yes.</p>
      {view?.off && goals.length > 0 && (
        <p className="small">Goals rest while Background reasoning is off.{onPrivacy && <> <button type="button" className="link" onClick={onPrivacy}>Turn it on in Privacy</button></>}</p>
      )}

      <ul className="goal-list">
        {goals.map((g) => {
          const open = g.asks.filter((a) => a.state === "open");
          return (
            <li key={g.id} className={`goal ${g.state}`}>
              <div className="goal-head">
                <div><b>{g.title}</b><small className="muted">{status(g, view?.working === g.id, !!view?.off)}</small></div>
                <div className="row-actions">
                  {g.state === "done" || g.state === "paused"
                    ? <button type="button" className="ghost" disabled={busy} onClick={() => void run(api.control(g.id, "resume"))}>Go on</button>
                    : <>
                        {g.state === "active" && view?.working !== g.id && (!g.watcher || !!g.events?.length) && <button type="button" className="ghost" disabled={busy || view?.off} onClick={() => void run(api.control(g.id, "now"))}>Work now</button>}
                        <button type="button" className="ghost" disabled={busy} onClick={() => void run(api.control(g.id, "pause"))}>Pause</button>
                      </>}
                  <button type="button" className="ghost danger" disabled={busy} onClick={() => void run(api.control(g.id, "delete"))}>Delete</button>
                </div>
              </div>
              {open.map((a) => <AskRow key={a.id} ask={a} busy={busy} onDecide={(ok, text) => void run(api.decide(g.id, a.id, ok, text))} />)}
              {g.result && <p className="goal-result">{g.result}</p>}
              {(g.plan.length > 0 || g.notes.length > 0) && (
                <details>
                  <summary className="small">Plan and notes ({g.notes.length}) {g.watcher ? ` · worked ${g.runs}×` : ` · round ${g.runs} of ${g.maxRuns}`}</summary>
                  {g.plan.length > 0 && <ul className="goal-plan">{g.plan.map((p, i) => <li key={i} className={p.done ? "done" : ""}>{p.done ? "✓" : "○"} {p.text}</li>)}</ul>}
                  <ul className="goal-notes">{[...g.notes].reverse().map((n, i) => <li key={i}><small className="muted">{time(n.at)}</small> {n.text}</li>)}</ul>
                </details>
              )}
            </li>
          );
        })}
      </ul>

      {adding ? (
        <form className="profile-form" onSubmit={add}>
          <label className="profile-field">What should {ai()} reach?
            <input className="field" value={title} maxLength={80} required minLength={3} autoFocus placeholder="A flat in Lahore under 2 crore" onChange={(e) => setTitle(e.target.value)} />
          </label>
          <label className="profile-field">What matters, and when is it done?
            <textarea className="field" rows={3} maxLength={1500} value={detail} placeholder="3 rooms, near DHA. Show me good ones; done when I say so." onChange={(e) => setDetail(e.target.value)} />
          </label>
          {!remote && (
            <div className="profile-row">
              <label className="profile-field">Look at it
                <select value={every} onChange={(e) => setEvery(Number(e.target.value))}>{EVERY.map(([m, l]) => <option key={m} value={m}>{l}</option>)}</select>
              </label>
              <label className="profile-field">Until (optional)
                <input type="date" value={until} onChange={(e) => setUntil(e.target.value)} />
              </label>
            </div>
          )}
          <div className="profile-actions">
            <button type="submit" className="primary-btn" disabled={busy || title.trim().length < 3}>Start</button>
            <button type="button" className="ghost" onClick={() => setAdding(false)}>Cancel</button>
          </div>
        </form>
      ) : (
        <button type="button" className="secondary" disabled={!inDesktop()} onClick={() => setAdding(true)}>New goal</button>
      )}
      {!inDesktop() && <p className="muted small">Goals run in the desktop app.</p>}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
