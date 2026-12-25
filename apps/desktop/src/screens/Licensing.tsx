/** Licence and account of this copy. */

import { useEffect, useState, type FormEvent } from "react";
import { Icon } from "../components/Icon";
import { inDesktop, ipc, type AccountProfile, type LicenseTier, type LicensingStatus } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { Card, Page } from "./parts";
import type { ScreenCtx } from "./Screens";

const DEFAULT_LICENSING: LicensingStatus = {
  installId: "Preview (Desktop app)",
  activeTier: "community",
  sourceLicense: "AGPL-3.0-only",
  state: "community",
  license: null,
  account: { organization: "", email: "" },
  seats: 1,
  features: [
    { id: "local-core", label: `${ai()} agent, Qwen3.5 2B & E5 semantic recall (local)`, unlocked: true },
    { id: "privacy-vault", label: "Encrypted SQLite memory & system credential vault storage", unlocked: true },
    { id: "multimodal-tools", label: "Voice, awareness, Ambient & Computer Control workflows", unlocked: true },
    { id: "commercial-rights", label: "Commercial deployment licence (non-AGPL exemption)", unlocked: false },
    { id: "team-seats", label: "Multi-seat team allocation & organization attribution", unlocked: false },
    { id: "enterprise-policy", label: "Enterprise policy & evaluation bundle export", unlocked: false },
  ],
  verifyError: null,
};

function tierLabel(tier: LicenseTier): string {
  switch (tier) {
    case "pro": return "Pro (Commercial)";
    case "team": return "Team";
    case "enterprise": return "Enterprise";
    default: return "Community (Individual)";
  }
}

export function LicensingScreen({ ctx }: { ctx: ScreenCtx }) {
  const desktop = inDesktop();
  const [status, setStatus] = useState<LicensingStatus>(DEFAULT_LICENSING);
  const [org, setOrg] = useState("");
  const [email, setEmail] = useState("");
  const [keyInput, setKeyInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [accountMsg, setAccountMsg] = useState<string | null>(null);
  const [accountErr, setAccountErr] = useState<string | null>(null);
  const [keyMsg, setKeyMsg] = useState<string | null>(null);
  const [keyErr, setKeyErr] = useState<string | null>(null);
  const [copiedMsg, setCopiedMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    void ipc.licensingStatus().then((s) => {
      if (!alive || !s) return;
      setStatus(s);
      setOrg(s.account.organization);
      setEmail(s.account.email);
    }).catch((err) => {
      if (alive) setKeyErr(err instanceof Error ? err.message : String(err));
    });
    return () => { alive = false; };
  }, [desktop]);

  const saveAccount = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setAccountErr(null);
    setAccountMsg(null);
    try {
      const cleanOrg = org.trim().replace(/\s+/g, " ");
      const cleanEmail = email.trim().replace(/\s+/g, " ");
      if (cleanEmail && (!cleanEmail.includes("@") || !cleanEmail.includes("."))) {
        throw new Error("Enter a valid contact email or leave it blank.");
      }
      const nextAccount: AccountProfile = { organization: cleanOrg, email: cleanEmail };
      if (!desktop) {
        setStatus((prev) => ({ ...prev, account: nextAccount }));
        setOrg(cleanOrg);
        setEmail(cleanEmail);
        setAccountMsg("Updated preview account");
        return;
      }
      const next = await ipc.licensingSaveAccount(nextAccount);
      if (next) {
        setStatus(next);
        setOrg(next.account.organization);
        setEmail(next.account.email);
        setAccountMsg("Saved locally");
      }
    } catch (err) {
      setAccountErr(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const activateKey = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setKeyErr(null);
    setKeyMsg(null);
    try {
      if (!desktop) {
        throw new Error("Offline Ed25519 licence verification runs in the Nexonic AI desktop app.");
      }
      const next = await ipc.licensingActivate(keyInput);
      if (next) {
        setStatus(next);
        setKeyInput("");
        setKeyMsg(`Activated ${tierLabel(next.activeTier)}`);
      }
    } catch (err) {
      setKeyErr(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const clearKey = async () => {
    setBusy(true);
    setKeyErr(null);
    setKeyMsg(null);
    try {
      if (!desktop) return;
      const next = await ipc.licensingClear();
      if (next) {
        setStatus(next);
        setKeyMsg("Removed commercial licence key");
      }
    } catch (err) {
      setKeyErr(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const copyDiagnostic = async () => {
    setCopiedMsg(null);
    try {
      const json = desktop
        ? (await ipc.licensingExportBundle()) ?? JSON.stringify(status, null, 2)
        : JSON.stringify(status, null, 2);
      await navigator.clipboard.writeText(json);
      setCopiedMsg("Copied JSON summary");
    } catch {
      setCopiedMsg("Clipboard unavailable");
    }
  };

  const parts: [string, string][] = [
    ["Nexonic AI", "AGPL-3.0-only · source on GitHub"],
    ["Qwen3.5 2B (on-device brain)", "Apache-2.0 · Alibaba Cloud Qwen team"],
    ["multilingual-E5-small (recall by meaning)", "MIT"],
    ["llama.cpp (runs the brains)", "MIT"],
    ["ring (Ed25519 offline licence verification)", "Apache-2.0 / ISC / OpenSSL"],
    ["Tauri, React", "MIT / Apache-2.0"],
  ];

  const stateBadge =
    status.state === "active"
      ? `${status.sourceLicense} · ${status.seats} seat${status.seats === 1 ? "" : "s"}`
      : status.state === "expired"
      ? "Expired · AGPL-3.0 fallback"
      : status.state === "invalid"
      ? "Unverified · AGPL-3.0 fallback"
      : `${status.sourceLicense} · Free`;

  return (
    <Page id="licensing">
      <div className="page-grid">
        <Card title="This copy" icon="info">
          <dl className="facts">
            <dt>Edition</dt>
            <dd>
              <span>{tierLabel(status.activeTier)}</span>{" "}
              <span className={`lic-badge ${status.state}`}>{stateBadge}</span>
            </dd>
            <dt>Version</dt><dd>{ctx.sys ? `v${ctx.sys.appVersion}` : "—"}</dd>
            <dt>Build</dt><dd>Preview · ad-hoc signed (not notarised yet)</dd>
            <dt>System</dt><dd>{ctx.sys ? `${ctx.sys.chip} · ${ctx.sys.osName} ${ctx.sys.osVersion}` : "—"}</dd>
            <dt>Install ID</dt><dd className="mono">{status.installId}</dd>
            {status.license && (
              <>
                <dt>Holder</dt><dd>{status.license.holder} ({status.license.keyId})</dd>
                <dt>Expires</dt>
                <dd>{status.license.expiresAt ? new Date(status.license.expiresAt * 1000).toLocaleDateString() : "Perpetual"}</dd>
              </>
            )}
          </dl>
          <div className="profile-actions">
            <button type="button" className="secondary" onClick={copyDiagnostic}>Copy diagnostic JSON</button>
            {copiedMsg && <span className="sug-note">{copiedMsg}</span>}
          </div>
        </Card>

        <Card title="Local account & organization" icon="user">
          <p className="muted small">No cloud account needed. Nexonic AI runs locally; organization metadata, memories and keys stay encrypted on this computer.</p>
          <form className="profile-form" onSubmit={saveAccount}>
            <label className="profile-field">
              Organization or workspace owner
              <input
                className="field"
                maxLength={80}
                value={org}
                onChange={(e) => setOrg(e.target.value)}
                placeholder="Individual or studio name (optional)"
              />
            </label>
            <label className="profile-field">
              Contact email (optional)
              <input
                className="field"
                maxLength={120}
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                placeholder="ops@studio.example"
              />
            </label>
            <div className="profile-actions">
              <button type="submit" className="primary-btn" disabled={busy}>Save account</button>
              {accountMsg && <span className="sug-note">{accountMsg}</span>}
            </div>
            {accountErr && <p className="skill-err">{accountErr}</p>}
          </form>
        </Card>

        <Card title="Commercial licence key" icon="shield">
          <p className="muted small">Paste an offline-signed <code>NX1</code> commercial or team key to enable non-AGPL rights, multi-seat metadata, or enterprise bundles. Zero phone-home.</p>
          <form className="profile-form" onSubmit={activateKey}>
            <textarea
              className="field skill-steps mono"
              value={keyInput}
              onChange={(e) => setKeyInput(e.target.value)}
              placeholder="NX1.<payload>.<ed25519-signature>"
            />
            <div className="profile-actions">
              <button type="submit" className="primary-btn" disabled={busy || !keyInput.trim()}>Activate key</button>
              {status.license && (
                <button type="button" className="secondary" disabled={busy} onClick={clearKey}>Remove key</button>
              )}
              {keyMsg && <span className="sug-note">{keyMsg}</span>}
            </div>
          </form>
          {status.verifyError && <p className="skill-err">{status.verifyError}</p>}
          {keyErr && <p className="skill-err">{keyErr}</p>}
        </Card>

        <Card title="Edition capabilities" icon="layers" wide>
          <ul className="lic-features">
            {status.features.map((f) => (
              <li key={f.id} className={f.unlocked ? "on" : ""}>
                <Icon name={f.unlocked ? "check" : "shield"} size={14} />
                <span>{f.label}</span>
                <small>{f.unlocked ? "Active" : "Commercial"}</small>
              </li>
            ))}
          </ul>
        </Card>

        <Card title="Licences" icon="shield" wide>
          <table className="plan-table"><tbody>{parts.map(([a, b]) => <tr key={a}><td><b>{a}</b></td><td className="muted">{b}</td></tr>)}</tbody></table>
          <p className="muted small">Made by Nexonic Technologies, Islamabad · nexonictechnologies.com · github.com/nexonic-technologies/Nexonic-AI</p>
        </Card>
      </div>
    </Page>
  );
}
