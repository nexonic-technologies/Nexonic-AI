/** M108: Settings › Phone — pair the Android companion app and send/receive encrypted remote tasks. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type RemoteClientInfo, type RemoteStatus, type RemoteTaskView } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { GoalsCard, type GoalsApi } from "./GoalsCard";
import { Icon } from "./Icon";

export function PhonePanel() {
  return /Android/i.test(navigator.userAgent) ? <PhoneClientCard /> : <PhoneCard />;
}

function PhoneCard() {
  const [st, setSt] = useState<RemoteStatus | null>(null);
  const [err, setErr] = useState("");
  const [home, setHome] = useState(false);
  const [relay, setRelay] = useState("");
  const [relayKey, setRelayKey] = useState("");
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => { void ipc.homeState().then((v) => setHome(!!v)).catch(() => undefined); }, []);
  useEffect(() => { if (st?.relay) setRelay(st.relay); }, [st?.relay]);
  const load = () => void ipc.remoteStatus().then((v) => v && setSt(v)).catch(() => undefined);
  useEffect(() => {
    load();
    let off: (() => void) | undefined;
    if (inDesktop()) void import("@tauri-apps/api/event").then(({ listen }) => listen("remote-changed", load).then((u) => { off = u; })).catch(() => undefined);
    return () => off?.();
  }, []);
  // count the pairing code down
  useEffect(() => {
    if (!st?.code) return;
    const t = window.setInterval(load, 1000);
    return () => window.clearInterval(t);
  }, [st?.code]);
  const run = (p: Promise<RemoteStatus | null>) => { setErr(""); p.then((v) => v && setSt(v)).catch((e) => setErr(String(e))); };
  return (
    <article className="card">
      <header><Icon name="spark" size={17} /><h3>Phone</h3></header>
      <label className="inline-switch">Let my phone send tasks
        <button
          type="button"
          className={`pill ${st?.enabled ? "on" : ""}`}
          role="switch"
          aria-checked={!!st?.enabled}
          aria-label="Let my phone send tasks"
          disabled={!st}
          onClick={() => run(ipc.remoteSet(!st?.enabled))}
        >
          {st?.enabled ? "On" : "Off"}
        </button>
      </label>
      <p className="muted small">Ask from the {ai()} Android app and this computer does the task; your phone shows live steps and the report. Messages are encrypted end to end between your paired phone and this computer. Works on the same Wi-Fi; from anywhere with a relay (below) or a VPN such as Tailscale.</p>
      {st?.enabled && (
        <>
          <p className="small">Address: <b>{st.addresses.length ? st.addresses.join(", ") : "not on a network"}</b> · port {st.port}{st.running ? "" : " · starting…"}</p>
          {st.note && <p className="chat-error">{st.note}</p>}
          {st.code ? (
            <p className="small">On your phone, enter the address above and this code: <b style={{ fontSize: 18, letterSpacing: 2 }}>{st.code}</b> <span className="muted">({st.codeSecondsLeft}s)</span></p>
          ) : (
            <button type="button" className="secondary" onClick={() => run(ipc.remotePairStart())}>Pair a phone</button>
          )}
          {st.devices.length > 0 && (
            <ul className="list">
              {st.devices.map((d) => (
                <li key={d.id} className="split-row">
                  <span className="small"><b>{d.name}</b> <span className="muted">· last seen {new Date(d.lastSeen * 1000).toLocaleString()}</span></span>
                  <button type="button" className="ghost" onClick={() => run(ipc.remoteForget(d.id))}>Remove</button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {st?.enabled && (
        <details open={!!st.relay}>
          <summary className="small">From anywhere: relay {st.relay ? (st.relayOn ? "· connected" : "· not connected") : "· not set up"}</summary>
          <p className="muted small">A relay is a tiny program on any server of yours that passes the messages on. They stay encrypted between your phone and this computer; the relay cannot read them. How to start one is in the Nexo Home guide on our GitHub page.</p>
          <form className="row-actions" onSubmit={(e) => { e.preventDefault(); setBusy(true); setErr(""); void ipc.remoteRelay(relay.trim(), relayKey).then((v) => { if (v) setSt(v); setRelayKey(""); }).catch((x) => setErr(String(x))).finally(() => setBusy(false)); }}>
            <input className="field" placeholder="https://relay.example.com" aria-label="Relay address" value={relay} onChange={(e) => setRelay(e.target.value)} />
            <input className="field" type="password" placeholder="Its password, if it has one" aria-label="Relay password" autoComplete="off" value={relayKey} onChange={(e) => setRelayKey(e.target.value)} />
            <button type="submit" className="secondary" disabled={busy}>{busy ? "Connecting…" : relay.trim() || !st.relay ? "Save" : "Remove"}</button>
          </form>
          {st.relayNote && <p className="chat-error">{st.relayNote}</p>}
          {st.relayLink && (
            <p className="small">A phone that is paired already finds this way by itself. To pair one that is somewhere else, enter this as the address: <code>{st.relayLink}</code>{" "}
              <button type="button" className="link" onClick={() => void navigator.clipboard.writeText(st.relayLink).then(() => setCopied(true)).catch(() => undefined)}>{copied ? "Copied" : "Copy"}</button>
            </p>
          )}
        </details>
      )}
      <label className="inline-switch">Nexo Home: always ready
        <button type="button" className={`pill ${home ? "on" : ""}`} role="switch" aria-checked={home} aria-label="Nexo Home: always ready" disabled={!inDesktop()}
          onClick={() => { setErr(""); void ipc.homeSet(!home).then((v) => setHome(!!v)).catch((e) => setErr(String(e))); }}>{home ? "On" : "Off"}</button>
      </label>
      <p className="muted small">For a computer that stays on for you: it does not fall asleep (the screen may go dark), opens {ai()} at login and keeps your permissions after a restart. Turning it off switches these three back.</p>
      {err && <p className="chat-error">{err}</p>}
    </article>
  );
}

const ON_COMPUTER: GoalsApi = {
  load: ipc.remoteClientGoals,
  create: (title, detail) => ipc.remoteClientGoal("create", "", title, detail).then(ipc.remoteClientGoals),
  control: (id, what) => ipc.remoteClientGoal(what, id).then(ipc.remoteClientGoals),
  decide: (goal, ask, ok, text) => ipc.remoteClientDecide(goal, ask, ok, text).then(ipc.remoteClientGoals),
};

function PhoneClientCard() {
  const [info, setInfo] = useState<RemoteClientInfo | null>(null);
  const [host, setHost] = useState("");
  const [code, setCode] = useState("");
  const [text, setText] = useState("");
  const [task, setTask] = useState<RemoteTaskView | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => { void ipc.remoteClientInfo().then((v) => v && setInfo(v)).catch(() => undefined); }, []);
  useEffect(() => {
    if (!task?.id || task.state === "done" || task.state === "failed") return;
    const id = task.id;
    const t = window.setInterval(() => {
      void ipc.remoteClientStatus(id).then((v) => v && setTask({ ...v, id })).catch(() => undefined);
    }, 2000);
    return () => window.clearInterval(t);
  }, [task?.id, task?.state]);
  const pair = () => {
    setErr("");
    ipc.remoteClientPair(host, code, "Android phone").then((v) => v && setInfo(v)).catch((e) => setErr(String(e)));
  };
  const send = () => {
    if (!text.trim()) return;
    setErr("");
    ipc.remoteClientSend(text.trim()).then((id) => { if (id) { setTask({ id, state: "running", text: text.trim(), steps: [] }); setText(""); } }).catch((e) => setErr(String(e)));
  };
  const answer = (ok: boolean) => {
    if (!task?.id || !task.ask) return;
    setErr("");
    const { id, ask } = task;
    setTask({ ...task, state: "running", ask: null });
    ipc.remoteClientAnswer(id, ask, ok).catch((e) => setErr(String(e)));
  };
  return (
    <>
    <article className="card wide">
      <header><Icon name="spark" size={17} /><h3>Send tasks to my computer</h3></header>
      {!info?.paired ? (
        <>
          <p className="muted small">On your computer, open Settings › Phone, turn on “Let my phone send tasks” and press “Pair a phone”. Then type its address and code here.</p>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <input className="field" placeholder="Address, e.g. 192.168.1.5 or the relay link" aria-label="Computer address" value={host} onChange={(e) => setHost(e.target.value)} />
            <input className="field" placeholder="Code, e.g. ABCD-EFGH-2345" aria-label="Pairing code" value={code} onChange={(e) => setCode(e.target.value)} />
            <button type="button" className="primary-btn" onClick={pair}>Pair</button>
          </div>
        </>
      ) : (
        <>
          <p className="muted small">Paired with <b>{info.computer}</b>. <button type="button" className="link" onClick={() => void ipc.remoteClientForget().then(() => setInfo({ paired: false, host: "", computer: "" }))}>Unpair</button></p>
          <div style={{ display: "flex", gap: 6 }}>
            <input className="field" style={{ flex: 1 }} placeholder="Ask your computer… e.g. turn on Night Shift" aria-label="Task for your computer" value={text}
              onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") send(); }} />
            <button type="button" className="primary-btn" onClick={send} disabled={!text.trim()}>Send</button>
          </div>
          {task && (
            <div className="nexo-report" style={{ marginTop: 8 }}>
              <div className="nexo-report-h"><b>{task.state === "done" ? "Done" : task.state === "failed" ? "Could not finish" : task.state === "waiting" ? "Waiting for you" : "Working…"}</b></div>
              {task.text && <p className="nexo-report-goal">“{task.text}”</p>}
              <ol>{(task.steps ?? []).map((s2, i) => <li key={i}>{s2}</li>)}</ol>
              {task.ask && (
                <div className="goal-ask">
                  <p><b>{task.ask}</b></p>
                  <div className="row-actions">
                    <button type="button" className="primary-btn" onClick={() => answer(true)}>Yes, do it</button>
                    <button type="button" className="secondary" onClick={() => answer(false)}>No</button>
                  </div>
                </div>
              )}
              {task.outcome && <p className="nexo-report-out">{task.outcome}</p>}
            </div>
          )}
        </>
      )}
      {err && <p className="chat-error">{err}</p>}
    </article>
    {info?.paired && <GoalsCard api={ON_COMPUTER} />}
    </>
  );
}
