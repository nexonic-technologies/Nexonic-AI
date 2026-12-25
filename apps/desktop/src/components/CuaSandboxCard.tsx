/** M72 Sandboxed Visual Browser (CUA) & Zero-Exposure Credential Handoff Card. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type SandboxState, type SandboxStepInput, type SandboxStepKind } from "../lib/ipc";
import { MAX_SANDBOX_STEPS, maskSecretPreview, validateSandboxForm, validateVaultSecret, WEB_EMPTY_SANDBOX } from "../lib/cuaAndConnectors";
import { Icon } from "./Icon";

const STEP_LABELS: Record<SandboxStepKind, string> = {
  navigate: "Navigate URL",
  extract_dom: "Extract DOM",
  click_selector: "Click selector",
  type_field: "Type field",
  scroll: "Scroll viewport",
  verify_text: "Verify text",
  auth_handoff: "Auth handoff checkpoint",
};

export function CuaSandboxCard() {
  const [st, setSt] = useState<SandboxState>(WEB_EMPTY_SANDBOX);
  const [goal, setGoal] = useState("");
  const [url, setUrl] = useState("https://example.com");
  const [kind, setKind] = useState<SandboxStepKind>("extract_dom");
  const [target, setTarget] = useState("main");
  const [steps, setSteps] = useState<SandboxStepInput[]>([
    { kind: "navigate", target: "https://example.com" },
    { kind: "extract_dom", target: "main" },
  ]);
  const [label, setLabel] = useState("");
  const [domain, setDomain] = useState("");
  const [username, setUsername] = useState("");
  const [secret, setSecret] = useState("");
  const [source, setSource] = useState("os_vault");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let stop: (() => void) | null = null;
    void ipc.sandboxState().then((res) => { if (!gone && res) setSt(res); }).catch(() => undefined);
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<SandboxState>("sandbox-changed", (ev) => { if (!gone && ev.payload) setSt(ev.payload); }).then((u) => {
        if (gone) u(); else stop = u;
      }),
    );
    return () => { gone = true; stop?.(); };
  }, []);

  const active = st.sessions.find((s) => s.id === st.activeId) ?? st.sessions[st.sessions.length - 1] ?? null;

  const addStep = () => {
    if (!target.trim() || steps.length >= MAX_SANDBOX_STEPS) return;
    setSteps((cur) => [...cur, { kind, target: target.trim() }]);
    setTarget("");
  };

  const startSession = async () => {
    setErr(null);
    setNote(null);
    const v = validateSandboxForm(goal, url, steps);
    if (v) { setErr(v); return; }
    setBusy(true);
    try {
      if (inDesktop()) {
        const res = await ipc.sandboxStart(goal.trim(), url.trim(), steps);
        if (res) setSt(res);
      } else {
        const now = Math.floor(Date.now() / 1000);
        const hasAuth = steps.some((s) => s.kind === "auth_handoff");
        const sess = {
          id: `cua-${now}`,
          goal: goal.trim(),
          url: url.trim(),
          workspacePath: "cua-sandbox",
          status: hasAuth ? "paused_for_auth" : "completed",
          steps,
          nextIndex: hasAuth ? Math.max(0, steps.findIndex((s) => s.kind === "auth_handoff")) : steps.length,
          results: steps.slice(0, hasAuth ? steps.findIndex((s) => s.kind === "auth_handoff") : steps.length).map((s, i) => ({
            index: i,
            kind: s.kind,
            target: s.target,
            status: "done",
            detail: `Isolated sandbox step (${s.kind}) ready in desktop app.`,
            elapsedMs: 14,
          })),
          domPreview: "Isolated sandbox preview buffer (personal browser cookies untouched).",
          authDomain: hasAuth ? new URL(url.trim()).hostname : null,
          pausedReason: hasAuth ? "Paused at auth boundary — approve an OS vault handoff or complete sign-in." : null,
          updatedAt: now,
        };
        setSt((cur) => ({ ...cur, activeId: sess.id, sessions: [...cur.sessions, sess] }));
      }
      setGoal("");
    } catch (e) { setErr(String(e)); } finally { setBusy(false); }
  };

  const pauseSession = async () => {
    if (!active) return;
    setErr(null);
    if (inDesktop()) {
      try {
        const res = await ipc.sandboxPause(active.id);
        if (res) setSt(res);
      } catch (e) { setErr(String(e)); }
    } else {
      setSt((cur) => ({
        ...cur,
        sessions: cur.sessions.map((s) => (s.id === active.id ? { ...s, status: "paused_by_user", pausedReason: "Paused by user." } : s)),
      }));
    }
  };

  const resumeSession = async (handoffId?: string) => {
    if (!active) return;
    setErr(null);
    if (inDesktop()) {
      try {
        const res = await ipc.sandboxResume(active.id, handoffId ?? null);
        if (res) setSt(res);
      } catch (e) { setErr(String(e)); }
    } else {
      setSt((cur) => ({
        ...cur,
        sessions: cur.sessions.map((s) => (s.id === active.id ? { ...s, status: "completed", nextIndex: s.steps.length, authDomain: null, pausedReason: null } : s)),
      }));
    }
  };

  const abortSession = async () => {
    if (!active) return;
    setErr(null);
    if (inDesktop()) {
      try {
        const res = await ipc.sandboxAbort(active.id);
        if (res) setSt(res);
      } catch (e) { setErr(String(e)); }
    } else {
      setSt((cur) => ({
        ...cur,
        sessions: cur.sessions.map((s) => (s.id === active.id ? { ...s, status: "stopped", pausedReason: "Aborted by user." } : s)),
      }));
    }
  };

  const resetWorkspace = async () => {
    setErr(null);
    if (inDesktop()) {
      try {
        const res = await ipc.sandboxResetWorkspace();
        if (res) setSt(res);
      } catch (e) { setErr(String(e)); return; }
    } else {
      setSt((cur) => ({ ...cur, sessions: [], activeId: null }));
    }
    setNote("Cleared isolated sandbox workspace without touching your personal browser.");
  };

  const saveSecret = async () => {
    setErr(null);
    setNote(null);
    const v = validateVaultSecret(label, domain, secret);
    if (v) { setErr(v); return; }
    try {
      if (inDesktop()) {
        const res = await ipc.vaultSaveSecret(label.trim(), domain.trim(), username.trim(), secret, source);
        if (res) setSt(res);
      } else {
        const entry = {
          id: `cred-${Date.now()}`,
          label: label.trim(),
          domain: domain.trim().toLowerCase(),
          username: username.trim(),
          source,
          maskedPreview: maskSecretPreview(secret),
          updatedAt: Math.floor(Date.now() / 1000),
        };
        setSt((cur) => ({ ...cur, vault: [...cur.vault, entry] }));
      }
      setLabel(""); setDomain(""); setUsername(""); setSecret("");
      setNote("Saved to Zero-Exposure OS Vault. Secrets never enter prompts or logs.");
    } catch (e) { setErr(String(e)); }
  };

  const removeSecret = async (id: string) => {
    setErr(null);
    if (inDesktop()) {
      try {
        const res = await ipc.vaultDeleteSecret(id);
        if (res) setSt(res);
      } catch (e) { setErr(String(e)); }
    } else {
      setSt((cur) => ({ ...cur, vault: cur.vault.filter((v) => v.id !== id) }));
    }
  };

  return (
    <article className="card wide">
      <header>
        <Icon name="world" size={17} />
        <h3>Sandboxed Visual Browser (CUA) &amp; Vault Handoff</h3>
        <span className="card-meta">
          <span className={`tag tag-${active ? "live" : "partial"}`}>
            {active ? active.status : "Isolated sandbox"}
          </span>
        </span>
      </header>
      <p className="muted small" style={{ marginBottom: 8 }}>
        Opens public pages without your cookies, reads them and checks their text, step by step. Clicking, typing, scrolling and signing in are planned steps: they are listed but not carried out yet. Passwords stay in your OS keystore and are never shown to the model.
      </p>

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 8 }}>
        <input type="text" placeholder="Browser task goal (e.g. Inspect release notes)" aria-label="Sandbox CUA goal"
          value={goal} onChange={(e) => setGoal(e.target.value)} style={{ flex: "1 1 200px" }} />
        <input type="url" placeholder="https://example.com" aria-label="Sandbox target URL"
          value={url} onChange={(e) => setUrl(e.target.value)} style={{ flex: "1 1 180px" }} />
        <button type="button" className="primary" disabled={busy} onClick={() => void startSession()}>
          {busy ? "Running…" : "Launch Sandbox"}
        </button>
        <button type="button" className="ghost" onClick={() => void resetWorkspace()}>Reset Workspace</button>
      </div>

      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 8 }}>
        <select aria-label="Sandbox step kind" value={kind} onChange={(e) => setKind(e.target.value as SandboxStepKind)}>
          {(Object.keys(STEP_LABELS) as SandboxStepKind[]).map((k) => (
            <option key={k} value={k}>{STEP_LABELS[k]}</option>
          ))}
        </select>
        <input type="text" placeholder="Selector, URL or check target" aria-label="Sandbox step target"
          value={target} onChange={(e) => setTarget(e.target.value)} style={{ flex: "1 1 160px" }} />
        <button type="button" className="secondary" disabled={!target.trim() || steps.length >= MAX_SANDBOX_STEPS} onClick={addStep}>
          Add step ({steps.length}/{MAX_SANDBOX_STEPS})
        </button>
      </div>

      <ul className="list" style={{ marginBottom: 8 }}>
        {steps.map((s, i) => (
          <li key={`${s.kind}-${s.target}-${i}`} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
            <span><small>{i + 1}.</small> <b>{STEP_LABELS[s.kind]}</b> · <code>{s.target}</code></span>
            <button type="button" className="icon-btn" aria-label={`Remove sandbox step ${i + 1}`}
              onClick={() => setSteps((cur) => cur.filter((_, j) => j !== i))}><Icon name="x" size={12} /></button>
          </li>
        ))}
      </ul>

      {active && (
        <div className="memrev-note" style={{ marginBottom: 10 }}>
          <div style={{ display: "flex", gap: 8, alignItems: "center", justifyContent: "space-between", flexWrap: "wrap" }}>
            <span><b>{active.goal}</b> · {active.status} ({active.nextIndex}/{active.steps.length})</span>
            <div style={{ display: "flex", gap: 6 }}>
              {active.status === "running" && <button type="button" className="ghost" onClick={() => void pauseSession()}>Pause</button>}
              {(active.status === "paused_by_user" || active.status === "paused_for_auth") && (
                <button type="button" className="secondary" onClick={() => void resumeSession()}>Resume manually</button>
              )}
              {active.status !== "stopped" && active.status !== "completed" && (
                <button type="button" className="ghost danger" onClick={() => void abortSession()}>Abort</button>
              )}
            </div>
          </div>
          {active.pausedReason && <p className="small muted" style={{ marginTop: 4 }}>{active.pausedReason}</p>}
          {active.status === "paused_for_auth" && active.authDomain && (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 6 }}>
              {st.vault.filter((v) => active.authDomain === v.domain || active.authDomain?.endsWith(`.${v.domain}`)).map((v) => (
                <button key={v.id} type="button" className="secondary" onClick={() => void resumeSession(v.id)}>
                  Approve OS Vault Handoff: {v.label} ({v.maskedPreview})
                </button>
              ))}
            </div>
          )}
          {active.results.length > 0 && (
            <ul className="list" style={{ marginTop: 6 }}>
              {active.results.map((r) => (
                <li key={r.index}><small><b>{r.kind}</b> · {r.status} · {r.elapsedMs}ms — {r.detail}</small></li>
              ))}
            </ul>
          )}
        </div>
      )}

      <h4 className="section-h">Zero-Exposure Autofill &amp; 1Password Handoff Vault</h4>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 8 }}>
        <input type="text" placeholder="Label (e.g. GitHub)" aria-label="Vault entry label" value={label} onChange={(e) => setLabel(e.target.value)} style={{ flex: "1 1 110px" }} />
        <input type="text" placeholder="Domain (e.g. github.com)" aria-label="Vault domain" value={domain} onChange={(e) => setDomain(e.target.value)} style={{ flex: "1 1 120px" }} />
        <input type="text" placeholder="Username / handle" aria-label="Vault username" value={username} onChange={(e) => setUsername(e.target.value)} style={{ flex: "1 1 120px" }} />
        <select aria-label="Vault provider source" value={source} onChange={(e) => setSource(e.target.value)}>
          <option value="os_vault">OS Keychain / Vault</option>
          <option value="onepassword_cli">1Password CLI handoff</option>
          <option value="manual_handoff">Manual browser handoff</option>
        </select>
        <input type="password" placeholder="Secret / token (OS vault only)" aria-label="Vault secret value" value={secret} onChange={(e) => setSecret(e.target.value)} style={{ flex: "1 1 140px" }} />
        <button type="button" className="secondary" onClick={() => void saveSecret()}>Save to Vault</button>
      </div>
      {st.vault.length > 0 && (
        <ul className="list">
          {st.vault.map((v) => (
            <li key={v.id} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
              <small><b>{v.label}</b> · {v.domain} · {v.username || "handoff"} · <code>{v.maskedPreview}</code> ({v.source})</small>
              <button type="button" className="ghost danger" onClick={() => void removeSecret(v.id)}>Remove</button>
            </li>
          ))}
        </ul>
      )}
      {note && <p className="ok small" role="status">{note}</p>}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
