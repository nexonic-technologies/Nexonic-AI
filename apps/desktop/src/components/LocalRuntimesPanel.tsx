/** M73 Optional Localhost Runtimes: Ollama & LM Studio Discovery, Selection & Test. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type BrainStatus, type LocalRuntimeProbe } from "../lib/ipc";
import { DEFAULT_LOCAL_PROBES, DEFAULT_LOCAL_RUNTIMES, validateLocalRuntimeInput } from "../lib/localRuntimes";

export function LocalRuntimesPanel({
  status,
  onStatus,
}: {
  status: BrainStatus | null;
  onStatus: (b: BrainStatus) => void;
}) {
  const runtimes = status?.localRuntimes ?? DEFAULT_LOCAL_RUNTIMES;
  const [probes, setProbes] = useState<LocalRuntimeProbe[]>(DEFAULT_LOCAL_PROBES);
  const [urls, setUrls] = useState<Record<string, string>>({});
  const [models, setModels] = useState<Record<string, string>>({});
  const [notes, setNotes] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [scanning, setScanning] = useState(false);
  const [testing, setTesting] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const scan = async () => {
    setErr(null);
    setScanning(true);
    try {
      if (!inDesktop()) {
        setProbes(DEFAULT_LOCAL_PROBES.map((p) => ({
          ...p,
          error: "Run desktop app to scan 127.0.0.1 ports",
        })));
      } else {
        const res = await ipc.brainProbeLocalEngines();
        if (res) {
          setProbes(res);
          for (const p of res) {
            const first = p.models[0];
            if (p.online && first) {
              setModels((cur) => (cur[p.id] ? cur : { ...cur, [p.id]: first }));
            }
          }
        }
      }
    } catch (e) {
      setErr(String(e));
    } finally {
      setScanning(false);
    }
  };

  useEffect(() => {
    if (inDesktop()) void scan();
  }, []);

  const saveRuntime = async (id: string, activate: boolean) => {
    setErr(null);
    const cur = runtimes.find((r) => r.id === id);
    const baseUrl = (urls[id] ?? cur?.baseUrl ?? "").trim();
    const model = (models[id] ?? cur?.model ?? "").trim();
    const v = validateLocalRuntimeInput(baseUrl, model);
    if (v) {
      setErr(v);
      return;
    }
    if (!inDesktop()) {
      setNotes((n) => ({ ...n, [id]: { ok: true, text: `Preview config ready (${model} @ ${baseUrl})` } }));
      return;
    }
    try {
      const updated = await ipc.brainSetLocalRuntime(id, baseUrl, model, activate);
      if (updated) onStatus(updated);
      setNotes((n) => ({ ...n, [id]: { ok: true, text: activate ? `Activated ${model}` : `Saved ${model}` } }));
    } catch (e) {
      setErr(String(e));
    }
  };

  const testRuntime = async (id: string) => {
    setErr(null);
    setTesting(id);
    try {
      if (!inDesktop()) {
        setNotes((n) => ({ ...n, [id]: { ok: true, text: "Localhost probe & SSE chat require desktop app." } }));
      } else {
        const msg = await ipc.brainTestProvider(id);
        if (msg) setNotes((n) => ({ ...n, [id]: { ok: true, text: msg } }));
      }
    } catch (e) {
      setNotes((n) => ({ ...n, [id]: { ok: false, text: String(e) } }));
    } finally {
      setTesting(null);
    }
  };

  return (
    <div style={{ marginTop: 12 }}>
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, marginBottom: 6 }}>
        <h4 className="intel-h" style={{ margin: 0 }}>Optional · Ollama &amp; LM Studio (localhost)</h4>
        <button type="button" className="secondary" disabled={scanning} onClick={() => void scan()}>
          {scanning ? "Scanning…" : "Scan Localhost"}
        </button>
      </div>
      {err && <p className="chat-error" role="alert">{err}</p>}
      {runtimes.map((rt) => {
        const p = probes.find((x) => x.id === rt.id);
        const curUrl = urls[rt.id] ?? rt.baseUrl;
        const curModel = models[rt.id] ?? rt.model;
        const note = notes[rt.id];
        return (
          <div key={rt.id} className={`brain-card ${status?.active === rt.id ? "on" : ""}`}>
            <input
              type="radio"
              name="brain"
              aria-label={`Use ${rt.name}`}
              checked={status?.active === rt.id}
              disabled={!status || !curModel.trim()}
              onChange={() => void saveRuntime(rt.id, true)}
            />
            <div style={{ width: "100%" }}>
              <b>
                {rt.name}
                <span className={p?.online ? "free-tag" : "key-tag"}>
                  {p?.online ? `Online (${p.models.length} models)` : "Offline / optional"}
                </span>
              </b>
              <small>Runs 100% locally on loopback ({curUrl}). {p?.error ? p.error : "Select a pulled model or type one below."}</small>
              <div className="brain-row" style={{ marginTop: 6, flexWrap: "wrap" }}>
                <input
                  type="url"
                  className="field"
                  aria-label={`${rt.name} base URL`}
                  value={curUrl}
                  onChange={(e) => setUrls((u) => ({ ...u, [rt.id]: e.target.value }))}
                  placeholder={rt.baseUrl}
                  style={{ flex: "1 1 160px" }}
                />
                {p && p.models.length > 0 ? (
                  <select
                    aria-label={`${rt.name} discovered models`}
                    value={p.models.includes(curModel) ? curModel : ""}
                    onChange={(e) => setModels((m) => ({ ...m, [rt.id]: e.target.value }))}
                  >
                    <option value="">Choose model…</option>
                    {p.models.map((m) => (
                      <option key={m} value={m}>{m}</option>
                    ))}
                  </select>
                ) : null}
                <input
                  type="text"
                  className="field"
                  aria-label={`${rt.name} model id`}
                  value={curModel}
                  onChange={(e) => setModels((m) => ({ ...m, [rt.id]: e.target.value }))}
                  placeholder={rt.id === "ollama" ? "llama3.2:latest" : "qwen2.5-7b-instruct"}
                  style={{ flex: "1 1 150px" }}
                />
                <button type="button" className="secondary" onClick={() => void saveRuntime(rt.id, true)}>Save &amp; Use</button>
                <button type="button" className="ghost" disabled={testing === rt.id} onClick={() => void testRuntime(rt.id)}>
                  {testing === rt.id ? "Testing…" : "Test"}
                </button>
              </div>
              {note && <small className={note.ok ? "ok" : "warn"}>{note.text}</small>}
            </div>
          </div>
        );
      })}
    </div>
  );
}
