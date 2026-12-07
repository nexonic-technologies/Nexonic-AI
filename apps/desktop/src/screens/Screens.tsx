/** Every screen of the design coverage matrix as a page of its own.
 *  Real data only: where a feature is not built yet the page says so, and
 *  nothing pretends to work. */

import { Fragment, lazy, Suspense, useEffect, useMemo, useState, type FormEvent, type ReactNode } from "react";
import type { PresenceState } from "@nexonic/design-system";
import type { MotionLevel } from "@nexonic/design-system";
import { Icon, type IconName } from "../components/Icon";
import { describeStep } from "../components/ActionChip";
import { capabilityLabel, formatBytes, inDesktop, ipc, type AccentPalette, type AccessProfile, type AccountProfile, type AuthorityTier, type BackgroundSettings, type CustomRulesState, type FineTuneStatus, type HardeningStatus, type Learned, type LearnedSuggestion, type BrainStatus, type Capability, type LicenseTier, type LicensingStatus, type MascotPrefs, type MemorySummary, type MemoryView, type PermissionsView, type Personalization, type ProactiveState, type RuleTargetKind, type SkillsState, type SystemInfo, type TimelineCategory, type TriggerKind, type TriggersState, type VoiceStatus, type WakeStatus, type BriefingPrefs, type KnowledgePrefs, type PersonOrProject, type UndoEntry, type RemoteStatus, type RemoteClientInfo, type RemoteTaskView, type WorkflowPreset, type WorkflowReport, type WorkflowStep } from "../lib/ipc";
import { DEFAULT_MASCOT_PREFS, loadMascotPrefs, saveMascotPrefs } from "../lib/mascot";
import { TRIGGER_KIND_LABEL, TRIGGER_PLACEHOLDER, WEB_EMPTY_TRIGGERS, createWebTrigger, filterTimelineEvents, validateWebTriggerInput } from "../lib/activityView";
import type { Turn } from "../lib/conversation";
import { DEFAULT_VOICE_PREFS, type VoicePrefs } from "../lib/voice";
import { usePersisted } from "../lib/store";
import { describe as describeRoutine, type Repeat, type Routine } from "../lib/routines";
import { SCREENS, screenInfo, type Mode, type Screen } from "./meta";
import "./screens.css";
import { ai } from "../lib/assistant";

export { SCREENS, screenInfo, type Mode, type Screen };
type Agent = "Nexo";
const ParallelTasksCard = lazy(() => import("../components/ParallelTasksCard").then((m) => ({ default: m.ParallelTasksCard })));
const CuaSandboxCard = lazy(() => import("../components/CuaSandboxCard").then((m) => ({ default: m.CuaSandboxCard })));
const EmailAccountCard = lazy(() => import("../components/EmailAccountCard").then((m) => ({ default: m.EmailAccountCard })));
const McpCard = lazy(() => import("../components/McpCard").then((m) => ({ default: m.McpCard })));
const ConnectorsCard = lazy(() => import("../components/ConnectorsCard").then((m) => ({ default: m.ConnectorsCard })));
const ReleaseAuditCard = lazy(() => import("../components/ReleaseAuditCard").then((m) => ({ default: m.ReleaseAuditCard })));
const PerceptionLab = lazy(() => import("../components/PerceptionLab").then((m) => ({ default: m.PerceptionLab })));

export interface ScreenCtx {
  go: (s: Screen) => void;
  sys: SystemInfo | null;
  perms: PermissionsView | null;
  setPerms: (p: PermissionsView | null) => void;
  accessProfile: AccessProfile;
  applyProfile: (p: "read_write" | "read_only" | "off") => void;
  setCapability: (c: Capability, on: boolean) => void;
  brain: BrainStatus | null;
  brainName: string;
  memoryInfo: MemorySummary | null;
  memConsent: boolean | null;
  onConsent: (on: boolean) => void;
  turns: Turn[];
  voicePrefs: VoicePrefs;
  voiceStatus: VoiceStatus | null;
  live: boolean;
  goLive: () => void;
  setMode: (m: Mode) => void;
  modes: { id: Mode; label: string; icon: IconName; panels: string[] }[];
  talkTo: (agent: Agent, topic?: string) => void;
  context: (k: "look" | "selection" | "camera" | "search" | "website") => void;
  openFile: () => void;
  activity: ActivityItem[];
  theme: "dark" | "light";
  onTheme: () => void;
  motion: MotionLevel;
  onMotion: (m: MotionLevel) => void;
  profile: Personalization;
  onSaveProfile: (next: Personalization) => Promise<Personalization>;
  onResetProfile: () => Promise<Personalization>;
  coreState: PresenceState;
  // Pieces that live in App (rendered inline on their screen).
  focusPanel: ReactNode;
  voicePage: ReactNode;
  intelPage: ReactNode;
  memoryReview: ReactNode;
  aboutPage: ReactNode;
  routines: Routine[] | null;
  updateRoutines: (fn: (l: Routine[]) => Routine[]) => void;
  runRoutine: (r: Routine) => void;
  log: (icon: IconName, text: string) => void;
  beginAction?: () => (succeeded?: boolean) => void;
}

export interface ActivityItem {
  at: number;
  icon: IconName;
  text: string;
}

/* ---------------------------------------------------------------- shell */

function Page({ id, actions, children }: { id: Screen; actions?: ReactNode; children: ReactNode }) {
  const s = screenInfo(id);
  return (
    <section className="page" aria-label={s.title} data-screen={id}>
      <header className="page-head">
        <span className="page-icon"><Icon name={s.icon} size={22} /></span>
        <div>
          <h2>{s.title}</h2>
          <p>{s.sub}</p>
        </div>
        <div className="page-actions">{actions}</div>
      </header>
      <div className="page-body">{children}</div>
    </section>
  );
}

function Card({ title, icon, meta, wide, children, className }: { title: string; icon?: IconName; meta?: ReactNode; wide?: boolean; children: ReactNode; className?: string }) {
  return (
    <article className={`card ${wide ? "wide" : ""} ${className ?? ""}`}>
      <header>{icon && <Icon name={icon} size={17} />}<h3>{title}</h3>{meta && <span className="card-meta">{meta}</span>}</header>
      {children}
    </article>
  );
}

function Tag({ kind, children }: { kind: "live" | "partial" | "planned" | "off"; children: ReactNode }) {
  return <span className={`tag tag-${kind}`}>{children}</span>;
}

function Stat({ label, value, note }: { label: string; value: ReactNode; note?: string }) {
  return <div className="stat"><small>{label}</small><b>{value}</b>{note && <em>{note}</em>}</div>;
}

function Toggle({ on, disabled, onChange, label }: { on: boolean; disabled?: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button className={`pill ${on ? "on" : ""}`} role="switch" aria-checked={on} aria-label={label} disabled={disabled}
      onClick={() => onChange(!on)}>{on ? "On" : "Off"}</button>
  );
}

const ago = (secs: number) => {
  const d = Date.now() / 1000 - secs;
  if (d < 90) return "just now";
  if (d < 3600) return `${Math.round(d / 60)} min ago`;
  if (d < 86400) return `${Math.round(d / 3600)} h ago`;
  return `${Math.round(d / 86400)} d ago`;
};

function usePerm(ctx: ScreenCtx) {
  const granted = (c: Capability) => !!ctx.perms && !ctx.perms.stopped && ctx.perms.items.some((i) => i.capability === c && i.granted);
  const set = (c: Capability, on: boolean) => ctx.setCapability(c, on);
  return { granted, set };
}

function AccessProfileBar({ ctx }: { ctx: ScreenCtx }) {
  const stopped = Boolean(ctx.perms?.stopped);
  const mode = ctx.accessProfile;
  return (
    <div className="access-preset-card" role="region" aria-label="One-click access presets">
      <div className="access-preset-head">
        <div>
          <b>Quick Access Control</b>
          <small>One-click switch to grant Full Read &amp; Write of everything, Full Read-Only of everything, or turn all access off.</small>
        </div>
        <Tag kind={mode === "off" ? "off" : "live"}>
          {stopped ? "Stopped" : mode === "read_write" ? "Full Read & Write" : mode === "read_only" ? "Full Read-Only" : mode === "custom" ? "Custom" : "All Off"}
        </Tag>
      </div>
      <div className="access-preset-btns">
        <button
          type="button"
          className={`access-opt ${mode === "read_write" ? "on rw" : ""}`}
          disabled={stopped}
          aria-pressed={mode === "read_write"}
          onClick={() => ctx.applyProfile("read_write")}
        >
          <Icon name="spark" size={15} />
          <span>
            <b>Full Read &amp; Write Access</b>
            <small>Turn ON everything (camera, screen, mic, files, automation &amp; learning)</small>
          </span>
        </button>
        <button
          type="button"
          className={`access-opt ${mode === "read_only" ? "on ro" : ""}`}
          disabled={stopped}
          aria-pressed={mode === "read_only"}
          onClick={() => ctx.applyProfile("read_only")}
        >
          <Icon name="radar" size={15} />
          <span>
            <b>Full Read-Only Access</b>
            <small>Read everything (camera, screen, mic, files, apps) · keep writing/automation OFF</small>
          </span>
        </button>
        <button
          type="button"
          className={`access-opt ${mode === "off" ? "on off" : ""}`}
          aria-pressed={mode === "off"}
          onClick={() => ctx.applyProfile("off")}
        >
          <Icon name="stop" size={14} />
          <span>
            <b>Turn All Off</b>
            <small>Revoke all access &amp; permissions in one click</small>
          </span>
        </button>
      </div>
    </div>
  );
}

/** Every memory the user can see, for counts and lists (on the Mac; empty in the browser preview). */
function useAllMemories(limit = 500) {
  const [all, setAll] = useState<MemoryView[] | null>(null);
  useEffect(() => { void ipc.memoriesRecent(limit).then((m) => setAll(m ?? [])); }, [limit]);
  return all;
}

const PERSONA = {
  role: "Autonomous intelligence agent built around encrypted memory, reasoning, perception, planning, and computer control.",
  traits: ["Autonomous", "Calm", "Precise", "Context-Aware", "Private-First", "Adaptive"],
  speaks: "Clear, direct spoken sentences tailored to your settings; supports everyday English and Pakistani Urdu.",
  colour: "core",
};

function NexoEmblem({ size = 84 }: { size?: number }) {
  return (
    <div className="core-emblem" style={{ width: size, height: size }} aria-hidden="true">
      <span className="core-emblem-ring" />
      <span className="core-emblem-orbit" />
      <Icon name="spark" size={Math.round(size * 0.42)} />
    </div>
  );
}

/* ------------------------------------------------------------- screens */

function NexoScreen({ ctx }: { ctx: ScreenCtx }) {
  const all = useAllMemories();
  const own = (all ?? []).filter((m) => m.domain === "nexo");
  const shared = (all ?? []).filter((m) => m.domain === "collective");
  const said = ctx.turns.filter((t) => t.who === "Nexo" && t.text.trim());
  const engine = ctx.voicePrefs.engine;
  const voiceReady = !!ctx.voiceStatus?.[engine].available;
  return (
    <Page id="nexo" actions={<button className="primary-btn" onClick={() => ctx.talkTo("Nexo")}><Icon name="mic" size={14} />Talk to {ai()}</button>}>
      <div className={`agent-hero ${PERSONA.colour}`}>
        <div className="agent-face agent-face-core"><NexoEmblem size={148} /></div>
        <div className="agent-info">
          <h3>{ai().toUpperCase()}</h3>
          <p className="lead">{PERSONA.role}</p>
          <div className="chips">{PERSONA.traits.map((t) => <span key={t} className="chip-tag">{t}</span>)}</div>
          <p className="muted">{PERSONA.speaks}</p>
          <dl className="facts">
            <dt>Status</dt><dd>{ctx.coreState}</dd>
            <dt>Brain</dt><dd>{ctx.brain?.ready ? ctx.brainName : "No brain chosen yet"}</dd>
            <dt>Voice</dt><dd>{voiceReady ? (engine === "local" ? "On-device human voice" : engine === "openai" ? "OpenAI voice" : "ElevenLabs voice") : "Text only · set up voice in Voice Studio"}</dd>
          </dl>
        </div>
      </div>
      <div className="page-grid">
        <Card title={`${ai()}'s private memory`} icon="memory" meta={all === null ? "…" : `${own.length} notes`}>
          {own.length === 0
            ? <p className="muted">{inDesktop() ? `Nothing yet. ${ai()} keeps private notes of replies when "Remember conversations" is on.` : "Memories live in the desktop app."}</p>
            : <ul className="list">{own.slice(0, 6).map((m) => <li key={m.id}><span>{m.text}</span><small>{ago(m.createdAt)}</small></li>)}</ul>}
          <button className="link" onClick={() => ctx.go("memory")}>Open Memory Studio</button>
        </Card>
        <Card title="Shared memory" icon="layers" meta={all === null ? "…" : `${shared.length} notes`}>
          <p className="muted">What you share goes into collective encrypted memory, while {ai()}'s own replies stay separated under {ai()}'s private domain.</p>
        </Card>
        <Card title="In this session" icon="chat" meta={`${said.length} ${said.length === 1 ? "reply" : "replies"}`}>
          {said.length === 0
            ? <p className="muted">{ai()} hasn't replied yet this session.</p>
            : <blockquote>{said[said.length - 1]!.text}</blockquote>}
        </Card>
      </div>
    </Page>
  );
}

function HubScreen({ ctx }: { ctx: ScreenCtx }) {
  return (
    <Page id="hub">
      <h4 className="section-h">Workspaces</h4>
      <div className="tile-grid modes-grid">
        {ctx.modes.map((m) => (
          <button key={m.id} className="tile" onClick={() => { ctx.setMode(m.id); ctx.go("presence"); }}>
            <Icon name={m.icon} size={22} />
            <b>{m.label}</b>
            <small>{m.panels.map((p) => ({ focus: "Focus", collab: "Conversation", memory: "Memories", awareness: "Awareness" } as Record<string, string>)[p] ?? p).join(" · ")}</small>
          </button>
        ))}
      </div>
      <h4 className="section-h">Every screen</h4>
      <div className="tile-grid">
        {SCREENS.map((s) => (
          <button key={s.id} className="tile screen-tile" onClick={() => ctx.go(s.id)}>
            <span className="tile-n">{s.n}</span>
            <Icon name={s.icon} size={20} />
            <b>{s.title}</b>
            <small>{s.sub}</small>
          </button>
        ))}
      </div>
    </Page>
  );
}

function MemoryScreen({ ctx }: { ctx: ScreenCtx }) {
  const all = useAllMemories(2000);
  const count = (d: MemoryView["domain"]) => (all ?? []).filter((m) => m.domain === d).length;
  return (
    <Page id="memory" actions={
      <label className="inline-switch">Remember conversations
        <Toggle on={!!ctx.memConsent} disabled={ctx.memConsent === null} onChange={ctx.onConsent} label="Remember conversations" />
      </label>}>
      <div className="stats">
        <Stat label="Stored" value={ctx.memoryInfo?.userVisible ?? "—"} />
        <Stat label="Shared" value={all ? count("collective") : "—"} />
        <Stat label={`${ai()}`} value={all ? count("nexo") : "—"} />
        <Stat label="Storage" value={ctx.memoryInfo ? (ctx.memoryInfo.encrypted ? "Encrypted" : "Temporary") : "—"} note={ctx.memoryInfo?.persistent ? "SQLite, key in OS vault" : undefined} />
      </div>
      <div className="embed">{ctx.memoryReview}</div>
    </Page>
  );
}

function CollectiveScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted } = usePerm(ctx);
  const senses = (["Camera", "Microphone", "Screen", "FilesAndFolders", "WebsiteContext"] as Capability[]).filter(granted);
  const nodes: { name: string; icon: IconName; state: "live" | "partial" | "planned" | "off"; text: string }[] = [
    { name: "Reasoning", icon: "spark", state: ctx.brain?.ready ? "live" : "off", text: ctx.brain?.ready ? `Thinks with ${ctx.brainName}.` : "No brain chosen yet." },
    { name: "Perception", icon: "camera", state: senses.length ? "live" : "off", text: senses.length ? `Can use: ${senses.map((c) => capabilityLabel[c]).join(", ")} (only when you ask).` : "Every sense is off." },
    { name: "Memory", icon: "memory", state: ctx.memoryInfo?.encrypted ? "live" : "partial", text: `${ctx.memoryInfo?.userVisible ?? 0} notes, sealed encrypted on this device; recall by meaning.` },
    { name: "Planning", icon: "target", state: "partial", text: "Today's Focus and scheduled routines guide proactive check-ins when allowed." },
    { name: "Learning", icon: "evolution", state: granted("AutomaticMemoryLearning") || granted("AutomaticSkillAcquisition") ? "live" : "partial", text: "Notes lasting facts, proposes skills & styles, and folds older memories locally." },
    { name: "Action", icon: "play", state: granted("ComputerAutomation") ? "live" : "off", text: granted("ComputerAutomation") ? `Opens apps, websites, files and folders, types text, presses keys and clicks when asked; ${ai()} confirms every step first.` : `Computer automation is off. Turn it on in Computer Control to let ${ai()} act with your confirmation.` },
  ];
  const nodeTargets: Record<string, Screen> = {
    Reasoning: "intelligence",
    Perception: "awareness",
    Memory: "memory",
    Planning: "activity",
    Learning: "evolution",
    Action: "computer",
  };
  return (
    <Page id="collective">
      <div className="page-grid">
        <Card title={`How ${ai()} operates`} icon="spark" wide>
          <ol className="steps">
            <li><b>Unified autonomous reasoning.</b> Every message, context snapshot, and routine runs through {ai()} directly.</li>
            <li><b>Encrypted private &amp; shared memory.</b> Shared facts and {ai()}'s private working notes stay sealed cleanly on this device.</li>
            <li><b>Semantic recall &amp; skills.</b> {ai()} retrieves relevant context by meaning and follows any custom skills you approve.</li>
            <li><b>Confirmed desktop actions.</b> Computer Control workflows pause for your explicit confirmation on every step.</li>
          </ol>
          <div className="card-foot">
            <button type="button" className="secondary" onClick={() => ctx.go("intelligence")}>Configure Brain</button>
            <button type="button" className="secondary" onClick={() => ctx.go("privacy")}>Review Permissions</button>
          </div>
        </Card>
        {nodes.map((n) => (
          <Card key={n.name} title={n.name} icon={n.icon} meta={<Tag kind={n.state}>{n.state === "live" ? "Active" : n.state === "partial" ? "Partly" : n.state === "planned" ? "Planned" : "Off"}</Tag>}>
            <p className="muted">{n.text}</p>
            <div className="card-foot">
              <button type="button" className="secondary" onClick={() => ctx.go(nodeTargets[n.name] ?? "hub")}>Open {n.name}</button>
            </div>
          </Card>
        ))}
      </div>
    </Page>
  );
}

function LearnedCard({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const on = granted("AutomaticMemoryLearning");
  const [items, setItems] = useState<Learned[] | null>(null);
  const [sugs, setSugs] = useState<LearnedSuggestion[] | null>(null);
  const [sugNote, setSugNote] = useState("");
  useEffect(() => {
    const refresh = () => {
      void ipc.learnedList().then((l) => setItems(l ?? []));
      void ipc.learnedSuggestions().then((s) => setSugs(s ?? []));
    };
    refresh();
    if (!inDesktop()) return;
    let stop: (() => void) | null = null;
    let gone = false;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen("learned-changed", refresh).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, []);
  const forget = (id?: string) => void ipc.learnedForget(id).then((l) => {
    setItems(l ?? []);
    if (!id) setSugs([]);
    setSugNote("");
  }).then(() => ctx.log("evolution", id ? `Forgot one thing ${ai()} learned` : `Forgot everything ${ai()} learned`));
  const accept = (s: LearnedSuggestion) => {
    setSugNote("");
    void ipc.learnedAcceptSuggestion(s.id).then((rest) => {
      setSugs(rest ?? []);
      const done = s.kind === "routine" ? `Added routine "${s.title}" to Activity Center.` : `Applied "${s.detail}" in Personality Studio.`;
      setSugNote(done);
      ctx.log("evolution", done);
    });
  };
  const dismiss = (s: LearnedSuggestion) => {
    setSugNote("");
    void ipc.learnedDismissSuggestion(s.id).then((rest) => {
      setSugs(rest ?? []);
      ctx.log("evolution", `Dismissed suggestion: ${s.title}`);
    });
  };
  return (
    <>
      <Card title={`What ${ai()} learned about you`} icon="evolution" meta={<Tag kind={on ? "live" : "off"}>{on ? "Learning" : "Off"}</Tag>} wide>
        <label className="inline-switch">Learn from our conversations (on this device)
          <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("AutomaticMemoryLearning", v)} label="Learn from our conversations" />
        </label>
        <p className="muted small">Every few messages, the brain on this device notes lasting things you said about yourself: preferences, routines, goals, people and places. Nothing leaves your device for this. {ai()} uses what is listed here; delete anything you don't want {ai()} to know.</p>
        {items === null ? null : items.length === 0
          ? <p className="muted">{inDesktop() ? (on ? `Nothing yet. Talk with ${ai()} for a while.` : "Nothing learned. Turn learning on to start.") : "This list lives in the desktop app."}</p>
          : <>
              <ul className="list learned-list">{[...items].reverse().map((l) => (
                <li key={l.id}><span>{l.text}</span><small>{ago(l.at)}</small>
                  <button className="icon-btn" aria-label={`Forget: ${l.text}`} onClick={() => forget(l.id)}><Icon name="x" size={12} /></button></li>
              ))}</ul>
              <button className="link" onClick={() => forget()}>Forget everything {ai()} learned</button>
            </>}
      </Card>
      <Card title="Suggested routines & style" icon="target" meta={<Tag kind={sugs && sugs.length > 0 ? "live" : "off"}>{sugs ? `${sugs.length} pending` : "—"}</Tag>} wide>
        <p className="muted small">When the brain on this device notices a repeatable routine (M36) or a speaking-style preference (M35), it proposes it here. Nothing changes unless you accept it.</p>
        {sugs === null ? null : sugs.length === 0
          ? <p className="muted">{inDesktop() ? (on ? "No pending suggestions yet." : "Turn learning on above to spot habits and style preferences.") : "Suggestions appear here in the desktop app."}</p>
          : <ul className="list suggestion-list">{[...sugs].reverse().map((s) => (
              <li key={s.id}>
                <Tag kind="partial">{s.kind === "routine" ? "Routine" : "Style"}</Tag>
                <div className="sug-copy"><b>{s.title}</b><small>{s.detail}</small></div>
                <button className="primary-btn" onClick={() => accept(s)}>{s.kind === "routine" ? "Add routine" : "Apply style"}</button>
                <button className="icon-btn" aria-label={`Dismiss: ${s.title}`} onClick={() => dismiss(s)}><Icon name="x" size={12} /></button>
              </li>
            ))}</ul>}
        {sugNote && <p className="small sug-note" role="status">{sugNote}</p>}
      </Card>
    </>
  );
}

function SkillsCard({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const on = granted("AutomaticSkillAcquisition");
  const [skills, setSkills] = useState<SkillsState | null>(null);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const [triggers, setTriggers] = useState("");
  const [steps, setSteps] = useState("");
  const [note, setNote] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    let gone = false;
    const refresh = () => {
      void ipc.skillsState().then((s) => {
        if (!gone) setSkills(s ?? { active: [], pending: [] });
      });
    };
    refresh();
    if (!inDesktop()) return () => { gone = true; };
    const stops: (() => void)[] = [];
    void import("@tauri-apps/api/event").then(({ listen }) =>
      Promise.all([listen("skills-changed", refresh), listen("learned-changed", refresh)])
        .then((unsubs) => {
          if (gone) unsubs.forEach((u) => u());
          else stops.push(...unsubs);
        }),
    );
    return () => {
      gone = true;
      stops.forEach((u) => u());
    };
  }, []);

  const approve = (id: string, title: string) => {
    setNote("");
    setErr("");
    void ipc.skillsApprove(id).then((s) => {
      if (s) setSkills(s);
      const msg = `Approved skill "${title}".`;
      setNote(msg);
      ctx.log("evolution", msg);
    }).catch((e) => setErr(String(e)));
  };

  const dismiss = (id: string, title: string) => {
    setNote("");
    setErr("");
    void ipc.skillsDismiss(id).then((s) => {
      if (s) setSkills(s);
      ctx.log("evolution", `Dismissed skill proposal: ${title}`);
    }).catch((e) => setErr(String(e)));
  };

  const toggle = (id: string, enabled: boolean) => {
    setErr("");
    void ipc.skillsToggle(id, enabled).then((s) => {
      if (s) setSkills(s);
    }).catch((e) => setErr(String(e)));
  };

  const remove = (id: string, title: string) => {
    setNote("");
    setErr("");
    void ipc.skillsDelete(id).then((s) => {
      if (s) setSkills(s);
      ctx.log("evolution", `Removed skill: ${title}`);
    }).catch((e) => setErr(String(e)));
  };

  const submit = () => {
    setNote("");
    setErr("");
    if (!inDesktop()) {
      setErr("Custom skills save to your encrypted vault in the desktop app.");
      return;
    }
    void ipc.skillsCreate("Nexo", name, triggers, steps).then((s) => {
      if (s) setSkills(s);
      const msg = `Saved skill "${name.trim()}".`;
      setName("");
      setTriggers("");
      setSteps("");
      setAdding(false);
      setNote(msg);
      ctx.log("evolution", msg);
    }).catch((e) => setErr(String(e)));
  };

  const pending = skills?.pending ?? [];
  const active = skills?.active ?? [];

  return (
    <Card title="Acquired skills" icon="spark" meta={<Tag kind={on ? "live" : "off"}>{on ? `${active.length} active` : "Off"}</Tag>} wide>
      <label className="inline-switch">Suggest reusable skills automatically (on this device)
        <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("AutomaticSkillAcquisition", v)} label="Suggest reusable skills automatically" />
      </label>
      <p className="muted small">Every few messages, the brain on this device can propose a repeatable workflow or domain skill you taught {ai()}. Proposals wait here until you approve them, or you can teach a skill manually.</p>

      {pending.length > 0 && (
        <>
          <h4 className="section-h">Pending approval</h4>
          <ul className="list suggestion-list">
            {[...pending].reverse().map((p) => (
              <li key={p.id}>
                <Tag kind="partial">{ai()}</Tag>
                <div className="sug-copy">
                  <b>{p.name}</b>
                  <small>{p.steps}{p.triggers.length > 0 ? ` · triggers: ${p.triggers.join(", ")}` : " · general"}</small>
                </div>
                <button className="primary-btn" onClick={() => approve(p.id, p.name)}>Approve skill</button>
                <button className="icon-btn" aria-label={`Dismiss skill: ${p.name}`} onClick={() => dismiss(p.id, p.name)}><Icon name="x" size={12} /></button>
              </li>
            ))}
          </ul>
        </>
      )}

      <div className="skills-head">
        <h4 className="section-h">Active skills ({active.length})</h4>
        <button type="button" className="secondary" onClick={() => { setAdding((v) => !v); setErr(""); }}>
          <Icon name={adding ? "x" : "plus"} size={13} />{adding ? "Close form" : "Teach a skill"}
        </button>
      </div>

      {adding && (
        <form className="routine-form skill-form" onSubmit={(e) => { e.preventDefault(); submit(); }}>
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} maxLength={60}
            placeholder="Skill name (e.g. Rust PR Checklist)" aria-label="Skill name" />
          <input className="field" value={triggers} onChange={(e) => setTriggers(e.target.value)} maxLength={120}
            placeholder="Trigger keywords, comma-separated (leave blank for general)" aria-label="Trigger keywords" />
          <textarea className="field skill-steps" value={steps} onChange={(e) => setSteps(e.target.value)} maxLength={320}
            placeholder={`Concise steps ${ai()} should follow when this skill applies…`} aria-label="Skill steps" />
          <div className="row-actions">
            <button className="primary-btn" type="submit" disabled={name.trim().length < 3 || steps.trim().length < 10}>Save skill</button>
          </div>
        </form>
      )}

      {skills === null ? null : active.length === 0
        ? <p className="muted">{inDesktop() ? (on ? `No active skills yet. Talk with ${ai()} or click Teach a skill.` : "No active skills yet. Turn Skill acquisition on above or teach one manually.") : "Acquired skills live in your encrypted vault in the desktop app."}</p>
        : (
          <ul className="routine-list skill-list">
            {[...active].reverse().map((s) => (
              <li key={s.id} className={s.enabled ? undefined : "off"}>
                <Icon name="spark" size={15} />
                <div>
                  <b>{s.name}</b>
                  <small>{ai()} · {s.triggers.length > 0 ? `triggers: ${s.triggers.join(", ")}` : "general"} · {s.steps}</small>
                </div>
                <Tag kind={s.source === "learned" ? "live" : "partial"}>{s.source === "learned" ? "Learned" : "Custom"}</Tag>
                <Toggle on={s.enabled} onChange={(v) => toggle(s.id, v)} label={`${s.name} enabled`} />
                <button className="icon-btn" aria-label={`Delete skill: ${s.name}`} onClick={() => remove(s.id, s.name)}><Icon name="x" size={12} /></button>
              </li>
            ))}
          </ul>
        )}
      {err && <p className="small skill-err" role="alert">{err}</p>}
      {note && <p className="small sug-note" role="status">{note}</p>}
    </Card>
  );
}

function FineTuneCard({ ctx }: { ctx: ScreenCtx }) {
  const [st, setSt] = useState<FineTuneStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [showPreview, setShowPreview] = useState(false);
  const [showAttach, setShowAttach] = useState(false);
  const [loraInput, setLoraInput] = useState("");
  const [note, setNote] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    let gone = false;
    const refresh = () => {
      void ipc.finetuneStatus().then((s) => {
        if (!gone) setSt(s);
      });
    };
    refresh();
    if (!inDesktop()) return () => { gone = true; };
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen("finetune-changed", refresh).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, []);

  const buildDataset = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setNote("Dataset curation and GGUF tuning run locally inside the desktop app.");
      return;
    }
    setBusy(true);
    void ipc.finetuneBuildDataset().then((s) => {
      if (!s) return;
      setSt(s);
      setNote(`Prepared ${s.breakdown.total} training examples locally (excluded ${s.breakdown.skippedConfidential} confidential items).`);
      ctx.log("evolution", `Prepared ${s.breakdown.total} private fine-tuning examples`);
    }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };

  const runTraining = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setNote("Local fine-tuning runs on your device in the desktop app.");
      return;
    }
    setBusy(true);
    void ipc.finetuneRun().then((s) => {
      if (s) setSt(s);
      setNote("Local fine-tuning started cleanly on this device.");
      ctx.log("evolution", "Started local GGUF fine-tuning");
    }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };

  const attachAdapter = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setNote("Attaching a local GGUF LoRA adapter works in the desktop app.");
      return;
    }
    void ipc.finetuneAttachAdapter(loraInput).then((s) => {
      if (s) setSt(s);
      setLoraInput("");
      setShowAttach(false);
      setNote("Attached local GGUF LoRA adapter and queued brain reload.");
      ctx.log("evolution", "Attached local GGUF LoRA adapter");
    }).catch((e) => setErr(String(e)));
  };

  const clearFiles = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) return;
    void ipc.finetuneClear().then((s) => {
      if (s) setSt(s);
      setNote("Cleared curated datasets and fine-tuned overrides.");
    }).catch((e) => setErr(String(e)));
  };

  const bd = st?.breakdown;
  const total = bd?.total ?? 0;
  const running = st?.runState === "running";

  return (
    <Card title="Local fine-tuning" icon="memory" meta={<Tag kind={st?.adapterEnabled ? "live" : st?.trainerAvailable ? "partial" : "off"}>{st?.adapterEnabled ? "Adapted" : st?.trainerAvailable ? "Trainer ready" : inDesktop() ? "Dataset mode" : "Desktop app"}</Tag>} wide>
      <p className="muted small">Adapt the on-device Qwen3.5 brain privately to your Personality, learned facts, approved skills, and shared memories — strictly excluding private and confidential secrets.</p>
      <div className="stats">
        <Stat label="Curated samples" value={inDesktop() ? total : "—"} note={bd ? `${bd.styles} style · ${bd.facts} facts · ${bd.skills} skills · ${bd.memories} shared` : "Requires desktop vault"} />
        <Stat label="Trainer" value={st?.trainerAvailable ? "Ready" : "Optional"} note={st?.trainerAvailable ? "llama-finetune detected" : "Dataset JSONL / ChatML ready"} />
        <Stat label="Base model" value={st?.baseModelInstalled ? "Installed" : "—"} note={st?.baseModelInstalled ? "Qwen3.5 on this computer" : "Local GGUF in app"} />
        <Stat label="Adapted brain" value={st?.adapterEnabled ? "Active" : st?.adapterExists ? "Standby" : "Off"} note={st?.adapterExists ? `${st.activeModelLabel ?? "LoRA"} · ${formatBytes(st.adapterSizeBytes)}` : "No adapter loaded"} />
      </div>

      <div className="ft-actions">
        <button type="button" className="secondary" disabled={busy || running} onClick={buildDataset}>
          <Icon name="file" size={13} />Prepare dataset
        </button>
        <button type="button" className="primary-btn" disabled={busy || running || (inDesktop() && (!st?.trainerAvailable || !st?.baseModelInstalled || !st?.datasetReady || total < 4))} onClick={runTraining}>
          <Icon name="spark" size={13} />{running ? "Training…" : "Run fine-tuning"}
        </button>
        <button type="button" className="secondary" onClick={() => setShowAttach((v) => !v)}>
          <Icon name="plus" size={13} />{showAttach ? "Hide LoRA path" : "Attach LoRA"}
        </button>
        {st?.preview && st.preview.length > 0 && (
          <button type="button" className="link" onClick={() => setShowPreview((v) => !v)}>
            {showPreview ? "Hide preview" : `Preview samples (${st.preview.length})`}
          </button>
        )}
        {inDesktop() && (st?.datasetReady || st?.adapterExists) && (
          <button type="button" className="link" disabled={running} onClick={clearFiles}>Clear files</button>
        )}
      </div>

      {st?.adapterExists && (
        <label className="inline-switch">Use adapted model / LoRA for local replies
          <Toggle on={st.adapterEnabled} disabled={running} onChange={(v) => void ipc.finetuneSetActive(v).then((s) => s && setSt(s))} label="Use adapted model" />
        </label>
      )}

      {showAttach && (
        <form className="row-actions" onSubmit={(e) => { e.preventDefault(); attachAdapter(); }}>
          <input className="field" aria-label="LoRA GGUF path" placeholder="~/Documents/nexonic-lora.gguf" value={loraInput} onChange={(e) => setLoraInput(e.target.value)} />
          <button type="submit" className="secondary" disabled={!loraInput.trim()}>Load LoRA</button>
        </form>
      )}

      {showPreview && st?.preview && (
        <ul className="list">
          {st.preview.map((ex, i) => (
            <li key={`${i}-${ex.source}`}>
              <small>{ex.source}</small>
              <b>{ex.user}</b>
              <span className="muted small">{ex.assistant}</span>
            </li>
          ))}
        </ul>
      )}

      {st?.lastError && <p className="small skill-err" role="alert">{st.lastError}</p>}
      {st?.lastLogTail && <blockquote className="small">{st.lastLogTail}</blockquote>}
      {err && <p className="small skill-err" role="alert">{err}</p>}
      {note && <p className="small sug-note" role="status">{note}</p>}
      {st?.trainerNote && <p className="muted small">{st.trainerNote}</p>}
    </Card>
  );
}

function EvolutionScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted } = usePerm(ctx);
  const plan: [string, string, string][] = [
    ["M35", "Personality evolution", "Started: gentle style proposals from how you talk (approved above or edited in Personality Studio)."],
    ["M36", "Behavioural learning", "Started: notes lasting facts and proposes recurring routines for Activity Center. Next: unspoken pattern detection."],
    ["M37", "Skill acquisition", "Started: on-device skill proposals & manual skills applied quietly once approved. Next: multi-step tool skills."],
    ["M39", "Local fine-tuning", "Started: curated private dataset (ChatML & JSONL), local llama-finetune orchestration, and GGUF LoRA loading."],
  ];
  return (
    <Page id="evolution">
      <div className="page-grid">
        <LearnedCard ctx={ctx} />
        <SkillsCard ctx={ctx} />
        <FineTuneCard ctx={ctx} />
        <Card title="Learning today" icon="evolution" meta={<Tag kind="live">Active</Tag>} wide>
          <ul className="checks">
            <li><Icon name="check" size={14} />Remember what you ask {ai()} to ("remember that …"), always.</li>
            <li><Icon name="check" size={14} />Remember conversations when you turn it on ({ctx.memConsent ? "on" : "off now"}).</li>
            <li><Icon name="check" size={14} />Recall by meaning, not just matching words (on this computer).</li>
            <li><Icon name="check" size={14} />Fold old notes into a few short ones once an area passes 60 notes (local brain only).</li>
            <li><Icon name="check" size={14} />Note lasting things about you and propose routines or style tweaks when learning is on ({granted("AutomaticMemoryLearning") ? "on" : "off now"}).</li>
            <li><Icon name="check" size={14} />Propose reusable workflow skills locally when Skill acquisition is on ({granted("AutomaticSkillAcquisition") ? "on" : "off now"}), and apply approved skills automatically.</li>
            <li><Icon name="check" size={14} />Curate non-confidential training datasets and apply local GGUF / LoRA fine-tuning privately on this computer.</li>
          </ul>
        </Card>
        <Card title="Phase E evolution status" icon="target" meta={<Tag kind="live">Active</Tag>} wide>
          <table className="plan-table"><tbody>
            {plan.map(([m, t, d]) => <tr key={m}><td className="mono">{m}</td><td><b>{t}</b></td><td className="muted">{d}</td></tr>)}
          </tbody></table>
        </Card>
      </div>
    </Page>
  );
}

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

function RoutineForm({ onAdd }: { onAdd: (r: Routine) => void }) {
  const now = new Date();
  const [kind, setKind] = useState<Routine["kind"]>("remind");
  const [text, setText] = useState("");
  const [time, setTime] = useState(() => { const d = new Date(Date.now() + 10 * 60_000); return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`; });
  const [repeat, setRepeat] = useState<Repeat>("once");
  const [date, setDate] = useState(() => `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`);
  const [weekday, setWeekday] = useState(now.getDay());
  const [requireApproval, setRequireApproval] = useState(false);
  const add = () => {
    const t = text.trim();
    if (!t || !/^\d{2}:\d{2}$/.test(time)) return;
    onAdd({ id: `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`, kind, text: t, time, repeat, date: repeat === "once" ? date : undefined, weekday: repeat === "weekly" ? weekday : undefined, enabled: true, ...(kind === "ask" && requireApproval ? { requireApproval: true } : {}) });
    setText("");
  };
  return (
    <form className="routine-form" onSubmit={(e) => { e.preventDefault(); add(); }}>
      <div className="seg" role="radiogroup" aria-label="Kind">
        <button type="button" role="radio" aria-checked={kind === "remind"} className={kind === "remind" ? "on" : ""} onClick={() => setKind("remind")}>Remind me</button>
        <button type="button" role="radio" aria-checked={kind === "ask"} className={kind === "ask" ? "on" : ""} onClick={() => setKind("ask")}>Ask {ai()}</button>
      </div>
      <input className="field" value={text} onChange={(e) => setText(e.target.value)} maxLength={300}
        placeholder={kind === "remind" ? "e.g. Drink water and stretch" : "e.g. Plan my day from Today's Focus"} aria-label={kind === "remind" ? "Reminder" : `Message to ${ai()}`} />
      <div className="routine-when">
        <input className="field" type="time" value={time} onChange={(e) => setTime(e.target.value)} aria-label="Time" />
        <select className="field" value={repeat} onChange={(e) => setRepeat(e.target.value as Repeat)} aria-label="Repeat">
          <option value="once">Once</option><option value="daily">Every day</option><option value="weekdays">Weekdays</option><option value="weekly">Every week</option>
        </select>
        {repeat === "once" && <input className="field" type="date" value={date} onChange={(e) => setDate(e.target.value)} aria-label="Day" />}
        {repeat === "weekly" && <select className="field" value={weekday} onChange={(e) => setWeekday(Number(e.target.value))} aria-label="Weekday">
          {WEEKDAYS.map((d, i) => <option key={d} value={i}>{d}</option>)}</select>}
        <button className="primary-btn" type="submit" disabled={!text.trim()}><Icon name="plus" size={13} />Add</button>
      </div>
      {kind === "ask" && (
        <label className="routine-approve">
          <input type="checkbox" checked={requireApproval} onChange={(e) => setRequireApproval(e.target.checked)} />
          <span>Ask my approval before running</span>
        </label>
      )}
    </form>
  );
}

function ProactiveCard({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const on = granted("BackgroundReasoning");
  const voiceOn = granted("ProactiveVoice");
  const [state, setState] = useState<ProactiveState | null>(null);
  const [checking, setChecking] = useState(false);
  const [note, setNote] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    let gone = false;
    const refresh = () => {
      void ipc.proactiveList().then((s) => {
        if (!gone) setState(s ?? { items: [] });
      });
    };
    refresh();
    if (!inDesktop()) return () => { gone = true; };
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen("proactive-changed", refresh).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, []);

  const checkNow = () => {
    setNote("");
    setErr("");
    if (!inDesktop()) {
      setNote("Proactive check-ins run privately on your device in the desktop app.");
      return;
    }
    if (!on) {
      setErr(`Turn on Background reasoning above first so ${ai()} can check in.`);
      return;
    }
    setChecking(true);
    void ipc.proactiveCheck().then((res) => {
      if (!res) return;
      setState(res.state);
      if (res.status === "added" && res.advice) {
        const msg = `${res.advice.agent} shared a note: ${res.advice.title}`;
        setNote(msg);
        ctx.log("spark", msg);
      } else if (res.status === "none") {
        setNote("Checked in — nothing urgent needs interrupting right now.");
      } else if (res.status === "no_context") {
        setNote("Add a Today's Focus task, a routine, or turn on learning first.");
      } else if (res.status === "no_brain") {
        setNote("The on-device brain is busy or not downloaded yet.");
      }
    }).catch((e) => setErr(String(e))).finally(() => setChecking(false));
  };

  const dismiss = (id: string, title: string) => {
    setErr("");
    void ipc.proactiveDismiss(id).then((s) => {
      if (s) setState(s);
      ctx.log("spark", `Dismissed proactive note: ${title}`);
    }).catch((e) => setErr(String(e)));
  };

  const clearAll = () => {
    setErr("");
    void ipc.proactiveClear().then((s) => {
      if (s) setState(s);
    }).catch((e) => setErr(String(e)));
  };

  const items = state?.items ?? [];

  return (
    <Card title="Proactive advice" icon="spark" meta={<Tag kind={on ? "live" : "off"}>{on ? `${items.length} notes` : "Off"}</Tag>} wide>
      <div className="proactive-bar">
        <label className="inline-switch">Proactive check-ins (Background reasoning · on this device)
          <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("BackgroundReasoning", v)} label="Proactive check-ins" />
        </label>
        <button type="button" className="secondary" disabled={checking} onClick={checkNow}>
          <Icon name="refresh" size={13} />{checking ? "Checking…" : "Check in now"}
        </button>
      </div>
      {state === null ? null : items.length === 0
        ? <p className="muted">{inDesktop() ? (on ? `No proactive notes yet. ${ai()} checks in quietly on this device every 30 minutes when Focus items or routines exist.` : "Turn on Background reasoning above to receive occasional helpful nudges about Today's Focus and routines.") : "Proactive check-ins and background notes run on this device in the desktop app."}</p>
        : (
          <>
            <ul className="list suggestion-list">
              {[...items].reverse().map((a) => (
                <li key={a.id}>
                  <Tag kind="partial">{ai()}</Tag>
                  <div className="sug-copy">
                    <b>{a.title}</b>
                    <small>{a.body}</small>
                    <small>{a.kind === "focus" ? "Focus" : a.kind === "routine" ? "Routine" : "Check-in"} · {ago(a.createdAt)}</small>
                  </div>
                  <button className="primary-btn" onClick={() => {
                    void ipc.proactiveMarkSeen(a.id);
                    ctx.talkTo("Nexo", `"${a.title}"`);
                  }}>Ask {ai()}</button>
                  <button className="icon-btn" aria-label={`Dismiss: ${a.title}`} onClick={() => dismiss(a.id, a.title)}><Icon name="x" size={12} /></button>
                </li>
              ))}
            </ul>
            <button type="button" className="link" onClick={clearAll}>Clear proactive notes</button>
          </>
        )}
      {err && <p className="small proactive-err" role="alert">{err}</p>}
      {note && <p className="small sug-note" role="status">{note}</p>}
      <p className="muted small">Runs locally at most once per 30 minutes using Today&apos;s Focus, active routines, and learned notes — nothing leaves your device for background checks.{voiceOn ? " Proactive voice is on, so new notes can also be read aloud." : " Proactive voice is off, so notes stay visual until you open them."}</p>
    </Card>
  );
}

function EventTriggersCard({
  ctx,
  ts,
  setTs,
}: {
  ctx: ScreenCtx;
  ts: TriggersState;
  setTs: React.Dispatch<React.SetStateAction<TriggersState>>;
}) {
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState<TriggerKind>("folder_watch");
  const [target, setTarget] = useState("");
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  const add = (e: FormEvent) => {
    e.preventDefault();
    setErr("");
    if (!inDesktop()) {
      const msg = validateWebTriggerInput(kind, title, target);
      if (msg) { setErr(msg); return; }
      const item = createWebTrigger(title, kind, target, prompt);
      setTs((cur) => ({
        ...cur,
        triggers: [...cur.triggers, item],
        timeline: [
          ...cur.timeline,
          { id: `ev-${Date.now()}`, at: Math.floor(Date.now() / 1000), category: "trigger", title: `Trigger added: ${item.title}`, detail: `${TRIGGER_KIND_LABEL[kind]} watching ${item.target}`, status: "waiting", trace: `Preview watcher (${kind})` },
        ],
      }));
      setTitle(""); setTarget(""); setPrompt("");
      ctx.log("activity", `Added event trigger: ${item.title}`);
      return;
    }
    setBusy(true);
    void ipc.triggersAdd(title, kind, target, prompt)
      .then((res) => { if (res) setTs(res); setTitle(""); setTarget(""); setPrompt(""); ctx.log("activity", `Added event trigger: ${title.trim()}`); })
      .catch((ex) => setErr(String(ex)))
      .finally(() => setBusy(false));
  };

  const pauseAll = () => {
    const next = !ts.watcherPaused;
    if (!inDesktop()) { setTs((cur) => ({ ...cur, watcherPaused: next })); return; }
    void ipc.triggersPause("__all__", next).then((res) => { if (res) setTs(res); });
  };

  const runNow = () => {
    setErr("");
    if (!inDesktop()) {
      setTs((cur) => ({
        ...cur,
        timeline: [
          ...cur.timeline,
          { id: `ev-${Date.now()}`, at: Math.floor(Date.now() / 1000), category: "trigger", title: "Preview watcher check", detail: `${cur.triggers.filter((t) => t.enabled && !t.paused).length} active trigger(s) checked (full OS watch runs in desktop tray).`, status: "done" },
        ],
      }));
      return;
    }
    setBusy(true);
    void ipc.triggersRunNow().then((res) => { if (res) setTs(res); }).catch((ex) => setErr(String(ex))).finally(() => setBusy(false));
  };

  return (
    <Card
      title="Event triggers & background watcher (M70)"
      icon="radar"
      meta={<Tag kind={ts.stopped || ts.watcherPaused ? "off" : "live"}>{ts.stopped ? "Emergency stop" : ts.watcherPaused ? "Paused" : `${ts.triggers.filter((t) => t.enabled && !t.paused).length} watching`}</Tag>}
      wide
    >
      <div className="proactive-bar" style={{ marginBottom: 8 }}>
        <p className="muted small" style={{ margin: 0 }}>Watch folders inside your home directory, public web page changes, or deadlines cleanly in strictly read-only mode (obeys M68 Custom Rules &amp; Emergency Stop).</p>
        <div className="ft-actions" style={{ marginTop: 0 }}>
          <button type="button" className="secondary" onClick={pauseAll}>{ts.watcherPaused ? "Resume all" : "Pause all"}</button>
          <button type="button" className="primary-btn" disabled={busy || ts.stopped} onClick={runNow}>{busy ? "Checking…" : "Check now"}</button>
        </div>
      </div>

      <form className="wf-add-row" onSubmit={add} style={{ marginBottom: 10 }}>
        <select className="field" aria-label="Trigger kind" value={kind} onChange={(e) => setKind(e.target.value as TriggerKind)}>
          <option value="folder_watch">Folder change</option>
          <option value="web_diff">Web page diff</option>
          <option value="countdown">Countdown timer</option>
        </select>
        <input className="field" aria-label="Trigger title" placeholder="Title (e.g. Watch Downloads)" value={title} onChange={(e) => setTitle(e.target.value)} />
        <input className="field" aria-label="Trigger target" placeholder={TRIGGER_PLACEHOLDER[kind]} value={target} onChange={(e) => setTarget(e.target.value)} />
        <button type="submit" className="secondary" disabled={busy || !title.trim() || !target.trim()}><Icon name="plus" size={13} />Add</button>
      </form>
      <input className="field" aria-label="Optional action note" placeholder="Optional note/prompt when triggered (e.g. Summarize new PDFs)" value={prompt} onChange={(e) => setPrompt(e.target.value)} style={{ marginBottom: 8 }} />
      {err && <p className="small proactive-err" role="alert">{err}</p>}

      {ts.triggers.length === 0 ? (
        <p className="muted">No event triggers yet. Add a home folder, public webpage, or countdown above to run persistent read-only watches.</p>
      ) : (
        <ul className="list trigger-list">
          {ts.triggers.map((t) => (
            <li key={t.id}>
              <Tag kind={t.enabled && !t.paused ? "live" : "off"}>{TRIGGER_KIND_LABEL[t.kind]}</Tag>
              <div className="sug-copy">
                <b>{t.title}</b>
                <small>{t.target} · fired {t.fireCount}x{t.paused ? " · paused" : ""}</small>
              </div>
              <button
                type="button"
                className="secondary"
                onClick={() => inDesktop() ? void ipc.triggersPause(t.id, !t.paused).then((r) => r && setTs(r)) : setTs((c) => ({ ...c, triggers: c.triggers.map((x) => x.id === t.id ? { ...x, paused: !x.paused } : x) }))}
              >
                {t.paused ? "Resume" : "Pause"}
              </button>
              <Toggle
                on={t.enabled}
                onChange={(v) => inDesktop() ? void ipc.triggersToggle(t.id, v).then((r) => r && setTs(r)) : setTs((c) => ({ ...c, triggers: c.triggers.map((x) => x.id === t.id ? { ...x, enabled: v } : x) }))}
                label={`Enable trigger ${t.title}`}
              />
              <button
                type="button"
                className="icon-btn"
                aria-label={`Delete trigger ${t.title}`}
                onClick={() => inDesktop() ? void ipc.triggersDelete(t.id).then((r) => r && setTs(r)) : setTs((c) => ({ ...c, triggers: c.triggers.filter((x) => x.id !== t.id) }))}
              >
                <Icon name="x" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function LiveActivityTimelineCard({
  ctx,
  ts,
  setTs,
}: {
  ctx: ScreenCtx;
  ts: TriggersState;
  setTs: React.Dispatch<React.SetStateAction<TriggersState>>;
}) {
  const [filter, setFilter] = useState<"all" | TimelineCategory>("all");
  const [openTrace, setOpenTrace] = useState<string | null>(null);
  const rows = useMemo(() => filterTimelineEvents(ts.timeline, filter), [ts.timeline, filter]);

  const clearPersistent = () => {
    if (!inDesktop()) { setTs((cur) => ({ ...cur, timeline: [] })); return; }
    void ipc.activityTimelineClear().then((res) => { if (res) setTs(res); });
  };

  return (
    <Card
      title="Live Activity View timeline (M70)"
      icon="activity"
      meta={<Tag kind={rows.length > 0 ? "live" : "off"}>{rows.length} persistent</Tag>}
      wide
    >
      <div className="proactive-bar" style={{ marginBottom: 8 }}>
        <div className="filter-pills" role="tablist" aria-label="Timeline filters" style={{ marginBottom: 0 }}>
          {(["all", "trigger", "sensor", "tool", "routine", "rule"] as const).map((f) => (
            <button key={f} type="button" role="tab" aria-selected={filter === f} className={`filter-pill ${filter === f ? "on" : ""}`} onClick={() => setFilter(f)}>
              {f === "all" ? "All events" : `${f}s`}
            </button>
          ))}
        </div>
        {ts.timeline.length > 0 && <button type="button" className="link" onClick={clearPersistent}>Clear timeline</button>}
      </div>

      {rows.length === 0 ? (
        <p className="muted">Persistent trigger alerts, tool executions, routines, and rule blocks appear here across sessions. Also check &ldquo;This session&rdquo; below for live UI actions ({ctx.activity.length}).</p>
      ) : (
        <ul className="list" style={{ marginTop: 6 }}>
          {rows.slice(0, 25).map((ev) => (
            <li key={ev.id} className="trace-item">
              <div className="trace-top">
                <Tag kind={ev.status === "blocked" || ev.status === "paused" ? "off" : "live"}>{ev.status}</Tag>
                <b>{ev.title}</b>
                <small>{ev.category} · {new Date(ev.at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small>
                {ev.trace && (
                  <button type="button" className="link" onClick={() => setOpenTrace((cur) => cur === ev.id ? null : ev.id)}>
                    {openTrace === ev.id ? "Hide trace" : "Inspect trace"}
                  </button>
                )}
              </div>
              {ev.detail && <small className="muted">{ev.detail}</small>}
              {ev.trace && openTrace === ev.id && <pre className="trace-box">{ev.trace}</pre>}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function ActivityScreen({ ctx }: { ctx: ScreenCtx }) {
  const list = ctx.routines;
  const { granted } = usePerm(ctx);
  const [ts, setTs] = useState<TriggersState>(WEB_EMPTY_TRIGGERS);
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let stop: (() => void) | null = null;
    void ipc.triggersState().then((res) => { if (!gone && res) setTs(res); }).catch(() => undefined);
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<TriggersState>("triggers-changed", (ev) => { if (!gone && ev.payload) setTs(ev.payload); }).then((u) => {
        if (gone) u(); else stop = u;
      }),
    );
    return () => { gone = true; stop?.(); };
  }, []);
  const sorted = [...(list ?? [])].sort((x, y) => Number(y.enabled) - Number(x.enabled) || x.time.localeCompare(y.time));
  return (
    <Page id="activity" actions={ts.stopped ? <button type="button" className="secondary" onClick={() => ctx.go("privacy")}>Resume in Privacy</button> : undefined}>
      <div className="page-grid two">
        <LiveActivityTimelineCard ctx={ctx} ts={ts} setTs={setTs} />
        <EventTriggersCard ctx={ctx} ts={ts} setTs={setTs} />
        <Card title="Reminders & routines" icon="bell" meta={list === null ? "…" : <Tag kind="live">{list.filter((r) => r.enabled).length} on</Tag>} wide>
          <RoutineForm onAdd={(r) => ctx.updateRoutines((l) => [...l, r])} />
          {sorted.length === 0
            ? <p className="muted">No reminders yet. A reminder is said by {ai()} at its time (or shown, without a voice); a routine sends your message to {ai()}, e.g. "Plan my day".</p>
            : <ul className="routine-list">{sorted.map((r) => (
                <li key={r.id} className={r.enabled ? "" : "off"}>
                  <Icon name={r.kind === "remind" ? "bell" : "chat"} size={15} />
                  <div><b>{r.text}</b><small>{r.kind === "remind" ? "Reminder" : `Ask ${ai()}`} · {describeRoutine(r)}{r.requireApproval ? " · asks approval" : ""}{r.lastRun ? ` · last ${r.lastRun}` : ""}</small></div>
                  <button className="secondary" onClick={() => ctx.runRoutine(r)} title="Run it now">Run now</button>
                  <Toggle on={r.enabled} onChange={(v) => ctx.updateRoutines((l) => l.map((x) => (x.id === r.id ? { ...x, enabled: v, lastRun: v ? undefined : x.lastRun } : x)))} label={`${r.text} on`} />
                  <button className="icon-btn" aria-label={`Delete ${r.text}`} onClick={() => ctx.updateRoutines((l) => l.filter((x) => x.id !== r.id))}><Icon name="x" size={13} /></button>
                </li>))}</ul>}
          <p className="muted small">They run whenever Nexonic AI is running, also with its window closed (stays in the menu bar on desktop). Background checks stay strictly read-only and obey your Custom Rules.{granted("ProactiveVoice") ? "" : " Saying reminders out loud uses Proactive voice; with it off they appear as a note and a notification."}</p>
          <button type="button" className="link" onClick={() => ctx.go("privacy")}>Manage Custom Rules &amp; Auto-review</button>
        </Card>
        <div className="embed focus-embed">{ctx.focusPanel}</div>
        <Card title="This session" icon="activity" meta={`${ctx.activity.length} events`}>
          {ctx.activity.length === 0
            ? <p className="muted">Nothing yet. Messages, replies, reminders, things you opened and memory changes appear here while the app is open (not saved).</p>
            : <ul className="timeline">{[...ctx.activity].reverse().slice(0, 40).map((a) => (
                <li key={`${a.at}-${a.text}`}><Icon name={a.icon} size={14} /><span>{a.text}</span><small>{new Date(a.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small></li>
              ))}</ul>}
        </Card>
        <ProactiveCard ctx={ctx} />
        <Suspense fallback={null}>
          <ParallelTasksCard />
        </Suspense>
      </div>
    </Page>
  );
}

const PLACES: { label: string; path: string }[] = [
  { label: "Desktop", path: "~/Desktop" }, { label: "Documents", path: "~/Documents" }, { label: "Downloads", path: "~/Downloads" },
  { label: "Pictures", path: "~/Pictures" }, { label: "Home", path: "~" },
];

function WorkflowsCard({ ctx, on }: { ctx: ScreenCtx; on: boolean }) {
  const [presets, setPresets] = useState<WorkflowPreset[] | null>(null);
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [steps, setSteps] = useState<WorkflowStep[]>([]);
  const [kind, setKind] = useState<WorkflowStep["kind"]>("app");
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<WorkflowReport | null>(null);
  const [note, setNote] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    void ipc.computerWorkflowsList().then((list) => setPresets(list ?? []));
  }, []);

  const addStep = () => {
    const clean = kind === "type" ? target : target.trim();
    if (!clean.trim() || steps.length >= 8) return;
    setErr("");
    setSteps((cur) => [...cur, { kind, target: clean }]);
    setTarget("");
  };

  const runSteps = (list: WorkflowStep[], label?: string) => {
    setErr("");
    setNote("");
    setReport(null);
    if (!inDesktop()) {
      setErr("Running Computer Control workflows needs the desktop app.");
      return;
    }
    if (!on) {
      setErr("Turn on Computer automation above first.");
      return;
    }
    const finish = ctx.beginAction?.();
    let ok = false;
    setBusy(true);
    void ipc.computerWorkflow(list).then((res) => {
      if (!res) return;
      ok = res.completed > 0;
      setReport(res);
      const summary = label
        ? `${label}: ${res.completed} of ${res.total} steps completed`
        : `${res.completed} of ${res.total} workflow steps completed`;
      setNote(summary);
      ctx.log("computer", summary);
    }).catch((e) => setErr(String(e))).finally(() => { setBusy(false); finish?.(ok); });
  };

  const savePreset = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setErr("Saved workflows store to your encrypted vault in the desktop app.");
      return;
    }
    void ipc.computerWorkflowsSave(name, steps).then((next) => {
      if (next) setPresets(next);
      setNote(`Saved workflow "${name.trim()}".`);
      setName("");
      setOpen(false);
    }).catch((e) => setErr(String(e)));
  };

  const removePreset = (id: string) => {
    setErr("");
    void ipc.computerWorkflowsDelete(id).then((next) => {
      if (next) setPresets(next);
    }).catch((e) => setErr(String(e)));
  };

  const STEP_KINDS: { value: WorkflowStep["kind"]; label: string; hint: string }[] = [
    { value: "app", label: "Open app", hint: "App name (e.g. Notes)" },
    { value: "url", label: "Open website", hint: "URL (e.g. https://nexonictechnologies.com)" },
    { value: "folder", label: "Open folder", hint: "Folder inside home (e.g. ~/Documents)" },
    { value: "type", label: "Type text", hint: "Text to type into active app" },
    { value: "keys", label: "Press keys", hint: "Shortcut (e.g. cmd+s)" },
    { value: "click", label: "Click button", hint: "Exact button or menu name" },
    { value: "wait", label: "Pause (ms)", hint: "Milliseconds 100-3000 (e.g. 400)" },
  ];
  const hint = STEP_KINDS.find((k) => k.value === kind)?.hint ?? "Target";

  return (
    <Card title="Multi-step workflows" icon="play" meta={<Tag kind={on ? "live" : "off"}>{presets ? `${presets.length} saved` : "—"}</Tag>} wide>
      <div className="proactive-bar">
        <p className="muted small" style={{ margin: 0 }}>Chain up to 8 confirmed steps (open apps, links, type, press keys, click, pause). Nothing runs until you approve, and Emergency Stop halts any sequence before the next step.</p>
        <button type="button" className="secondary" onClick={() => { setOpen((v) => !v); setErr(""); }}>
          <Icon name={open ? "x" : "plus"} size={13} />{open ? "Close builder" : "New workflow"}
        </button>
      </div>

      {open && (
        <div className="skill-form">
          <form className="wf-add-row" onSubmit={(e) => { e.preventDefault(); addStep(); }}>
            <select className="field" aria-label="Workflow step kind" value={kind} onChange={(e) => setKind(e.target.value as WorkflowStep["kind"])}>
              {STEP_KINDS.map((k) => <option key={k.value} value={k.value}>{k.label}</option>)}
            </select>
            <input className="field" aria-label="Workflow step target" placeholder={hint} value={target} onChange={(e) => setTarget(e.target.value)} />
            <button type="submit" className="secondary" disabled={!target.trim() || steps.length >= 8}><Icon name="plus" size={13} />Add step</button>
          </form>

          {steps.length > 0 && (
            <>
              <ol className="wf-builder-list">
                {steps.map((s, idx) => (
                  <li key={`${idx}-${s.kind}-${s.target}`}>
                    <span>{idx + 1}. {describeStep({ kind: s.kind === "keys" ? "press" : s.kind === "reveal" ? "file" : s.kind, target: s.target })}</span>
                    <button type="button" className="icon-btn" aria-label={`Remove step ${idx + 1}`} onClick={() => setSteps((cur) => cur.filter((_, i) => i !== idx))}>
                      <Icon name="x" size={12} />
                    </button>
                  </li>
                ))}
              </ol>
              <div className="wf-save-row">
                <input className="field" aria-label="Workflow name" maxLength={60} placeholder="Workflow name (e.g. Morning Workspace)" value={name} onChange={(e) => setName(e.target.value)} />
                <button type="button" className="secondary" disabled={busy || name.trim().length < 2} onClick={savePreset}>Save workflow</button>
                <button type="button" className="primary-btn" disabled={busy} onClick={() => runSteps(steps)}>
                  {busy ? "Running…" : `Run (${steps.length})`}
                </button>
              </div>
            </>
          )}
        </div>
      )}

      {presets === null ? null : presets.length === 0
        ? (!open && <p className="muted" style={{ marginTop: 10 }}>{inDesktop() ? `No saved workflows yet. Click New workflow or ask ${ai()} in chat for a multi-step action.` : "Saved workflows live in your encrypted vault; click New workflow to try the builder."}</p>)
        : (
          <ul className="list suggestion-list" style={{ marginTop: 10 }}>
            {[...presets].reverse().map((w) => (
              <li key={w.id}>
                <Tag kind="partial">{w.steps.length} steps</Tag>
                <div className="sug-copy">
                  <b>{w.name}</b>
                  <small>{w.steps.map((s) => describeStep({ kind: s.kind === "keys" ? "press" : s.kind === "reveal" ? "file" : s.kind, target: s.target })).join(" → ")}</small>
                </div>
                <button type="button" className="primary-btn" disabled={busy} onClick={() => runSteps(w.steps, w.name)}>Run</button>
                <button type="button" className="icon-btn" aria-label={`Delete workflow: ${w.name}`} onClick={() => removePreset(w.id)}><Icon name="x" size={12} /></button>
              </li>
            ))}
          </ul>
        )}

      {report && (
        <ul className="wf-steps" style={{ marginTop: 8 }}>
          {report.steps.map((s) => (
            <li key={s.index} className={s.ok ? "done" : "failed"}>
              <span>{s.index + 1}. {s.kind}: {s.target}</span>
              <small>{s.detail}</small>
            </li>
          ))}
        </ul>
      )}
      {err && <p className="small skill-err" role="alert">{err}</p>}
      {note && <p className="small sug-note" role="status">{note}</p>}
    </Card>
  );
}

function ComputerScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = !ctx.perms || ctx.perms.stopped;
  const on = granted("ComputerAutomation");
  const [apps, setApps] = useState<string[] | null>(null);
  const [q, setQ] = useState("");
  const [link, setLink] = useState("");
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => { void ipc.computerApps().then((a) => setApps(a ?? [])); }, []);
  const shown = useMemo(() => (apps ?? []).filter((a) => a.toLowerCase().includes(q.trim().toLowerCase())).slice(0, 24), [apps, q]);
  const open = (kind: "app" | "url" | "folder", target: string) => {
    if (!inDesktop()) { setStatus({ ok: false, text: "Opening things works in the desktop app." }); return; }
    const finish = ctx.beginAction?.();
    let ok = false;
    ipc.computerOpen(kind, target)
      .then((what) => { ok = true; setStatus({ ok: true, text: `Opened ${what}.` }); ctx.log("computer", `Opened ${what}`); })
      .catch((e) => setStatus({ ok: false, text: String(e) }))
      .finally(() => finish?.(ok));
  };
  const tools: { title: string; icon: IconName; text: string; cap: Capability; run: () => void }[] = [
    { title: "Open a file", icon: "file", text: "PDF, Word (.docx), ODT, text, Markdown, HTML, RTF on every OS.", cap: "FilesAndFolders", run: ctx.openFile },
    { title: "Search your files", icon: "search", text: "Search documents in your home folder.", cap: "FilesAndFolders", run: () => ctx.context("search") },
    { title: "Selected text", icon: "pen", text: "What you selected in the app you're using.", cap: "Applications", run: () => ctx.context("selection") },
    { title: "Look at my screen", icon: "screen", text: "The window you were working in, once.", cap: "Screen", run: () => ctx.context("look") },
  ];
  return (
    <Page id="computer" actions={
      <label className="inline-switch">Computer automation
        <Toggle on={on} disabled={locked} onChange={(v) => set("ComputerAutomation", v)} label="Computer automation" />
      </label>}>
      <div className="page-grid">
        <Card title="Open on this device" icon="computer" meta={<Tag kind={on ? "live" : "off"}>{on ? "Active" : "Off"}</Tag>} wide>
          <p className="muted">{on
            ? `Open apps, websites and folders from here, or just ask ${ai()}: \"open Safari\", \"type my address\", \"press cmd+s\", \"click Send\". ${ai()} asks you first, every time, and nothing happens until you press the button. Typing, keys and clicks go to the app you were using.`
            : `Turn on Computer automation to open apps, websites, files and folders from here or by asking ${ai()}. Only installed apps, http(s) links and places inside your home folder can be opened.`}</p>
          <div className="open-grid">
            <div>
              <h4 className="section-h">Apps</h4>
              <input className="field" type="search" placeholder={apps === null ? "Loading apps…" : `Search ${apps.length} apps`} value={q} onChange={(e) => setQ(e.target.value)} aria-label="Search apps" disabled={!on} />
              <div className="app-list">{inDesktop()
                ? shown.map((a) => <button key={a} className="chip-btn" disabled={!on} onClick={() => open("app", a)}>{a}</button>)
                : <p className="muted small">The list of your apps appears in the desktop app.</p>}</div>
            </div>
            <div>
              <h4 className="section-h">Website</h4>
              <form className="row-actions" onSubmit={(e) => { e.preventDefault(); if (link.trim()) open("url", link); }}>
                <input className="field" placeholder="nexonictechnologies.com" value={link} onChange={(e) => setLink(e.target.value)} aria-label="Website address" disabled={!on} />
                <button className="secondary" type="submit" disabled={!on || !link.trim()}>Open</button>
              </form>
              <h4 className="section-h">Folders</h4>
              <div className="app-list">{PLACES.map((p) => <button key={p.path} className="chip-btn" disabled={!on} onClick={() => open("folder", p.path)}><Icon name="folder" size={12} />{p.label}</button>)}</div>
            </div>
          </div>
          {status && <p className={status.ok ? "ok small" : "chat-error"} role="status">{status.text}</p>}
        </Card>
        <WorkflowsCard ctx={ctx} on={on} />
        <Suspense fallback={null}>
          <CuaSandboxCard />
        </Suspense>
      </div>
      <h4 className="section-h">Show them what you're working on <Tag kind="live">Active</Tag></h4>
      <div className="tile-grid">
        {tools.map((t) => (
          <button key={t.title} className="tile" onClick={t.run}>
            <Icon name={t.icon} size={22} /><b>{t.title}</b><small>{t.text}</small>
            <em className={granted(t.cap) ? "ok" : "muted"}>{granted(t.cap) ? `${capabilityLabel[t.cap]} on` : `Needs ${capabilityLabel[t.cap]}`}</em>
          </button>
        ))}
      </div>
      <p className="muted small">Single actions and confirmed multi-step workflows (up to 8 steps) run under Computer automation and halt immediately on Emergency stop.</p>
    </Page>
  );
}

const AWARE_ROWS: { cap: Capability; icon: IconName; text: string; action?: "look" | "selection" | "camera" | "website" }[] = [
  { cap: "Microphone", icon: "mic", text: "You talk through the dock microphone; speech is recognised on this device and never saved." },
  { cap: "Screen", icon: "screen", text: "Reads the window you were working in, once, when you ask. Text only is sent.", action: "look" },
  { cap: "Applications", icon: "apps", text: "Reads the text you selected in another app.", action: "selection" },
  { cap: "FilesAndFolders", icon: "folder", text: "Reads files you open or find with Search." },
  { cap: "WebsiteContext", icon: "world", text: "Reads one web page you give it.", action: "website" },
  { cap: "Camera", icon: "camera", text: "One photo, local face/QR scan, or opt-in optical motion detection on this device.", action: "camera" },
];

function AwarenessScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = Boolean(ctx.perms?.stopped);
  return (
    <Page id="awareness" actions={<StopButton ctx={ctx} />}>
      <AccessProfileBar ctx={ctx} />
      <div className="aware-rows">
        {AWARE_ROWS.map((r) => (
          <div key={r.cap} className="aware-row">
            <Icon name={r.icon} size={20} />
            <div><b>{capabilityLabel[r.cap]}</b><small>{r.text}</small></div>
            {r.action && <button className="secondary" disabled={!granted(r.cap)} onClick={() => ctx.context(r.action!)}>Use now</button>}
            <Toggle on={granted(r.cap)} disabled={locked} onChange={(v) => set(r.cap, v)} label={`${capabilityLabel[r.cap]} access`} />
          </div>
        ))}
      </div>
      <Suspense fallback={<p className="muted small">Loading motion &amp; camera perception tools…</p>}>
        <PerceptionLab
          cameraGranted={granted("Camera")}
          screenGranted={granted("Screen")}
          stopped={Boolean(ctx.perms?.stopped)}
          onEnablePermission={(cap) => { if (!locked) set(cap, true); }}
          onLookScreen={() => ctx.context("look")}
        />
      </Suspense>
      <p className="muted small">Each sense works only on request or while enabled below, and halts immediately on Emergency stop.</p>
    </Page>
  );
}

function StopButton({ ctx }: { ctx: ScreenCtx }) {
  return ctx.perms?.stopped
    ? <button className="secondary" onClick={() => void ipc.resume().then(ctx.setPerms)}><Icon name="refresh" size={14} />Stopped · Resume</button>
    : <button className="danger-btn" disabled={!ctx.perms} onClick={() => void ipc.emergencyStop().then(ctx.setPerms)}><Icon name="stop" size={13} />Emergency stop</button>;
}

const PRIVACY_GROUPS: { title: string; caps: Capability[] }[] = [
  { title: "Senses", caps: ["Camera", "Microphone", "Screen", "Applications", "FilesAndFolders", "WebsiteContext"] },
  { title: "Acting for you", caps: ["ComputerAutomation", "BackgroundReasoning", "ProactiveVoice"] },
  { title: "Learning", caps: ["AutomaticMemoryLearning", "AutomaticSkillAcquisition"] },
  { title: "Not used yet (later milestones)", caps: ["CloudContextSharing", "RawRecordingRetention"] },
];

const TIER_LABEL: Record<AuthorityTier, string> = {
  auto: "Run automatically",
  preauthorized: "If approved in prompt",
  ask: "Ask every time",
  never: "Never allow",
};

const TARGET_LABEL: Record<RuleTargetKind, string> = {
  all: "All actions",
  read_file: "Read file",
  list_folder: "List folder",
  find_file: "Find files",
  fetch_web: "Fetch website",
  web_search: "Web search",
  web_find: "Extract web info",
  browse_web: "Browse website",
  file_op: "Change files",
  clipboard: "Clipboard",
  calendar: "Calendar",
  see_screen: "Look at screen",
  screen_ui: "Read screen UI",
  camera_detect: "Camera vision",
  send_email: "Send email",
  system_setting: "Change setting",
  action: "Desktop actions",
  background: "Background scans",
};

function CustomRulesCard({ ctx }: { ctx: ScreenCtx }) {
  const [st, setSt] = useState<CustomRulesState>({ rules: [], notes: "" });
  const [notes, setNotes] = useState("");
  const [title, setTitle] = useState("");
  const [targetKind, setTargetKind] = useState<RuleTargetKind>("read_file");
  const [pattern, setPattern] = useState("");
  const [tier, setTier] = useState<AuthorityTier>("ask");
  const [testTarget, setTestTarget] = useState("");
  const [testVerdict, setTestVerdict] = useState<string>("");
  const [msg, setMsg] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.rulesState().then((res) => {
      if (res) { setSt(res); setNotes(res.notes); }
    }).catch(() => {});
  }, []);

  const addRule = (e: FormEvent) => {
    e.preventDefault();
    setErr("");
    setMsg("");
    if (!inDesktop()) { setErr("Custom Rules save in the desktop/mobile app."); return; }
    void ipc.rulesAdd(title, targetKind, pattern, tier).then((next) => {
      if (next) setSt(next);
      setTitle("");
      setPattern("");
      setMsg("Saved Custom Rule.");
      ctx.log("shield", `Added Custom Rule: ${title.trim()}`);
    }).catch((ex) => setErr(String(ex)));
  };

  const runPreflightCheck = () => {
    setErr("");
    if (!inDesktop()) { setTestVerdict("Preflight checks run live in the app."); return; }
    void ipc.rulesPreflight("interactive", targetKind, testTarget, "").then((v) => {
      if (v) setTestVerdict(`${v.verdict.toUpperCase()} (${TIER_LABEL[v.tier]}): ${v.reason}`);
    }).catch((ex) => setErr(String(ex)));
  };

  return (
    <Card title="Custom Rules &amp; Auto-review (M68)" icon="shield" meta={`${st.rules.length} rules`} wide>
      <p className="muted small">Control how {ai()} handles files, websites, background scans, and desktop actions. Background research is strictly read-only, and high-impact actions (passwords, permanent deletes, payments) always ask before running.</p>
      <form className="routine-form" onSubmit={addRule}>
        <input className="field" maxLength={64} aria-label="Rule title" placeholder="Rule title (e.g. Auto-read project notes)" value={title} onChange={(e) => setTitle(e.target.value)} />
        <select className="field" aria-label="Rule scope" value={targetKind} onChange={(e) => setTargetKind(e.target.value as RuleTargetKind)}>
          {(Object.keys(TARGET_LABEL) as RuleTargetKind[]).map((k) => <option key={k} value={k}>{TARGET_LABEL[k]}</option>)}
        </select>
        <input className="field" maxLength={80} aria-label="Rule target filter" placeholder="Target filter (optional, e.g. ~/Documents)" value={pattern} onChange={(e) => setPattern(e.target.value)} />
        <select className="field" aria-label="Authority tier" value={tier} onChange={(e) => setTier(e.target.value as AuthorityTier)}>
          {(Object.keys(TIER_LABEL) as AuthorityTier[]).map((t) => <option key={t} value={t}>{TIER_LABEL[t]}</option>)}
        </select>
        <button type="submit" className="primary-btn" disabled={title.trim().length < 3}>Add rule</button>
      </form>
      {st.rules.length > 0 && (
        <ul className="routine-list">
          {st.rules.map((r) => (
            <li key={r.id} className={r.enabled ? "" : "off"}>
              <Icon name="shield" size={14} />
              <div><b>{r.title}</b><small>{TARGET_LABEL[r.targetKind] ?? r.targetKind}{r.pattern ? ` · matches "${r.pattern}"` : ""} · {TIER_LABEL[r.tier]}</small></div>
              <select className="field" aria-label={`Tier for ${r.title}`} value={r.tier} onChange={(e) => void ipc.rulesSetTier(r.id, e.target.value as AuthorityTier).then((next) => next && setSt(next))}>
                {(Object.keys(TIER_LABEL) as AuthorityTier[]).map((t) => <option key={t} value={t}>{TIER_LABEL[t]}</option>)}
              </select>
              <Toggle on={r.enabled} onChange={(v) => void ipc.rulesToggle(r.id, v).then((next) => next && setSt(next))} label={`${r.title} enabled`} />
              <button type="button" className="icon-btn" aria-label={`Delete ${r.title}`} onClick={() => void ipc.rulesDelete(r.id).then((next) => next && setSt(next))}><Icon name="x" size={13} /></button>
            </li>
          ))}
        </ul>
      )}
      <div className="row wrap" style={{ gap: 8, marginTop: 8 }}>
        <input className="field" maxLength={600} aria-label="Additional boundary notes" placeholder="Additional boundaries for Nexo (e.g. Never draft external messages without review)" value={notes} onChange={(e) => setNotes(e.target.value)} />
        <button type="button" className="secondary" disabled={!inDesktop() || notes === st.notes} onClick={() => void ipc.rulesSetNotes(notes).then((next) => { if (next) { setSt(next); setNotes(next.notes); setMsg("Boundary notes saved."); } })}>Save notes</button>
      </div>
      <div className="row wrap" style={{ gap: 8, marginTop: 8 }}>
        <input className="field" aria-label="Auto-review test target" placeholder="Test Auto-review target (e.g. ~/Documents/Secrets/key.txt)" value={testTarget} onChange={(e) => setTestTarget(e.target.value)} />
        <button type="button" className="secondary" onClick={runPreflightCheck}>Test Auto-review</button>
        {testVerdict && <small className="muted">{testVerdict}</small>}
      </div>
      {msg && <p className="ok small">{msg}</p>}
      {err && <p className="chat-error" role="alert">{err}</p>}
    </Card>
  );
}

function PrivacyScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = Boolean(ctx.perms?.stopped);
  const [hardening, setHardening] = useState<HardeningStatus | null>(null);
  useEffect(() => {
    if (!inDesktop()) return;
    let alive = true;
    void ipc.hardeningStatus().then((s) => { if (alive && s) setHardening(s); }).catch(() => {});
    return () => { alive = false; };
  }, []);
  const rows: [string, string][] = hardening
    ? [
        ["Vault", hardening.dbEncrypted ? (hardening.dbPermissionsPrivate ? "Encrypted · 0600" : "Encrypted") : "Session only"],
        ["IPC KV", hardening.ipcKvScoped ? "Scoped (UI keys only)" : "Unscoped"],
        ["Web SSRF", hardening.ssrfGuardActive ? "Private & loopback blocked" : "Open"],
        ["CSP", hardening.cspHardened ? "Strict (no objects/frames)" : "Standard"],
        ["Helpers", hardening.helperBounded ? "25s timeout · 8 MB cap" : "Unbounded"],
      ]
    : [
        ["Vault", "XChaCha20-Poly1305 · private mode in desktop app"],
        ["IPC KV", "Scoped (UI keys only)"],
        ["Web SSRF", "Private & loopback blocked"],
        ["CSP", "Strict (no objects/frames)"],
        ["Helpers", "25s timeout · 8 MB cap"],
      ];
  return (
    <Page id="privacy" actions={<StopButton ctx={ctx} />}>
      <AccessProfileBar ctx={ctx} />
      <div className="page-grid">
        {PRIVACY_GROUPS.map((g) => (
          <Card key={g.title} title={g.title} icon="shield">
            <ul className="switch-list">{g.caps.map((c) => (
              <li key={c}><span>{capabilityLabel[c]}</span><Toggle on={granted(c)} disabled={locked} onChange={(v) => set(c, v)} label={capabilityLabel[c]} /></li>
            ))}</ul>
          </Card>
        ))}
        <Card title="Runtime hardening" icon="shield">
          <dl className="facts">{rows.map(([k, v]) => <Fragment key={k}><dt>{k}</dt><dd>{v}</dd></Fragment>)}</dl>
          <p className="muted small">{hardening ? hardening.storageNote : "Hardening policies active (M43)."}</p>
        </Card>
        <Suspense fallback={null}>
          <ReleaseAuditCard />
        </Suspense>
        <CustomRulesCard ctx={ctx} />
        <MascotControlsCard ctx={ctx} />
        <Card title="Your data" icon="memory" wide>
          <ul className="checks">
            <li><Icon name="check" size={14} />Memories are encrypted on this computer (XChaCha20-Poly1305); the key is in your system credential vault.</li>
            <li><Icon name="check" size={14} />{ai()}'s private working notes stay separated from shared memory.</li>
            <li><Icon name="check" size={14} />Conversations are remembered only with "Remember conversations" on ({ctx.memConsent ? "on" : "off"}).</li>
            <li><Icon name="check" size={14} />API keys live in your system credential vault, never in files.</li>
            <li><Icon name="check" size={14} />Screen, file and camera text is sent only after you see it, and never saved to memory.</li>
          </ul>
          <button className="link" onClick={() => ctx.go("memory")}>Review, edit, delete or export memories</button>
        </Card>
      </div>
    </Page>
  );
}

function MascotControlsCard({ ctx }: { ctx: ScreenCtx }) {
  const [mp, setMp] = useState<MascotPrefs>(DEFAULT_MASCOT_PREFS);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    void loadMascotPrefs().then(setMp);
  }, []);

  const update = (patch: Partial<MascotPrefs>) => {
    const next = { ...mp, ...patch };
    setMp(next);
    setSaving(true);
    void saveMascotPrefs(next)
      .then((saved) => setMp(saved))
      .finally(() => setSaving(false));
  };

  const toggleMascotNow = () => {
    if (inDesktop()) {
      void ipc.mascotToggle();
    } else {
      window.dispatchEvent(new CustomEvent("nexo-mascot-toggle"));
    }
    ctx.log("spark", `Toggled interactive ${ai()} Mascot`);
  };

  return (
    <Card
      title={`${ai()} Desktop Mascot & Access Boundaries (M69)`}
      icon="spark"
      meta={<Tag kind={mp.enabled ? "live" : "partial"}>{mp.enabled ? "Active on minimize" : "Disabled"}</Tag>}
      wide
    >
      <p className="muted small">
        Keep an interactive {ai()} companion floating in the corner whenever Nexonic AI is minimized or running in the background tray. Decide exactly what screen, camera gaze, proactive tips, and fun activities {ai()} may use.
      </p>
      <ul className="switch-list">
        <li>
          <span>Enable interactive {ai()} Desktop Mascot</span>
          <Toggle on={mp.enabled} disabled={saving} onChange={(v) => update({ enabled: v })} label={`Enable ${ai()} Mascot`} />
        </li>
        <li>
          <span>Auto-activate when minimized or closed to tray</span>
          <Toggle on={mp.autoOnMinimize} disabled={!mp.enabled} onChange={(v) => update({ autoOnMinimize: v })} label="Auto-activate on minimize" />
        </li>
        <li>
          <span>Camera gaze reactivity (on-device centroid only, never saved)</span>
          <Toggle on={mp.cameraGaze} disabled={!mp.enabled} onChange={(v) => update({ cameraGaze: v })} label="Camera gaze reactivity" />
        </li>
        <li>
          <span>Proactive companion speech tips &amp; focus reminders</span>
          <Toggle on={mp.proactiveTips} disabled={!mp.enabled} onChange={(v) => update({ proactiveTips: v })} label="Proactive tips" />
        </li>
        <li>
          <span>Fun mini-activities (cookies, bubbles, jetpack, dance)</span>
          <Toggle on={mp.funActivities} disabled={!mp.enabled} onChange={(v) => update({ funActivities: v })} label="Fun mini-activities" />
        </li>
        <li>
          <span>Gentle chime sound effects</span>
          <Toggle on={mp.soundFx} disabled={!mp.enabled} onChange={(v) => update({ soundFx: v })} label="Sound effects" />
        </li>
      </ul>
      <div className="style-grid" style={{ marginTop: 10 }}>
        <Seg
          label="Screen & active window access"
          value={mp.screenAccess}
          onChange={(v) => update({ screenAccess: v })}
          options={[["off", "Off"], ["ask", "Ask first"], ["read_only", "Read-only"]]}
        />
        <Seg
          label="Corner position"
          value={mp.side}
          onChange={(v) => update({ side: v })}
          options={[["left", "Bottom left"], ["right", "Bottom right"]]}
        />
      </div>
      <div className="row-actions" style={{ marginTop: 10 }}>
        <button type="button" className="primary-btn" onClick={toggleMascotNow}>
          <Icon name="spark" size={14} /> Show interactive {ai()} Mascot
        </button>
      </div>
    </Card>
  );
}

function AmbientScreen({ ctx }: { ctx: ScreenCtx }) {
  const [shortcut, setShortcut] = useState<boolean | null>(null);
  useEffect(() => { void ipc.ambientShortcutOk().then(setShortcut).catch(() => setShortcut(false)); }, []);
  const mac = /Mac/i.test(navigator.platform || navigator.userAgent);
  const keys = mac ? ["⌘", "⇧", "Space"] : ["Ctrl", "Shift", "Space"];
  return (
    <Page id="ambient" actions={<>
      <button className="secondary" onClick={() => inDesktop() ? void ipc.mascotToggle() : window.dispatchEvent(new CustomEvent("nexo-mascot-toggle"))}>
        <Icon name="spark" size={14} />Show {ai()} Mascot
      </button>
      <button className="primary-btn" disabled={!inDesktop()} onClick={() => void ipc.ambientToggle()}><Icon name="layers" size={14} />Show ambient window</button>
    </>}>
      <div className="page-grid">
        <MascotControlsCard ctx={ctx} />
        <Card title={`${ai()} beside your work`} icon="layers" meta={<Tag kind={inDesktop() ? "live" : "partial"}>{inDesktop() ? "Active" : "Desktop app"}</Tag>} wide>
          <p>A small floating window that stays above your other apps. Type or talk to {ai()} without leaving what you're doing.</p>
          <div className="kbd-row">{keys.map((k) => <kbd key={k}>{k}</kbd>)}<span className="muted">shows or hides it from any app · Esc hides it</span></div>
          {shortcut === false && inDesktop() && <p className="chat-error">The shortcut is taken by another app (often Spotlight or an input-source switch). Use the button above, or change that app's shortcut in System Settings → Keyboard → Keyboard Shortcuts.</p>}
          <ul className="checks">
            <li><Icon name="check" size={14} />Same brain, voices, memory and permissions as this window.</li>
            <li><Icon name="check" size={14} />Includes quick context tools right beside your input (Screen, Selected text, Files &amp; Spotlight search, Website, Camera) plus file drag-and-drop.</li>
            <li><Icon name="check" size={14} />"Open Nexonic AI" brings this window back with the full conversation tools.</li>
            <li><Icon name="check" size={14} />The microphone listens only while you press it (Microphone must be on in Awareness); nothing watches in the background.</li>
            <li><Icon name="check" size={14} />It works with the main window closed, while Nexonic AI runs in the menu bar.</li>
          </ul>
          <div className="row-actions"><button className="secondary" onClick={() => ctx.go("group")}>Talk here instead</button></div>
        </Card>
      </div>
    </Page>
  );
}

type Formality = "casual" | "balanced" | "formal";
type Humour = "none" | "little" | "lots";
type Length = "shorter" | "normal" | "longer";
type Lang = "auto" | "english" | "urdu" | "roman";
export interface Style { formality: Formality; humour: Humour; length: Length; language: Lang; notes: string }
const STYLE_DEFAULT: Style = { formality: "balanced", humour: "little", length: "normal", language: "auto", notes: "" };
const STYLE_KEY = "personality";

function Seg<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="style-row"><span>{label}</span>
      <div className="seg" role="radiogroup" aria-label={label}>
        {options.map(([v, l]) => <button key={v} type="button" role="radio" aria-checked={value === v} className={value === v ? "on" : ""} onClick={() => onChange(v)}>{l}</button>)}
      </div>
    </div>
  );
}

function PersonalityScreen({ ctx }: { ctx: ScreenCtx }) {
  const [styles, setStyles] = useState<{ Nexo: Style } | null>(null);
  const [saved, setSaved] = useState<{ Nexo: Style } | null>(null);
  const [state, setState] = useState<"idle" | "saved" | "error">("idle");
  useEffect(() => {
    const blank = { Nexo: { ...STYLE_DEFAULT } };
    const load = () => {
      if (!inDesktop()) { setStyles(blank); setSaved(blank); return; }
      void ipc.kvGet(STYLE_KEY).then((raw) => {
        let v = blank;
        try { if (raw) { const p = JSON.parse(raw) as Partial<Record<"Nexo" | "Sharee" | "Core", Partial<Style>>>; v = { Nexo: { ...STYLE_DEFAULT, ...(p.Nexo ?? p.Sharee ?? p.Core) } }; } } catch { /* start fresh */ }
        setStyles(v); setSaved(v);
      });
    };
    load();
    if (!inDesktop()) return;
    let stop: (() => void) | null = null;
    let gone = false;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen("personality-changed", load).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, []);
  const dirty = !!styles && JSON.stringify(styles) !== JSON.stringify(saved);
  const edit = (p: Partial<Style>) => { setState("idle"); setStyles((s) => (s ? { Nexo: { ...s.Nexo, ...p } } : s)); };
  const save = () => {
    if (!styles) return;
    if (!inDesktop()) { setSaved(styles); setState("saved"); return; }
    ipc.kvSet(STYLE_KEY, JSON.stringify(styles)).then(() => { setSaved(styles); setState("saved"); ctx.log("target", `Changed how ${ai()} speaks`); }).catch(() => setState("error"));
  };
  const st = styles?.Nexo ?? STYLE_DEFAULT;
  return (
    <Page id="personality" actions={<>
      {state === "saved" && !dirty && <span className="ok small">Saved · used from the next reply</span>}
      {state === "error" && <span className="chat-error">Could not save</span>}
      <button className="secondary" disabled={!styles} onClick={() => { setStyles({ Nexo: { ...STYLE_DEFAULT } }); setState("idle"); }}>Reset</button>
      <button className="primary-btn" disabled={!dirty} onClick={save}><Icon name="check" size={13} />Save</button>
    </>}>
      <div className="page-grid">
        <Card title={`${ai()}`} icon="spark" className={`persona ${PERSONA.colour}`} wide>
          <div className="persona-top"><div className="persona-face persona-face-core"><NexoEmblem size={64} /></div><p className="lead">{PERSONA.role}</p></div>
          <div className="chips">{PERSONA.traits.map((t) => <span key={t} className="chip-tag">{t}</span>)}</div>
          <div className="style-grid" aria-disabled={!styles}>
            <Seg label="Tone" value={st.formality} onChange={(v) => edit({ formality: v })} options={[["casual", "Casual"], ["balanced", "Balanced"], ["formal", "Formal"]]} />
            <Seg label="Humour" value={st.humour} onChange={(v) => edit({ humour: v })} options={[["none", "None"], ["little", "A little"], ["lots", "Playful"]]} />
            <Seg label="Replies" value={st.length} onChange={(v) => edit({ length: v })} options={[["shorter", "Short"], ["normal", "Normal"], ["longer", "Fuller"]]} />
            <Seg label="Language" value={st.language} onChange={(v) => edit({ language: v })} options={[["auto", "Like me"], ["english", "English"], ["urdu", "اردو"], ["roman", "Roman Urdu"]]} />
            <label className="style-notes"><span>In your words</span>
              <textarea className="field" rows={3} maxLength={400} value={st.notes} onChange={(e) => edit({ notes: e.target.value })}
                placeholder="e.g. Call me Shah. Get to the point, then suggest one actionable next step." />
              <small className="muted">{st.notes.length}/400</small>
            </label>
          </div>
          <button className="link" onClick={() => ctx.go("nexo")}>Open {ai()} Studio</button>
        </Card>
        <Card title="Style storage" icon="shield" wide>
          <p className="muted small">These choices are added to {ai()}'s instructions and kept encrypted on this device. {ai()}'s core safety guardrails always remain active.</p>
        </Card>
      </div>
    </Page>
  );
}

function BackgroundCard() {
  const [bg, setBg] = useState<BackgroundSettings | null>(null);
  const [error, setError] = useState("");
  useEffect(() => { void ipc.backgroundSettings().then(setBg).catch(() => undefined); }, []);
  const set = (p: { keepRunning?: boolean; openAtLogin?: boolean }) => {
    setError("");
    ipc.backgroundSet(p).then((v) => v && setBg(v)).catch((e) => setError(String(e)));
  };
  return (
    <Card title="Background" icon="bell">
      <label className="inline-switch">Keep running in the menu bar
        <Toggle on={!!bg?.keepRunning} disabled={!bg} onChange={(v) => set({ keepRunning: v })} label="Keep running in the menu bar" />
      </label>
      <label className="inline-switch">Open at login
        <Toggle on={!!bg?.openAtLogin} disabled={!bg} onChange={(v) => set({ openAtLogin: v })} label="Open at login" />
      </label>
      <p className="muted small">{bg ? "With the window closed, reminders and routines still run and the ambient shortcut stays active. Quit from the tray/menu-bar icon." : "These settings are in the desktop app."}</p>
      {error && <p className="chat-error">{error}</p>}
      <WakeWordSwitch />
    </Card>
  );
}

/** M105: the private file index, and the people and projects Nexo has learned. */
function KnowledgeCard() {
  const [k, setK] = useState<KnowledgePrefs | null>(null);
  const [folders, setFolders] = useState("");
  const [people, setPeople] = useState<PersonOrProject[]>([]);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void ipc.knowledgeGet().then((v) => { if (v) { setK(v); setFolders(v.folders.join("\n")); } }).catch(() => undefined);
    void ipc.peopleProjects().then((v) => v && setPeople(v)).catch(() => undefined);
    let off: (() => void) | undefined;
    if (inDesktop()) void import("@tauri-apps/api/event").then(({ listen }) => listen<KnowledgePrefs>("knowledge-changed", (e) => setK(e.payload)).then((u) => { off = u; })).catch(() => undefined);
    return () => off?.();
  }, []);
  const apply = (enabled: boolean) => {
    setErr("");
    ipc.knowledgeSet(enabled, folders.split("\n")).then((v) => v && setK(v)).catch((e) => setErr(String(e)));
  };
  const scan = () => {
    setBusy(true);
    setErr("");
    ipc.knowledgeScan().then((v) => v && setK(v)).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };
  return (
    <Card title="Knowledge" icon="brain" wide>
      <label className="inline-switch">Search inside my documents
        <Toggle on={!!k?.enabled} disabled={!k} onChange={apply} label="Search inside my documents" />
      </label>
      <p className="muted small">
        {ai()} keeps a private index of the text in these folders (PDF, Word, notes, text and more) on this computer, so you can ask things like “what's the notice period in my rental contract?”. Turning this off deletes the index.
      </p>
      <textarea className="field" rows={3} aria-label="Folders to index (one per line)" value={folders} onChange={(e) => setFolders(e.target.value)} placeholder={"~/Documents\n~/Desktop"} />
      <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", marginTop: 6 }}>
        <button type="button" className="secondary" disabled={!k} onClick={() => apply(!!k?.enabled)}>Save folders</button>
        <button type="button" className="secondary" disabled={!k?.enabled || busy} onClick={scan}>{busy ? "Reading…" : "Index now"}</button>
        <small className="muted">{k?.status || (k?.enabled ? "Waiting to read your files…" : "Off")}</small>
      </div>
      <h4 style={{ margin: "14px 0 4px" }}>People &amp; projects</h4>
      {people.length === 0 ? (
        <p className="muted small">As you talk, {ai()} learns who the people and projects in your life are (with learning on, on this computer). They'll appear here.</p>
      ) : (
        <ul className="list">
          {people.map((p) => (
            <li key={`${p.kind}:${p.name}`} style={{ display: "flex", justifyContent: "space-between", gap: 8, padding: "4px 0" }}>
              <span><b>{p.name}</b> <small className="muted">({p.kind})</small> — {p.note}</span>
              <button type="button" className="ghost" aria-label={`Forget ${p.name}`} onClick={() => void ipc.peopleProjectsForget(p.kind, p.name).then((v) => v && setPeople(v))}>Forget</button>
            </li>
          ))}
        </ul>
      )}
      {err && <p className="chat-error">{err}</p>}
    </Card>
  );
}

/** M108 (computer): let the paired phone send tasks. */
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
    <Card title="Phone" icon="spark">
      <label className="inline-switch">Let my phone send tasks
        <Toggle on={!!st?.enabled} disabled={!st} onChange={(v) => run(ipc.remoteSet(v))} label="Let my phone send tasks" />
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
    </Card>
  );
}

/** M108 (phone): send tasks to the paired computer and follow them live. */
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
    <Card title="Send tasks to my computer" icon="spark" wide>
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
    </Card>
  );
}

/** M107: changes Nexo made that can be put back. */
function UndoCard() {
  const [list, setList] = useState<UndoEntry[]>([]);
  const [msg, setMsg] = useState("");
  const load = () => void ipc.undoList().then((v) => v && setList(v)).catch(() => undefined);
  useEffect(() => {
    load();
    let off: (() => void) | undefined;
    if (inDesktop()) void import("@tauri-apps/api/event").then(({ listen }) => listen("undo-changed", load).then((u) => { off = u; })).catch(() => undefined);
    return () => off?.();
  }, []);
  const undo = (id: string) => {
    setMsg("");
    ipc.undoRun(id).then((m) => { if (m) setMsg(m); load(); }).catch((e) => setMsg(String(e)));
  };
  const open = list.filter((e) => !e.undone);
  return (
    <Card title="Undo" icon="refresh">
      <p className="muted small">Changes {ai()} made that can be put back: files, document text, spreadsheet cells, Dark Mode and volume. You can also say “undo that”.</p>
      {open.length === 0 ? <p className="muted small">Nothing to undo.</p> : (
        <ul className="list">
          {open.slice(0, 8).map((e) => (
            <li key={e.id} style={{ display: "flex", justifyContent: "space-between", gap: 8, padding: "4px 0" }}>
              <span className="small">{e.title}</span>
              <button type="button" className="ghost" onClick={() => undo(e.id)}>Undo</button>
            </li>
          ))}
        </ul>
      )}
      {msg && <p className="muted small">{msg}</p>}
    </Card>
  );
}

/** M104: Nexo speaks up — morning briefing, meeting heads-ups, weekly summary. */
function BriefingsCard() {
  const [p, setP] = useState<BriefingPrefs | null>(null);
  const [err, setErr] = useState("");
  const [sent, setSent] = useState("");
  useEffect(() => { void ipc.briefingGet().then((v) => v && setP(v)).catch(() => undefined); }, []);
  const set = (patch: Partial<BriefingPrefs>) => {
    if (!p) return;
    setErr("");
    const next = { ...p, ...patch };
    setP(next);
    ipc.briefingSet(next).then((v) => v && setP(v)).catch((e) => setErr(String(e)));
  };
  const now = (kind: "morning" | "weekly") => {
    setSent("");
    ipc.briefingNow(kind).then(() => setSent(kind === "weekly" ? "Weekly summary sent to the orb." : "Briefing sent to the orb.")).catch((e) => setErr(String(e)));
  };
  const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  return (
    <Card title="Briefings" icon="bell">
      <label className="inline-switch">Morning briefing
        <Toggle on={!!p?.morning} disabled={!p} onChange={(v) => set({ morning: v })} label="Morning briefing" />
      </label>
      {p?.morning && (
        <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
          <input className="field" type="time" aria-label="Briefing time" value={p.morningTime} onChange={(e) => set({ morningTime: e.target.value })} />
          <select className="field" aria-label="Briefing days" value={p.morningDays} onChange={(e) => set({ morningDays: e.target.value as BriefingPrefs["morningDays"] })}>
            <option value="weekdays">Weekdays</option>
            <option value="daily">Every day</option>
          </select>
        </div>
      )}
      <label className="inline-switch">Meeting heads-ups
        <Toggle on={!!p?.headsUp} disabled={!p} onChange={(v) => set({ headsUp: v })} label="Meeting heads-ups" />
      </label>
      {p?.headsUp && (
        <label className="muted small" style={{ display: "flex", gap: 6, alignItems: "center" }}>
          Minutes before
          <input className="field" type="number" min={1} max={60} style={{ width: 70 }} value={p.headsUpMinutes} onChange={(e) => set({ headsUpMinutes: Number(e.target.value) || 10 })} />
        </label>
      )}
      <label className="inline-switch">Weekly summary
        <Toggle on={!!p?.weekly} disabled={!p} onChange={(v) => set({ weekly: v })} label="Weekly summary" />
      </label>
      {p?.weekly && (
        <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
          <select className="field" aria-label="Summary day" value={p.weeklyDay} onChange={(e) => set({ weeklyDay: Number(e.target.value) })}>
            {days.map((d, i) => <option key={d} value={i}>{d}</option>)}
          </select>
          <input className="field" type="time" aria-label="Summary time" value={p.weeklyTime} onChange={(e) => set({ weeklyTime: e.target.value })} />
        </div>
      )}
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginTop: 6 }}>
        <button type="button" className="secondary" disabled={!p} onClick={() => now("morning")}>Brief me now</button>
        <button type="button" className="secondary" disabled={!p} onClick={() => now("weekly")}>Summarise my week</button>
      </div>
      <p className="muted small">{ai()} reads your Mac Calendar (including synced Google or Outlook calendars), Today's Focus, reminders and this week's activity on this computer, then speaks in the orb. Heads-ups also show a notification.</p>
      {sent && <p className="muted small">{sent}</p>}
      {err && <p className="chat-error">{err}</p>}
    </Card>
  );
}

/** M98: "Hey Nexo" — off by default; on-device listening for the wake phrase only. */
function WakeWordSwitch() {
  const [w, setW] = useState<WakeStatus | null>(null);
  const [voice] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const [err, setErr] = useState("");
  useEffect(() => { void ipc.wakeStatus().then(setW).catch(() => undefined); }, []);
  const set = (on: boolean) => {
    setErr("");
    ipc.wakeSet(on, voice.listenLocale).then((v) => v && setW(v)).catch((e) => setErr(String(e)));
  };
  return (
    <>
      <label className="inline-switch">Wake word: “Hey {ai()}”
        <Toggle on={!!w?.enabled} disabled={!w || !w.available} onChange={set} label={`Wake word: Hey ${ai()}`} />
      </label>
      <p className="muted small">
        {!w
          ? "This is in the desktop app."
          : w.reason
            ? w.reason
            : w.enabled
              ? `Say “Hey ${ai()}”, “OK ${ai()}” or “Wake up ${ai()}” any time, even with this window minimised. Speech is recognised on this Mac only; nothing is kept unless it's the wake phrase.`
              : `Turn on to call ${ai()} by voice. It listens on this Mac only, for the wake phrase only.`}
      </p>
      {err && <p className="chat-error">{err}</p>}
    </>
  );
}

const PALETTES: { id: AccentPalette; label: string; dark: [string, string]; light: [string, string] }[] = [
  { id: "classic", label: "Nexonic Violet & Orange", dark: ["#8b5cf6", "#f97316"], light: ["#4f46e5", "#f97316"] },
  { id: "cyan", label: "Cyan & Amber", dark: ["#00dec6", "#ffb568"], light: ["#0ea5e9", "#f59e0b"] },
  { id: "aurora", label: "Aurora Emerald & Coral", dark: ["#34d399", "#fb923c"], light: ["#059669", "#ea580c"] },
  { id: "cobalt", label: "Cobalt Blue & Gold", dark: ["#60a5fa", "#fbbf24"], light: ["#2563eb", "#d97706"] },
  { id: "violet", label: "Violet & Rose", dark: ["#a78bfa", "#f472b6"], light: ["#7c3aed", "#e11d48"] },
];

const MOTION_OPTIONS: { id: MotionLevel; label: string }[] = [
  { id: "off", label: "Off" },
  { id: "minimal", label: "Minimal" },
  { id: "balanced", label: "Balanced" },
  { id: "cinematic", label: "Cinematic" },
];

function SettingsScreen({ ctx }: { ctx: ScreenCtx }) {
  const [name, setName] = useState(ctx.profile.userName);
  const [aiName, setAiName] = useState(ctx.profile.assistantName ?? "");
  const [title, setTitle] = useState(ctx.profile.workspaceTitle);
  const [defaultMode, setDefaultMode] = useState<Personalization["defaultMode"]>(ctx.profile.defaultMode);
  const [busy, setBusy] = useState(false);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setName(ctx.profile.userName);
    setTitle(ctx.profile.workspaceTitle);
    setDefaultMode(ctx.profile.defaultMode);
    setAiName(ctx.profile.assistantName ?? "");
  }, [ctx.profile.userName, ctx.profile.workspaceTitle, ctx.profile.defaultMode, ctx.profile.assistantName]);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setSavedMsg(null);
    try {
      const saved = await ctx.onSaveProfile({ ...ctx.profile, userName: name, assistantName: aiName, workspaceTitle: title, defaultMode });
      setName(saved.userName);
      setAiName(saved.assistantName);
      setTitle(saved.workspaceTitle);
      setDefaultMode(saved.defaultMode);
      setSavedMsg("Saved workspace & profile");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const setAccent = async (accent: AccentPalette) => {
    setBusy(true);
    setError(null);
    setSavedMsg(null);
    try {
      await ctx.onSaveProfile({ ...ctx.profile, accent });
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const reset = async () => {
    setBusy(true);
    setError(null);
    setSavedMsg(null);
    try {
      const out = await ctx.onResetProfile();
      setName(out.userName);
      setAiName(out.assistantName);
      setTitle(out.workspaceTitle);
      setDefaultMode(out.defaultMode);
      setSavedMsg("Restored defaults");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const links: { s: Screen; text: string }[] = [
    { s: "voice", text: "Voice Studio" }, { s: "intelligence", text: "Intelligence Center" }, { s: "privacy", text: "Privacy & Permissions" },
    { s: "personality", text: "Personality Studio" }, { s: "onboarding", text: "Run the welcome again" }, { s: "licensing", text: "Licensing & Account" },
  ];
  return (
    <Page id="settings">
      <div className="page-grid">
        <Card title="Workspace & profile" icon="user">
          <form className="profile-form" onSubmit={save}>
            <div className="profile-row">
              <label className="profile-field">
                Your name
                <input
                  className="field"
                  maxLength={40}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder={`How ${ai()} addresses you`}
                />
              </label>
              <label className="profile-field">
                Workspace title
                <input
                  className="field"
                  maxLength={48}
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  placeholder="My Intelligence Environment"
                />
              </label>
            </div>
            <label className="profile-field">
              Assistant name
              <input
                className="field"
                maxLength={24}
                value={aiName}
                onChange={(e) => setAiName(e.target.value)}
                placeholder="Nexo"
                aria-describedby="ai-name-help"
              />
              <small id="ai-name-help" className="muted">What you call your assistant. It answers to this name and uses it for itself.</small>
            </label>
            <label className="profile-field">
              Launch workspace mode
              <select
                className="field"
                value={defaultMode}
                onChange={(e) => setDefaultMode(e.target.value as Personalization["defaultMode"])}
              >
                {ctx.modes.map((m) => (
                  <option key={m.id} value={m.id}>{m.label}</option>
                ))}
              </select>
            </label>
            <div className="profile-actions">
              <button type="submit" className="primary-btn" disabled={busy}>Save profile</button>
              <button type="button" className="secondary" disabled={busy} onClick={reset}>Reset defaults</button>
              {savedMsg && <span className="sug-note">{savedMsg}</span>}
            </div>
            {error && <p className="skill-err">{error}</p>}
          </form>
          <p className="muted small">Stored encrypted on this device. {ai()} addresses you by name when set.</p>
        </Card>
        <Card title="Appearance & motion" icon={ctx.theme === "dark" ? "moon" : "sun"}>
          <label className="inline-switch">Dark theme<Toggle on={ctx.theme === "dark"} onChange={ctx.onTheme} label="Dark theme" /></label>
          <div className="motion-row">
            <span className="muted small">Accent palette</span>
            <div className="palette-grid" role="group" aria-label="Accent palette">
              {PALETTES.map((p) => {
                const pair = ctx.theme === "dark" ? p.dark : p.light;
                return (
                  <button
                    key={p.id}
                    type="button"
                    className={`palette-opt ${ctx.profile.accent === p.id ? "on" : ""}`}
                    aria-pressed={ctx.profile.accent === p.id}
                    disabled={busy}
                    onClick={() => setAccent(p.id)}
                  >
                    <span className="palette-dots" aria-hidden="true">
                      <i style={{ background: pair[0] }} />
                      <i style={{ background: pair[1] }} />
                    </span>
                    <span>{p.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
          <div className="motion-row">
            <span className="muted small">Core motion intensity</span>
            <div className="seg" role="group" aria-label="Core motion intensity">
              {MOTION_OPTIONS.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  className={ctx.motion === m.id ? "on" : ""}
                  aria-pressed={ctx.motion === m.id}
                  onClick={() => ctx.onMotion(m.id)}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </div>
          <p className="muted small">Reduced motion follows your system accessibility preferences.</p>
        </Card>
        <BackgroundCard />
        <BriefingsCard />
        <UndoCard />
        {/Android/i.test(navigator.userAgent) ? <PhoneClientCard /> : <PhoneCard />}
        <KnowledgeCard />
        <Suspense fallback={null}>
          <EmailAccountCard />
        </Suspense>
        <Suspense fallback={null}>
          <McpCard />
        </Suspense>
        <Suspense fallback={null}>
          <ConnectorsCard />
        </Suspense>
        <Card title="More settings" icon="settings">
          <ul className="link-list">{links.map((l) => <li key={l.s}><button className="link" onClick={() => ctx.go(l.s)}>{l.text}</button></li>)}</ul>
        </Card>
      </div>
      <div className="embed">{ctx.aboutPage}</div>
    </Page>
  );
}

function OnboardingScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted } = usePerm(ctx);
  const [styleCustom, setStyleCustom] = useState(false);
  useEffect(() => {
    let alive = true;
    const apply = (raw: string | null) => {
      if (!alive || !raw) return;
      try {
        const parsed = JSON.parse(raw) as Partial<Record<"Nexo" | "Sharee" | "Core", Partial<Style>>> & Partial<Style>;
        const p = parsed.Nexo ?? parsed.Sharee ?? parsed.Core ?? parsed;
        const customized = !!p.notes?.trim()
          || (p.formality !== undefined && p.formality !== STYLE_DEFAULT.formality)
          || (p.humour !== undefined && p.humour !== STYLE_DEFAULT.humour)
          || (p.length !== undefined && p.length !== STYLE_DEFAULT.length)
          || (p.language !== undefined && p.language !== STYLE_DEFAULT.language);
        setStyleCustom(customized);
      } catch {
        /* ignore malformed personality prefs */
      }
    };
    if (inDesktop()) {
      void ipc.kvGet(STYLE_KEY).then(apply).catch(() => undefined);
    } else {
      try { apply(localStorage.getItem(`nexonic:${STYLE_KEY}`)); } catch { /* ignore */ }
    }
    return () => { alive = false; };
  }, []);
  const steps: { title: string; text: string; done: boolean; go: () => void; action: string }[] = [
    { title: "Choose a brain", text: "The free brain on this computer works offline; OpenRouter free models or your own keys add cloud brains.", done: !!ctx.brain?.ready, go: () => ctx.go("intelligence"), action: "Intelligence" },
    { title: `Give ${ai()} a voice`, text: "Download the compact offline human voice pack (~404 MB) or add an ElevenLabs or OpenAI key in Voice Studio.", done: !!ctx.voiceStatus?.[ctx.voicePrefs.engine].available, go: () => ctx.go("voice"), action: "Voice Studio" },
    { title: `Let ${ai()} hear you`, text: "Turn on the microphone; speech is recognised on this computer only.", done: granted("Microphone"), go: () => ctx.go("awareness"), action: "Awareness" },
    { title: "Remember conversations", text: `Optional: ${ai()} keeps what you talk about, encrypted on this computer.`, done: !!ctx.memConsent, go: () => ctx.go("memory"), action: "Memory Studio" },
    { title: `Customise ${ai()}'s style`, text: "Optional: tune tone, humour, reply length, and English/Urdu phrasing.", done: styleCustom, go: () => ctx.go("personality"), action: "Personality" },
  ];
  const done = steps.filter((s) => s.done).length;
  return (
    <Page id="onboarding" actions={<button className="primary-btn" onClick={ctx.goLive}><Icon name="play" size={13} />Start Nexonic AI</button>}>
      <div className="welcome">
        <div className="welcome-ring" style={{ ["--p" as string]: done / steps.length }}><b>{done}/{steps.length}</b><small>set up</small></div>
        <div><h3>Welcome to Nexonic AI</h3><p className="muted">{ai()} — autonomous on-device intelligence built around you. A few steps and everything is ready.</p></div>
      </div>
      <ol className="onboard">
        {steps.map((s) => (
          <li key={s.title} className={s.done ? "done" : ""}>
            <span className="onboard-mark">{s.done ? <Icon name="check" size={14} /> : null}</span>
            <div><b>{s.title}</b><small>{s.text}</small></div>
            <button className="secondary" onClick={s.go}>{s.done ? "Change" : s.action}</button>
          </li>
        ))}
      </ol>
    </Page>
  );
}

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

function LicensingScreen({ ctx }: { ctx: ScreenCtx }) {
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

/** The page for a screen (Presence, Group Conversation and Your World are the home stage). */
export function ScreenView({ screen, ctx }: { screen: Screen; ctx: ScreenCtx }) {
  const body = useMemo(() => screen, [screen]);
  switch (body) {
    case "nexo": return <NexoScreen ctx={ctx} />;
    case "hub": return <HubScreen ctx={ctx} />;
    case "memory": return <MemoryScreen ctx={ctx} />;
    case "collective": return <CollectiveScreen ctx={ctx} />;
    case "evolution": return <EvolutionScreen ctx={ctx} />;
    case "activity": return <ActivityScreen ctx={ctx} />;
    case "computer": return <ComputerScreen ctx={ctx} />;
    case "awareness": return <AwarenessScreen ctx={ctx} />;
    case "voice": return <Page id="voice"><div className="embed">{ctx.voicePage}</div></Page>;
    case "personality": return <PersonalityScreen ctx={ctx} />;
    case "intelligence": return <Page id="intelligence"><div className="embed">{ctx.intelPage}</div></Page>;
    case "privacy": return <PrivacyScreen ctx={ctx} />;
    case "ambient": return <AmbientScreen ctx={ctx} />;
    case "settings": return <SettingsScreen ctx={ctx} />;
    case "onboarding": return <OnboardingScreen ctx={ctx} />;
    case "licensing": return <LicensingScreen ctx={ctx} />;
    default: return null;
  }
}
