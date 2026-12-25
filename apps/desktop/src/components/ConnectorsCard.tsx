/** M72 Opt-In App & Omnichannel Connectors Card (Zero-install offline default). */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type ConnectorConfig, type ConnectorsState } from "../lib/ipc";
import { countEnabledConnectors, maskSecretPreview, validateConnectorForm, WEB_DEFAULT_CONNECTORS } from "../lib/cuaAndConnectors";
import { Icon } from "./Icon";

export function ConnectorsCard() {
  const [st, setSt] = useState<ConnectorsState>(WEB_DEFAULT_CONNECTORS);
  const [editing, setEditing] = useState<string | null>(null);
  const [endpoint, setEndpoint] = useState("");
  const [accountHint, setAccountHint] = useState("");
  const [allowlistText, setAllowlistText] = useState("");
  const [readOnly, setReadOnly] = useState(true);
  const [token, setToken] = useState("");
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let stop: (() => void) | null = null;
    void ipc.connectorsState().then((res) => { if (!gone && res) setSt(res); }).catch(() => undefined);
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<ConnectorsState>("connectors-changed", (ev) => { if (!gone && ev.payload) setSt(ev.payload); }).then((u) => {
        if (gone) u(); else stop = u;
      }),
    );
    return () => { gone = true; stop?.(); };
  }, []);

  const openEditor = (c: ConnectorConfig) => {
    setErr(null);
    setEditing(c.id);
    setEndpoint(c.endpoint);
    setAccountHint(c.accountHint);
    setAllowlistText(c.allowlist.join(", "));
    setReadOnly(c.readOnlyDefault);
    setToken("");
  };

  const saveConfig = async (id: string) => {
    setErr(null);
    const v = validateConnectorForm(endpoint);
    if (v) { setErr(v); return; }
    const allowlist = allowlistText.split(",").map((s) => s.trim()).filter(Boolean);
    try {
      if (inDesktop()) {
        const next = await ipc.connectorsConfigure(id, endpoint.trim(), accountHint.trim(), allowlist, readOnly, token || undefined);
        if (next) setSt(next);
      } else {
        setSt((cur) => ({
          ...cur,
          connectors: cur.connectors.map((c) => c.id === id ? {
            ...c,
            endpoint: endpoint.trim(),
            accountHint: accountHint.trim(),
            allowlist,
            readOnlyDefault: readOnly,
            maskedToken: token.trim() ? maskSecretPreview(token) : c.maskedToken,
            connected: Boolean(token.trim() || c.maskedToken),
            enabled: Boolean(token.trim()) || c.enabled,
            statusNote: token.trim() ? "Connected (preview OS keystore mode)" : "Configuration saved",
          } : c),
        }));
      }
      setEditing(null);
      setToken("");
    } catch (e) { setErr(String(e)); }
  };

  const toggle = async (c: ConnectorConfig) => {
    setErr(null);
    const nextEnabled = !c.enabled;
    try {
      if (inDesktop()) {
        const next = await ipc.connectorsToggle(c.id, nextEnabled);
        if (next) setSt(next);
      } else {
        setSt((cur) => ({
          ...cur,
          connectors: cur.connectors.map((x) => x.id === c.id ? {
            ...x,
            enabled: nextEnabled,
            statusNote: nextEnabled ? "Opted-in and active" : "Paused by user (offline mode preserved)",
          } : x),
        }));
      }
    } catch (e) { setErr(String(e)); }
  };

  const testConnector = async (c: ConnectorConfig) => {
    setErr(null);
    try {
      if (inDesktop()) {
        const next = await ipc.connectorsTest(c.id);
        if (next) setSt(next);
      } else {
        setSt((cur) => ({
          ...cur,
          connectors: cur.connectors.map((x) => x.id === c.id ? {
            ...x,
            statusNote: x.maskedToken ? "Checked: https address and saved token. The service itself is not contacted yet" : "Add a token to complete keystore check",
          } : x),
        }));
      }
    } catch (e) { setErr(String(e)); }
  };

  const disconnect = async (c: ConnectorConfig) => {
    setErr(null);
    if (inDesktop()) {
      try {
        const next = await ipc.connectorsDisconnect(c.id);
        if (next) setSt(next);
      } catch (e) { setErr(String(e)); }
    } else {
      setSt((cur) => ({
        ...cur,
        connectors: cur.connectors.map((x) => x.id === c.id ? {
          ...x,
          enabled: false,
          connected: false,
          maskedToken: "",
          statusNote: "Disconnected and removed from OS keystore",
        } : x),
      }));
    }
  };

  const enabledCount = countEnabledConnectors(st.connectors);

  return (
    <article className="card wide">
      <header>
        <Icon name="world" size={17} />
        <h3>Opt-In Connectors (Email, Calendar, Team Chat, Code)</h3>
        <span className="card-meta">
          <span className={`tag tag-${enabledCount > 0 ? "live" : "off"}`}>
            {enabledCount > 0 ? `${enabledCount} opted in` : "Offline default"}
          </span>
        </span>
      </header>
      <p className="muted small" style={{ marginBottom: 8 }}>
        Every connector is <b>off by default</b> so Nexonic AI runs offline with zero external accounts. Opt in per service with HTTPS-only endpoints, read-only defaults, channel/repo allowlists, and OS keystore tokens. These cards keep your settings ready; to work with a service today, add it under <b>Connections (MCP)</b>.
      </p>
      <ul className="list">
        {st.connectors.map((c) => (
          <li key={c.id} style={{ padding: "8px 0", borderBottom: "1px solid var(--line)" }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <div>
                <b>{c.label}</b> <small className="muted">({c.category})</small>
                <div className="muted small">{c.statusNote}{c.maskedToken ? ` · ${c.maskedToken}` : ""}{c.allowlist.length > 0 ? ` · Allowlist: ${c.allowlist.join(", ")}` : ""}</div>
              </div>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <button type="button" className="ghost" onClick={() => openEditor(c)}>Configure</button>
                <button type="button" className="ghost" onClick={() => void testConnector(c)}>Test</button>
                {c.connected && <button type="button" className="ghost danger" onClick={() => void disconnect(c)}>Disconnect</button>}
                <button type="button" className={`pill ${c.enabled ? "on" : ""}`} role="switch" aria-checked={c.enabled}
                  aria-label={`${c.label} enabled`} onClick={() => void toggle(c)}>{c.enabled ? "On" : "Off"}</button>
              </div>
            </div>
            {editing === c.id && (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 8 }}>
                <input type="url" placeholder="https://..." aria-label={`${c.label} HTTPS endpoint`} value={endpoint} onChange={(e) => setEndpoint(e.target.value)} style={{ flex: "1 1 180px" }} />
                <input type="text" placeholder="Account / workspace hint" aria-label={`${c.label} account hint`} value={accountHint} onChange={(e) => setAccountHint(e.target.value)} style={{ flex: "1 1 130px" }} />
                <input type="text" placeholder="Allowlist (comma-separated channels/repos)" aria-label={`${c.label} allowlist`} value={allowlistText} onChange={(e) => setAllowlistText(e.target.value)} style={{ flex: "1 1 180px" }} />
                <input type="password" placeholder="Scoped token (saved in OS keystore)" aria-label={`${c.label} token`} value={token} onChange={(e) => setToken(e.target.value)} style={{ flex: "1 1 160px" }} />
                <label className="small" style={{ display: "flex", alignItems: "center", gap: 4 }}>
                  <input type="checkbox" checked={readOnly} onChange={(e) => setReadOnly(e.target.checked)} />
                  Read-only default
                </label>
                <button type="button" className="secondary" onClick={() => void saveConfig(c.id)}>Save</button>
                <button type="button" className="ghost" onClick={() => setEditing(null)}>Cancel</button>
              </div>
            )}
          </li>
        ))}
      </ul>
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
