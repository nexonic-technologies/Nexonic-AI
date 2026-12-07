/** M108: Settings › Phone — pair the Android companion app and send/receive encrypted remote tasks. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type RemoteClientInfo, type RemoteStatus, type RemoteTaskView } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { Icon } from "./Icon";

export function PhonePanel() {
  return /Android/i.test(navigator.userAgent) ? <PhoneClientCard /> : <PhoneCard />;
}

function PhoneCard() {
  const [st, setSt] = useState<RemoteStatus | null>(null);
  const [err, setErr] = useState("");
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
      <p className="muted small">Ask from the {ai()} Android app and this computer does the task; your phone shows live steps and the report. Messages are encrypted end to end between your paired phone and this computer. Works on the same Wi-Fi, or anywhere over a VPN that reaches this computer (e.g. Tailscale).</p>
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
                <li key={d.id} style={{ display: "flex", justifyContent: "space-between", gap: 8, padding: "4px 0" }}>
                  <span className="small"><b>{d.name}</b> <span className="muted">· last seen {new Date(d.lastSeen * 1000).toLocaleString()}</span></span>
                  <button type="button" className="ghost" onClick={() => run(ipc.remoteForget(d.id))}>Remove</button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {err && <p className="chat-error">{err}</p>}
    </article>
  );
}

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
  return (
    <article className="card wide">
      <header><Icon name="spark" size={17} /><h3>Send tasks to my computer</h3></header>
      {!info?.paired ? (
        <>
          <p className="muted small">On your computer, open Settings › Phone, turn on “Let my phone send tasks” and press “Pair a phone”. Then type its address and code here.</p>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <input className="field" placeholder="Computer address, e.g. 192.168.1.5" aria-label="Computer address" value={host} onChange={(e) => setHost(e.target.value)} />
            <input className="field" placeholder="Code, e.g. ABCD-EFGH-2345" aria-label="Pairing code" value={code} onChange={(e) => setCode(e.target.value)} />
            <button type="button" className="primary-btn" onClick={pair}>Pair</button>
          </div>
        </>
      ) : (
        <>
          <p className="muted small">Paired with <b>{info.computer}</b> at {info.host}. <button type="button" className="link" onClick={() => void ipc.remoteClientForget().then(() => setInfo({ paired: false, host: "", computer: "" }))}>Unpair</button></p>
          <div style={{ display: "flex", gap: 6 }}>
            <input className="field" style={{ flex: 1 }} placeholder="Ask your computer… e.g. turn on Night Shift" aria-label="Task for your computer" value={text}
              onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") send(); }} />
            <button type="button" className="primary-btn" onClick={send} disabled={!text.trim()}>Send</button>
          </div>
          {task && (
            <div className="nexo-report" style={{ marginTop: 8 }}>
              <div className="nexo-report-h"><b>{task.state === "done" ? "Done" : task.state === "failed" ? "Could not finish" : task.state === "waiting" ? "Waiting for you at the computer" : "Working…"}</b></div>
              {task.text && <p className="nexo-report-goal">“{task.text}”</p>}
              <ol>{(task.steps ?? []).map((s2, i) => <li key={i}>{s2}</li>)}</ol>
              {task.outcome && <p className="nexo-report-out">{task.outcome}</p>}
            </div>
          )}
        </>
      )}
      {err && <p className="chat-error">{err}</p>}
    </article>
  );
}
