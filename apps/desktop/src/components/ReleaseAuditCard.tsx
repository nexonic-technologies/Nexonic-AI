/** Phase K Release Hardening & Signing Preflight Audit Card. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type ReleaseAudit } from "../lib/ipc";
import { Icon } from "./Icon";

export function ReleaseAuditCard() {
  const [audit, setAudit] = useState<ReleaseAudit | null>(null);

  useEffect(() => {
    if (!inDesktop()) return;
    let alive = true;
    void ipc.releaseAudit().then((res) => {
      if (alive && res) setAudit(res);
    }).catch(() => {});
    return () => { alive = false; };
  }, []);

  return (
    <article className="card wide">
      <header>
        <Icon name="shield" size={17} />
        <h3>Release Hardening &amp; Code-Signing Audit (Phase K)</h3>
        <span className="card-meta">
          <span className="tag tag-partial">{audit ? `${audit.platform} v${audit.version}` : "Audit preview"}</span>
        </span>
      </header>
      <p className="muted small" style={{ marginBottom: 8 }}>
        Verifies runtime encryption, owner-only ACLs, SSRF/KV guards, modal keyboard focus traps, and per-OS release signing certificates (never simulated).
      </p>
      {audit ? (
        <ul className="list">
          {audit.checks.map((c) => (
            <li key={c.id} style={{ display: "flex", justifyContent: "space-between", gap: 8, padding: "4px 0" }}>
              <span>
                <b>{c.label}</b> — <small className="muted">{c.detail}</small>
              </span>
              <span className={`tag tag-${c.passed ? "live" : "off"}`}>
                {c.passed ? "Pass" : "Cert needed"}
              </span>
            </li>
          ))}
        </ul>
      ) : (
        <p className="muted small">
          In web preview: modal focus-traps, Skip link, `:focus-visible`, and `XChaCha20-Poly1305` / NTFS ACL checks are active in code; OS signing checks require desktop env vars (`APPLE_SIGNING_IDENTITY`, `WINDOWS_CERTIFICATE`, `ANDROID_KEYSTORE_PATH`).
        </p>
      )}
    </article>
  );
}
