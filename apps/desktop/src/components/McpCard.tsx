/** M102: Settings › Connections — connect apps and accounts through MCP servers. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type McpServer } from "../lib/ipc";
import { MCP_APPS, MCP_TEMPLATES, parseMcpConfig, shortId } from "../lib/mcpImport";
import { ai } from "../lib/assistant";
import { Icon } from "./Icon";

export function McpCard() {
  const [list, setList] = useState<McpServer[]>([]);
  const [draft, setDraft] = useState<McpServer | null>(null);
  const [secret, setSecret] = useState("");
  const [paste, setPaste] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.mcpServers().then((l) => l && setList(l)).catch(() => undefined);
  }, []);

  const refresh = async (id: string) => {
    setBusy(id);
    setErr(null);
    try {
      const l = await ipc.mcpRefresh(id);
      if (l) setList(l);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(null);
    }
  };

  const signIn = async (id: string) => {
    setBusy(id);
    setErr(null);
    try {
      const l = await ipc.mcpSignIn(id);
      if (l) setList(l);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(null);
    }
  };

  const signOut = async (id: string) => {
    const l = await ipc.mcpSignOut(id).catch((e) => { setErr(String(e)); return null; });
    if (l) setList(l);
  };

  const save = async () => {
    if (!draft) return;
    setErr(null);
    const s: McpServer = { ...draft, id: draft.id || shortId(draft.name), args: draft.args.filter((a) => a !== "") };
    const oauth = s.transport === "http" && s.auth === "oauth";
    try {
      const l = await ipc.mcpSave(s, secret ? secret : undefined);
      if (l) setList(l);
      setDraft(null);
      setSecret("");
      // Sign-in connections open the browser; token ones connect straight away.
      const saved = l?.find((x) => x.id === s.id);
      if (oauth && !saved?.signedIn) await signIn(s.id);
      else await refresh(s.id);
    } catch (e) {
      setErr(String(e));
    }
  };

  /** One click: keep the address, then sign in in the browser. */
  const connect = async (s: McpServer) => {
    setErr(null);
    try {
      const l = await ipc.mcpSave(s);
      if (l) setList(l);
      await signIn(s.id);
    } catch (e) {
      setErr(String(e));
    }
  };

  const importPasted = async () => {
    if (paste === null) return;
    const { servers, problems } = parseMcpConfig(paste);
    setErr(problems.length ? problems.join(" ") : null);
    for (const { server, secret: sec } of servers) {
      try {
        const l = await ipc.mcpSave(server, sec);
        if (l) setList(l);
        await refresh(server.id);
      } catch (e) {
        setErr(String(e));
      }
    }
    if (servers.length) setPaste(null);
  };

  const toggle = async (s: McpServer) => {
    const l = await ipc.mcpSave({ ...s, enabled: !s.enabled }).catch((e) => { setErr(String(e)); return null; });
    if (l) setList(l);
    if (!s.enabled) await refresh(s.id);
  };

  const remove = async (s: McpServer) => {
    const l = await ipc.mcpRemove(s.id).catch((e) => { setErr(String(e)); return null; });
    if (l) setList(l);
  };

  const live = list.filter((s) => s.enabled && s.tools.length).length;

  return (
    <article className="card wide">
      <header>
        <Icon name="world" size={17} />
        <h3>Connections (apps &amp; accounts)</h3>
        <span className="card-meta">
          <span className={`tag tag-${live ? "live" : "off"}`}>{live ? `${live} connected` : "None yet"}</span>
        </span>
      </header>
      <p className="muted small" style={{ marginBottom: 8 }}>
        Pick an app and sign in with your own account in the browser, or add any other app that has an MCP server.
        {` ${ai()} `}can then use them when you ask. Tokens stay in your keychain. Reading (list, get, search) can run on its own; anything that sends, creates, changes or deletes asks you first.
      </p>

      <ul className="list">
        {list.map((s) => (
          <li key={s.id} style={{ padding: "8px 0", borderBottom: "1px solid var(--line)" }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <div>
                <b>{s.name || s.id}</b> <small className="muted">({s.id} · {s.transport === "http" ? "web" : "local"})</small>
                <div className="muted small">
                  {busy === s.id ? (s.auth === "oauth" && !s.signedIn ? "Finish signing in in your browser…" : "Connecting…") : s.status || "Not checked yet"}
                  {s.auth === "oauth" ? (s.signedIn ? " · signed in" : "") : s.hasSecret ? " · token saved" : ""}
                </div>
              </div>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                {s.tools.length > 0 && (
                  <button type="button" className="ghost" onClick={() => setOpen(open === s.id ? null : s.id)}>{open === s.id ? "Hide tools" : `${s.tools.length} tools`}</button>
                )}
                {s.transport === "http" && s.auth === "oauth" && (s.signedIn
                  ? <button type="button" className="ghost" onClick={() => void signOut(s.id)}>Sign out</button>
                  : <button type="button" className="primary-btn" disabled={busy === s.id} onClick={() => void signIn(s.id)}>Sign in</button>)}
                <button type="button" className="ghost" disabled={busy === s.id} onClick={() => void refresh(s.id)}>Reconnect</button>
                <button type="button" className="ghost" onClick={() => { setDraft(s); setSecret(""); }}>Edit</button>
                <button type="button" className="ghost danger" onClick={() => void remove(s)}>Remove</button>
                <button type="button" className={`pill ${s.enabled ? "on" : ""}`} role="switch" aria-checked={s.enabled}
                  aria-label={`${s.name} enabled`} onClick={() => void toggle(s)}>{s.enabled ? "On" : "Off"}</button>
              </div>
            </div>
            {open === s.id && (
              <ul className="muted small" style={{ margin: "6px 0 0", paddingLeft: 18 }}>
                {s.tools.map((t) => <li key={t.name}><code>{t.name}</code>{t.description ? ` — ${t.description.slice(0, 120)}` : ""}</li>)}
              </ul>
            )}
          </li>
        ))}
      </ul>

      {!draft && paste === null && (
        <div className="app-grid">
          {MCP_APPS.filter((a) => !list.some((s) => s.id === a.server.id)).map((a) => (
            <button key={a.server.id} type="button" className="chip-btn" disabled={!inDesktop() || busy !== null} onClick={() => void connect(a.server)}>
              <b>{a.server.name}</b><small className="muted">{a.note}</small>
            </button>
          ))}
        </div>
      )}
      {!draft && paste === null && (
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 8 }}>
          {MCP_TEMPLATES.map((t) => (
            <button key={t.label} type="button" className="secondary" title={t.note} onClick={() => { setDraft({ ...t.server }); setSecret(""); setErr(null); }}>
              + {t.label}
            </button>
          ))}
          <button type="button" className="ghost" onClick={() => { setPaste(""); setErr(null); }}>Paste a config…</button>
        </div>
      )}

      {paste !== null && (
        <div style={{ display: "grid", gap: 6, marginTop: 8 }}>
          <textarea className="field" rows={6} value={paste} onChange={(e) => setPaste(e.target.value)} aria-label="MCP config JSON"
            placeholder={'{"mcpServers": {"github": {"command": "npx", "args": ["-y", "…"], "env": {"GITHUB_TOKEN": "…"}}}}'} />
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="primary-btn" onClick={() => void importPasted()}>Add servers</button>
            <button type="button" className="ghost" onClick={() => setPaste(null)}>Cancel</button>
          </div>
        </div>
      )}

      {draft && (
        <div style={{ display: "grid", gap: 6, marginTop: 8 }}>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <input className="field" placeholder="Name (e.g. GitHub)" aria-label="Name" value={draft.name}
              onChange={(e) => setDraft({ ...draft, name: e.target.value, id: draft.id && draft.id !== shortId(draft.name) ? draft.id : shortId(e.target.value) })} style={{ flex: "1 1 160px" }} />
            <input className="field" placeholder="Short name for Nexo (e.g. github)" aria-label="Short name" value={draft.id}
              onChange={(e) => setDraft({ ...draft, id: e.target.value.toLowerCase() })} style={{ flex: "1 1 140px" }} />
            <select className="field" aria-label="Connection type" value={draft.transport} onChange={(e) => setDraft({ ...draft, transport: e.target.value as McpServer["transport"] })}>
              <option value="stdio">Command on this computer</option>
              <option value="http">Web address (https)</option>
            </select>
          </div>
          {draft.transport === "stdio" ? (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              <input className="field" placeholder="Command (e.g. npx, uvx, docker)" aria-label="Command" value={draft.command} onChange={(e) => setDraft({ ...draft, command: e.target.value })} style={{ flex: "0 1 160px" }} />
              <input className="field" placeholder="Arguments, separated by spaces" aria-label="Arguments" value={draft.args.join(" ")} onChange={(e) => setDraft({ ...draft, args: e.target.value.split(" ") })} style={{ flex: "1 1 260px" }} />
            </div>
          ) : (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              <input className="field" type="url" placeholder="https://…/mcp" aria-label="Server address" value={draft.url} onChange={(e) => setDraft({ ...draft, url: e.target.value })} style={{ flex: "1 1 280px" }} />
              <select className="field" aria-label="How to connect" value={draft.auth === "oauth" ? "oauth" : "token"} onChange={(e) => setDraft({ ...draft, auth: e.target.value })}>
                <option value="oauth">Sign in with my account</option>
                <option value="token">Paste a token</option>
              </select>
            </div>
          )}
          {draft.transport === "http" && draft.auth === "oauth" ? (
            <details>
              <summary className="muted small">Own app credentials (only if the service asks, e.g. Google)</summary>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 6 }}>
                <input className="field" placeholder="Client ID" aria-label="Client ID" value={draft.clientId} onChange={(e) => setDraft({ ...draft, clientId: e.target.value })} style={{ flex: "1 1 220px" }} />
                <input className="field" type="password" placeholder={draft.hasSecret ? "Client secret saved — type to replace" : "Client secret (if any, kept in your keychain)"} aria-label="Client secret"
                  value={secret} onChange={(e) => setSecret(e.target.value)} style={{ flex: "1 1 220px" }} />
              </div>
              <p className="muted small">Use a “Desktop app” OAuth client; Nexonic AI signs in through a one-time address on 127.0.0.1.</p>
            </details>
          ) : (
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <input className="field" placeholder={draft.transport === "stdio" ? "Token variable (e.g. GITHUB_TOKEN)" : "Header (Authorization)"} aria-label="Secret name"
              value={draft.secretName} onChange={(e) => setDraft({ ...draft, secretName: e.target.value })} style={{ flex: "0 1 220px" }} />
            <input className="field" type="password" placeholder={draft.hasSecret ? "Token saved — type to replace" : "Token (kept in your keychain)"} aria-label="Token"
              value={secret} onChange={(e) => setSecret(e.target.value)} style={{ flex: "1 1 220px" }} />
          </div>
          )}
          <div style={{ display: "flex", gap: 6 }}>
            <button type="button" className="primary-btn" onClick={() => void save()}>{draft.transport === "http" && draft.auth === "oauth" ? "Save & sign in" : "Save & connect"}</button>
            <button type="button" className="ghost" onClick={() => setDraft(null)}>Cancel</button>
          </div>
        </div>
      )}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </article>
  );
}
