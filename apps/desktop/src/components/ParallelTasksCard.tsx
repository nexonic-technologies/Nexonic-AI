/** M71 Bounded Parallel Task Workers under One Nexo. */

import { useEffect, useState } from "react";
import { inDesktop, ipc, type ParallelGoalRun, type ParallelStepInput, type ParallelWorkerKind } from "../lib/ipc";
import { createWebParallelRun, MAX_PARALLEL_WORKERS, validateParallelSteps } from "../lib/spacesAndParallel";
import { Icon } from "./Icon";
import { ai } from "../lib/assistant";

const KIND_LABELS: Record<ParallelWorkerKind, string> = {
  read_file: "Read file",
  list_folder: "List folder",
  fetch_web: "Fetch web URL",
};

const KIND_PLACEHOLDER: Record<ParallelWorkerKind, string> = {
  read_file: "~/Desktop/notes.md",
  list_folder: "~/Desktop",
  fetch_web: "https://example.com",
};

export function ParallelTasksCard({ onLogged }: { onLogged?: (text: string) => void }) {
  const [goal, setGoal] = useState("");
  const [kind, setKind] = useState<ParallelWorkerKind>("read_file");
  const [target, setTarget] = useState("");
  const [steps, setSteps] = useState<ParallelStepInput[]>([
    { kind: "list_folder", target: "~/Desktop" },
  ]);
  const [saveToSpace, setSaveToSpace] = useState(true);
  const [runs, setRuns] = useState<ParallelGoalRun[]>([]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.parallelList().then((list) => {
      if (list) setRuns(list);
    }).catch(() => undefined);
  }, []);

  const addStep = () => {
    const t = target.trim();
    if (!t || steps.length >= MAX_PARALLEL_WORKERS) return;
    setErr(null);
    setSteps((cur) => [...cur, { kind, target: t }]);
    setTarget("");
  };

  const run = async () => {
    setErr(null);
    const v = validateParallelSteps(goal, steps);
    if (v) { setErr(v); return; }
    setBusy(true);
    try {
      const res = inDesktop()
        ? await ipc.parallelRun(goal.trim(), steps, saveToSpace)
        : createWebParallelRun(goal, steps);
      if (res) {
        setRuns((cur) => [...cur, res].slice(-12));
        setGoal("");
        onLogged?.(`${ai()} ran ${res.tasks.length} read-only worker checks`);
      }
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  const latest = runs.length > 0 ? runs[runs.length - 1] : null;

  return (
    <article className="card wide">
      <header>
        <Icon name="activity" size={17} />
        <h3>Parallel {ai()} Tasks</h3>
        <span className="card-meta">
          <span className={`tag tag-${runs.length > 0 ? "live" : "partial"}`}>
            {steps.length}/{MAX_PARALLEL_WORKERS} read-only
          </span>
        </span>
      </header>
      <p className="muted small" style={{ marginBottom: 8 }}>
        Run up to {MAX_PARALLEL_WORKERS} concurrent read-only checks inside One {ai()} session. Workers inherit Emergency Stop &amp; Custom Rules and cannot edit files or shell out.
      </p>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 8 }}>
        <input type="text" placeholder="Goal to synthesize (e.g. Audit Desktop notes & release checklist)"
          aria-label="Parallel task goal" value={goal} onChange={(e) => setGoal(e.target.value)} style={{ flex: "1 1 260px" }} />
        <label className="small" style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <input type="checkbox" checked={saveToSpace} onChange={(e) => setSaveToSpace(e.target.checked)} />
          Save summary to active Project Space
        </label>
      </div>
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginBottom: 8 }}>
        <select aria-label="Worker check type" value={kind} onChange={(e) => setKind(e.target.value as ParallelWorkerKind)}>
          {(Object.keys(KIND_LABELS) as ParallelWorkerKind[]).map((k) => (
            <option key={k} value={k}>{KIND_LABELS[k]}</option>
          ))}
        </select>
        <input type="text" placeholder={KIND_PLACEHOLDER[kind]} aria-label="Worker target path or URL"
          value={target} onChange={(e) => setTarget(e.target.value)} style={{ flex: "1 1 200px" }} />
        <button type="button" className="secondary" disabled={!target.trim() || steps.length >= MAX_PARALLEL_WORKERS} onClick={addStep}>
          Add check
        </button>
        <button type="button" className="primary" disabled={busy} onClick={() => void run()}>
          {busy ? "Running…" : `Run ${steps.length} Parallel`}
        </button>
      </div>
      {steps.length > 0 && (
        <ul className="list" style={{ marginBottom: 8 }}>
          {steps.map((s, idx) => (
            <li key={`${s.kind}-${s.target}-${idx}`} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
              <span><b>{KIND_LABELS[s.kind]}</b> · <code>{s.target}</code></span>
              <button type="button" className="icon-btn" aria-label={`Remove step ${idx + 1}`}
                onClick={() => setSteps((cur) => cur.filter((_, j) => j !== idx))}><Icon name="x" size={12} /></button>
            </li>
          ))}
        </ul>
      )}
      {err && <p className="chat-error" role="alert">{err}</p>}
      {latest && (
        <div className="memrev-note" style={{ marginTop: 8 }}>
          <b>Unified {ai()} Output ({latest.status}):</b> {latest.consolidated}
          <ul className="list" style={{ marginTop: 6 }}>
            {latest.tasks.map((t) => (
              <li key={t.id}>
                <small><b>{t.kind}</b> ({t.target}) · {t.status} · {t.elapsedMs}ms — {t.summary}</small>
              </li>
            ))}
          </ul>
        </div>
      )}
    </article>
  );
}
