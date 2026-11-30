/** Every screen of the design coverage matrix as a page of its own.
 *  Real data only: where a feature is not built yet the page says so, and
 *  nothing pretends to work. */

import { Fragment, useEffect, useMemo, useState, type FormEvent, type ReactNode } from "react";
import type { MotionLevel } from "@nexonic/design-system";
import { Icon, type IconName } from "../components/Icon";
import { describeStep } from "../components/ActionChip";
import { capabilityLabel, formatBytes, inDesktop, ipc, type AccentPalette, type AccountProfile, type BackgroundSettings, type FineTuneStatus, type HardeningStatus, type Learned, type LearnedSuggestion, type BrainStatus, type Capability, type LicenseTier, type LicensingStatus, type MemorySummary, type MemoryView, type MutualState, type PermissionsView, type Personalization, type ProactiveState, type SkillsState, type SystemInfo, type VoiceStatus, type WorkflowPreset, type WorkflowReport, type WorkflowStep } from "../lib/ipc";
import type { Turn } from "../lib/conversation";
import type { VoicePrefs } from "../lib/voice";
import { describe as describeRoutine, type Repeat, type Routine } from "../lib/routines";
import { SCREENS, screenInfo, type Mode, type Screen } from "./meta";
import "./screens.css";

export { SCREENS, screenInfo, type Mode, type Screen };
type Agent = "Sharee" | "Nexa";

export interface ScreenCtx {
  go: (s: Screen) => void;
  sys: SystemInfo | null;
  perms: PermissionsView | null;
  setPerms: (p: PermissionsView | null) => void;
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
  talkTo: (agent: Agent | "both", topic?: string) => void;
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
  avatarsReady: boolean;
  // Pieces that live in App (rendered inline on their screen).
  face: (agent: Agent) => ReactNode;
  focusPanel: ReactNode;
  voicePage: ReactNode;
  intelPage: ReactNode;
  memoryReview: ReactNode;
  aboutPage: ReactNode;
  openAvatars: () => void;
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
  const set = (c: Capability, on: boolean) => void ipc.setPermission(c, on).then(ctx.setPerms);
  return { granted, set };
}

/** Every memory the user can see, for counts and lists (on the Mac; empty in the browser preview). */
function useAllMemories(limit = 500) {
  const [all, setAll] = useState<MemoryView[] | null>(null);
  useEffect(() => { void ipc.memoriesRecent(limit).then((m) => setAll(m ?? [])); }, [limit]);
  return all;
}

const PERSONA: Record<Agent, { role: string; traits: string[]; speaks: string; colour: string }> = {
  Sharee: {
    role: "Leads the conversation: you talk to him first.",
    traits: ["Calm", "Composed", "Precise", "Analytical", "Technical", "Creative"],
    speaks: "Short, clear spoken sentences; plain about what he is unsure of; everyday English or Pakistani Urdu.",
    colour: "sharee",
  },
  Nexa: {
    role: "Listens to every conversation and joins in with her own view.",
    traits: ["Warm", "Loving", "Charming", "Expressive", "Creative", "Sharp"],
    speaks: "One to four warm sentences, a smile in her voice; may gently disagree with Sharee.",
    colour: "nexa",
  },
};

/* ------------------------------------------------------------- screens */

function AgentScreen({ ctx, agent }: { ctx: ScreenCtx; agent: Agent }) {
  const p = PERSONA[agent];
  const key = agent.toLowerCase() as "sharee" | "nexa";
  const all = useAllMemories();
  const own = (all ?? []).filter((m) => m.domain === key);
  const shared = (all ?? []).filter((m) => m.domain === "collective");
  const said = ctx.turns.filter((t) => t.who === agent && t.text.trim());
  const engine = ctx.voicePrefs.engine;
  const voiceReady = !!ctx.voiceStatus?.[engine].available;
  const { granted } = usePerm(ctx);
  return (
    <Page id={key} actions={<button className="primary-btn" onClick={() => ctx.talkTo(agent)}><Icon name="mic" size={14} />Talk to {agent}</button>}>
      <div className={`agent-hero ${p.colour}`}>
        <div className="agent-face">{ctx.face(agent)}</div>
        <div className="agent-info">
          <h3>{agent.toUpperCase()}</h3>
          <p className="lead">{p.role}</p>
          <div className="chips">{p.traits.map((t) => <span key={t} className="chip-tag">{t}</span>)}</div>
          <p className="muted">{p.speaks}</p>
          <dl className="facts">
            <dt>Brain</dt><dd>{ctx.brain?.ready ? ctx.brainName : "No brain chosen yet"}</dd>
            <dt>Voice</dt><dd>{voiceReady ? (engine === "local" ? "On-device human voice" : engine === "openai" ? "OpenAI voice" : "ElevenLabs voice") : "Text only · set up voice in Voice Studio"}</dd>
            {agent === "Nexa" && <><dt>Joins in</dt><dd>{granted("InterAgentCommunication") ? "Yes, when she has her own view" : "Off · turn on in Personality Studio"}</dd></>}
          </dl>
        </div>
      </div>
      <div className="page-grid">
        <Card title={`${agent}'s private memory`} icon="memory" meta={all === null ? "…" : `${own.length} notes`}>
          {own.length === 0
            ? <p className="muted">{inDesktop() ? `Nothing yet. ${agent === "Nexa" ? "She keeps notes of what she hears" : "He keeps notes of his replies"} when "Remember conversations" is on.` : "Memories live in the Mac app."}</p>
            : <ul className="list">{own.slice(0, 6).map((m) => <li key={m.id}><span>{m.text}</span><small>{ago(m.createdAt)}</small></li>)}</ul>}
          <button className="link" onClick={() => ctx.go("memory")}>Open Memory Studio</button>
        </Card>
        <Card title="Shared with both" icon="layers" meta={all === null ? "…" : `${shared.length} notes`}>
          <p className="muted">What you told them goes to shared memory; each keeps their own replies private. Neither can read the other's private notes.</p>
        </Card>
        <Card title="In this session" icon="users" meta={`${said.length} ${said.length === 1 ? "reply" : "replies"}`}>
          {said.length === 0
            ? <p className="muted">{agent} hasn't said anything yet this session.</p>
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
        <Stat label="Sharee's" value={all ? count("sharee") : "—"} />
        <Stat label="Nexa's" value={all ? count("nexa") : "—"} />
        <Stat label="Storage" value={ctx.memoryInfo ? (ctx.memoryInfo.encrypted ? "Encrypted" : "Temporary") : "—"} note={ctx.memoryInfo?.persistent ? "SQLite, key in Keychain" : undefined} />
      </div>
      <div className="embed">{ctx.memoryReview}</div>
    </Page>
  );
}

function CollectiveScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const senses = (["Camera", "Microphone", "Screen", "FilesAndFolders", "WebsiteContext"] as Capability[]).filter(granted);
  const nodes: { name: string; icon: IconName; state: "live" | "partial" | "planned" | "off"; text: string }[] = [
    { name: "Reasoning", icon: "spark", state: ctx.brain?.ready ? "live" : "off", text: ctx.brain?.ready ? `Thinks with ${ctx.brainName}.` : "No brain chosen yet." },
    { name: "Perception", icon: "camera", state: senses.length ? "live" : "off", text: senses.length ? `Can use: ${senses.map((c) => capabilityLabel[c]).join(", ")} (only when you ask).` : "Every sense is off." },
    { name: "Memory", icon: "memory", state: ctx.memoryInfo?.encrypted ? "live" : "partial", text: `${ctx.memoryInfo?.userVisible ?? 0} notes, encrypted on this Mac; recall by meaning.` },
    { name: "Planning", icon: "target", state: "partial", text: "Today's Focus holds your tasks; they don't plan on their own yet." },
    { name: "Learning", icon: "evolution", state: "partial", text: "Old notes are folded into short ones by the brain on this Mac. Skill learning comes later." },
    { name: "Action", icon: "play", state: granted("ComputerAutomation") ? "live" : "off", text: granted("ComputerAutomation") ? "Opens apps, websites, files and folders, types text, presses keys and clicks buttons or menu items when you ask; Sharee asks you first, every time." : "Computer automation is off. Turn it on in Computer Control to let them open things for you." },
  ];
  return (
    <Page id="collective">
      <div className="page-grid">
        <Card title="How they talk to you" icon="users" wide>
          <ol className="steps">
            <li><b>Sharee answers first.</b> Every message goes to him unless you name Nexa.</li>
            <li><b>Nexa listens to everything.</b> She keeps her own notes of what she hears (with "Remember conversations" on).</li>
            <li><b>Nexa joins in</b> when she has her own point of view, a caring thought or something Sharee missed; otherwise she stays quiet.</li>
            <li><b>Ask both</b> by saying "both" or "dono", or naming them both.</li>
          </ol>
          <label className="inline-switch">Let Nexa join in (Agent-to-agent talk)
            <Toggle on={granted("InterAgentCommunication")} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("InterAgentCommunication", v)} label="Let Nexa join in" />
          </label>
        </Card>
        {nodes.map((n) => (
          <Card key={n.name} title={n.name} icon={n.icon} meta={<Tag kind={n.state}>{n.state === "live" ? "Active" : n.state === "partial" ? "Partly" : n.state === "planned" ? "Planned" : "Off"}</Tag>}>
            <p className="muted">{n.text}</p>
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
  }).then(() => ctx.log("evolution", id ? "Forgot one thing they learned" : "Forgot everything they learned"));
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
      <Card title="What they learned about you" icon="evolution" meta={<Tag kind={on ? "live" : "off"}>{on ? "Learning" : "Off"}</Tag>} wide>
        <label className="inline-switch">Learn from our conversations (on this Mac)
          <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("AutomaticMemoryLearning", v)} label="Learn from our conversations" />
        </label>
        <p className="muted small">Every few messages, the brain on this Mac notes lasting things you said about yourself: preferences, routines, goals, people and places. Nothing leaves your Mac for this. Sharee and Nexa use what is listed here; delete anything you don't want them to know.</p>
        {items === null ? null : items.length === 0
          ? <p className="muted">{inDesktop() ? (on ? "Nothing yet. Talk with them for a while." : "Nothing learned. Turn learning on to start.") : "This list lives in the Mac app."}</p>
          : <>
              <ul className="list learned-list">{[...items].reverse().map((l) => (
                <li key={l.id}><span>{l.text}</span><small>{ago(l.at)}</small>
                  <button className="icon-btn" aria-label={`Forget: ${l.text}`} onClick={() => forget(l.id)}><Icon name="x" size={12} /></button></li>
              ))}</ul>
              <button className="link" onClick={() => forget()}>Forget everything they learned</button>
            </>}
      </Card>
      <Card title="Suggested routines & style" icon="target" meta={<Tag kind={sugs && sugs.length > 0 ? "live" : "off"}>{sugs ? `${sugs.length} pending` : "—"}</Tag>} wide>
        <p className="muted small">When the brain on this Mac notices a repeatable routine (M36) or a speaking-style preference (M35), it proposes it here. Nothing changes unless you accept it.</p>
        {sugs === null ? null : sugs.length === 0
          ? <p className="muted">{inDesktop() ? (on ? "No pending suggestions yet." : "Turn learning on above to spot habits and style preferences.") : "Suggestions appear here in the Mac app."}</p>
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
  const [agent, setAgent] = useState<"both" | "Sharee" | "Nexa">("both");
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
      setErr("Custom skills save to your encrypted Mac vault in the desktop app.");
      return;
    }
    void ipc.skillsCreate(agent, name, triggers, steps).then((s) => {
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
      <label className="inline-switch">Suggest reusable skills automatically (on this Mac)
        <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("AutomaticSkillAcquisition", v)} label="Suggest reusable skills automatically" />
      </label>
      <p className="muted small">Every few messages, the brain on this Mac can propose a repeatable workflow or domain skill you taught them. Proposals wait here until you approve them, or you can teach a skill manually.</p>

      {pending.length > 0 && (
        <>
          <h4 className="section-h">Pending approval</h4>
          <ul className="list suggestion-list">
            {[...pending].reverse().map((p) => (
              <li key={p.id}>
                <Tag kind="partial">{p.agent === "both" ? "Both" : p.agent}</Tag>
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
          <div className="seg" role="radiogroup" aria-label="Skill applies to">
            <button type="button" role="radio" aria-checked={agent === "both"} className={agent === "both" ? "on" : ""} onClick={() => setAgent("both")}>Sharee &amp; Nexa</button>
            <button type="button" role="radio" aria-checked={agent === "Sharee"} className={agent === "Sharee" ? "on" : ""} onClick={() => setAgent("Sharee")}>Sharee</button>
            <button type="button" role="radio" aria-checked={agent === "Nexa"} className={agent === "Nexa" ? "on" : ""} onClick={() => setAgent("Nexa")}>Nexa</button>
          </div>
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} maxLength={60}
            placeholder="Skill name (e.g. Rust PR Checklist)" aria-label="Skill name" />
          <input className="field" value={triggers} onChange={(e) => setTriggers(e.target.value)} maxLength={120}
            placeholder="Trigger keywords, comma-separated (leave blank for general)" aria-label="Trigger keywords" />
          <textarea className="field skill-steps" value={steps} onChange={(e) => setSteps(e.target.value)} maxLength={320}
            placeholder="Concise steps Sharee or Nexa should follow when this skill applies…" aria-label="Skill steps" />
          <div className="row-actions">
            <button className="primary-btn" type="submit" disabled={name.trim().length < 3 || steps.trim().length < 10}>Save skill</button>
          </div>
        </form>
      )}

      {skills === null ? null : active.length === 0
        ? <p className="muted">{inDesktop() ? (on ? "No active skills yet. Talk with them or click Teach a skill." : "No active skills yet. Turn Skill acquisition on above or teach one manually.") : "Acquired skills live in your Mac vault in the desktop app."}</p>
        : (
          <ul className="routine-list skill-list">
            {[...active].reverse().map((s) => (
              <li key={s.id} className={s.enabled ? undefined : "off"}>
                <Icon name="spark" size={15} />
                <div>
                  <b>{s.name}</b>
                  <small>{s.agent === "both" ? "Sharee & Nexa" : s.agent} · {s.triggers.length > 0 ? `triggers: ${s.triggers.join(", ")}` : "general"} · {s.steps}</small>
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

function MutualCard({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const on = granted("InterAgentCommunication");
  const [mutual, setMutual] = useState<MutualState | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    let gone = false;
    const refresh = () => {
      void ipc.mutualState().then((s) => {
        if (!gone) setMutual(s ?? { active: [], pending: [] });
      });
    };
    refresh();
    if (!inDesktop()) return () => { gone = true; };
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen("mutual-changed", refresh).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, []);

  const reflect = () => {
    setNote("");
    setErr("");
    if (!inDesktop()) {
      setNote("Mutual reflection runs on your Mac over shared exchanges in the desktop app.");
      return;
    }
    if (!on) {
      setErr("Turn on Sharee & Nexa mutual learning above first.");
      return;
    }
    setBusy(true);
    void ipc.mutualReflect().then((res) => {
      if (!res) return;
      setMutual(res.state);
      if (res.status === "added") {
        setNote("New mutual insight proposed below for your approval.");
        ctx.log("evolution", "Sharee & Nexa proposed a mutual learning insight");
      } else if (res.status === "none") {
        setNote("Reflected together — no distinct new takeaway right now.");
      } else if (res.status === "no_context") {
        setNote("Have a shared conversation with both Sharee and Nexa first.");
      } else if (res.status === "no_brain") {
        setNote("The brain on this Mac is busy or not installed right now.");
      }
    }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };

  const approve = (id: string, insight: string) => {
    setErr("");
    setNote("");
    void ipc.mutualApprove(id).then((s) => {
      if (s) setMutual(s);
      setNote("Approved mutual lesson.");
      ctx.log("evolution", `Approved mutual lesson: ${insight}`);
    }).catch((e) => setErr(String(e)));
  };

  const dismiss = (id: string) => {
    setErr("");
    void ipc.mutualDismiss(id).then((s) => {
      if (s) setMutual(s);
    }).catch((e) => setErr(String(e)));
  };

  const toggle = (id: string, enabled: boolean) => {
    setErr("");
    void ipc.mutualToggle(id, enabled).then((s) => {
      if (s) setMutual(s);
    }).catch((e) => setErr(String(e)));
  };

  const remove = (id: string) => {
    setErr("");
    void ipc.mutualDelete(id).then((s) => {
      if (s) setMutual(s);
    }).catch((e) => setErr(String(e)));
  };

  const pending = mutual?.pending ?? [];
  const active = mutual?.active ?? [];

  return (
    <Card title="Mutual learning" icon="users" meta={<Tag kind={on ? "live" : "off"}>{on ? `${active.length} lessons` : "Off"}</Tag>} wide>
      <div className="proactive-bar">
        <label className="inline-switch">Sharee &amp; Nexa learn from each other (Agent-to-agent talk)
          <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("InterAgentCommunication", v)} label="Mutual learning" />
        </label>
        <button type="button" className="secondary" disabled={busy} onClick={reflect}>
          <Icon name="refresh" size={13} />{busy ? "Reflecting…" : "Reflect together"}
        </button>
      </div>
      <p className="muted small">After shared turns, Sharee and Nexa can propose lessons from each other&apos;s strengths strictly on this Mac without ever touching private or confidential memories. Proposals activate only after your approval.</p>

      {pending.length > 0 && (
        <>
          <h4 className="section-h">Pending approval</h4>
          <ul className="list suggestion-list">
            {[...pending].reverse().map((p) => (
              <li key={p.id}>
                <Tag kind="partial">{p.fromAgent} → {p.toAgent === "both" ? "Both" : p.toAgent}</Tag>
                <div className="sug-copy"><b>{p.insight}</b></div>
                <button className="primary-btn" onClick={() => approve(p.id, p.insight)}>Approve</button>
                <button className="icon-btn" aria-label={`Dismiss: ${p.insight}`} onClick={() => dismiss(p.id)}><Icon name="x" size={12} /></button>
              </li>
            ))}
          </ul>
        </>
      )}

      {mutual === null ? null : active.length === 0
        ? <p className="muted">{inDesktop() ? (on ? "No active mutual lessons yet. Talk with both Sharee & Nexa or click Reflect together." : "Turn Agent-to-agent talk on above so Sharee and Nexa can reflect together.") : "Shared lessons between Sharee and Nexa live in your Mac vault."}</p>
        : (
          <ul className="routine-list skill-list">
            {[...active].reverse().map((l) => (
              <li key={l.id} className={l.enabled ? undefined : "off"}>
                <Icon name="users" size={15} />
                <div>
                  <b>{l.insight}</b>
                  <small>Learned from {l.fromAgent} → {l.toAgent === "both" ? "Sharee & Nexa" : l.toAgent}</small>
                </div>
                <Tag kind="live">Active</Tag>
                <Toggle on={l.enabled} onChange={(v) => toggle(l.id, v)} label={`Toggle ${l.insight}`} />
                <button className="icon-btn" aria-label={`Delete mutual lesson: ${l.insight}`} onClick={() => remove(l.id)}><Icon name="x" size={12} /></button>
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
      setNote("Dataset curation and GGUF tuning run locally inside the Mac app.");
      return;
    }
    setBusy(true);
    void ipc.finetuneBuildDataset().then((s) => {
      if (!s) return;
      setSt(s);
      setNote(`Prepared ${s.breakdown.total} training examples on your Mac (excluded ${s.breakdown.skippedConfidential} confidential items).`);
      ctx.log("evolution", `Prepared ${s.breakdown.total} private fine-tuning examples`);
    }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };

  const runTraining = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setNote("Local fine-tuning runs on your Apple Silicon Mac in the desktop app.");
      return;
    }
    setBusy(true);
    void ipc.finetuneRun().then((s) => {
      if (s) setSt(s);
      setNote("Local fine-tuning started cleanly on this Mac.");
      ctx.log("evolution", "Started local GGUF fine-tuning");
    }).catch((e) => setErr(String(e))).finally(() => setBusy(false));
  };

  const attachAdapter = () => {
    setErr("");
    setNote("");
    if (!inDesktop()) {
      setNote("Attaching a local GGUF LoRA adapter works in the Mac app.");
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
    <Card title="Local fine-tuning" icon="memory" meta={<Tag kind={st?.adapterEnabled ? "live" : st?.trainerAvailable ? "partial" : "off"}>{st?.adapterEnabled ? "Adapted" : st?.trainerAvailable ? "Trainer ready" : inDesktop() ? "Dataset mode" : "Mac app"}</Tag>} wide>
      <p className="muted small">Adapt the on-device Qwen3.5 brain privately to your Personality, learned facts, approved skills, and mutual lessons — strictly excluding private and confidential secrets.</p>
      <div className="stats">
        <Stat label="Curated samples" value={inDesktop() ? total : "—"} note={bd ? `${bd.styles} style · ${bd.facts} facts · ${bd.skills} skills · ${bd.mutual} mutual · ${bd.memories} shared` : "Requires Mac vault"} />
        <Stat label="Trainer" value={st?.trainerAvailable ? "Ready" : "Optional"} note={st?.trainerAvailable ? "llama-finetune detected" : "Dataset JSONL / ChatML ready"} />
        <Stat label="Base model" value={st?.baseModelInstalled ? "Installed" : "—"} note={st?.baseModelInstalled ? "Qwen3.5 on this Mac" : "Local GGUF in Mac app"} />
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
    ["M38", "Mutual learning", "Started: Sharee & Nexa reflect on shared exchanges with strict memory isolation and approve-before-use lessons."],
    ["M39", "Local fine-tuning", "Started: curated private dataset (ChatML & JSONL), local llama-finetune orchestration, and GGUF LoRA loading."],
  ];
  return (
    <Page id="evolution">
      <div className="page-grid">
        <LearnedCard ctx={ctx} />
        <SkillsCard ctx={ctx} />
        <MutualCard ctx={ctx} />
        <FineTuneCard ctx={ctx} />
        <Card title="Learning today" icon="evolution" meta={<Tag kind="live">Active</Tag>} wide>
          <ul className="checks">
            <li><Icon name="check" size={14} />Remember what you ask them to ("remember that …"), always.</li>
            <li><Icon name="check" size={14} />Remember conversations when you turn it on ({ctx.memConsent ? "on" : "off now"}).</li>
            <li><Icon name="check" size={14} />Recall by meaning, not just matching words (on this Mac).</li>
            <li><Icon name="check" size={14} />Fold old notes into a few short ones once an area passes 60 notes (brain on this Mac only).</li>
            <li><Icon name="check" size={14} />Nexa keeps her own notes of conversations she listens to.</li>
            <li><Icon name="check" size={14} />Note lasting things about you and propose routines or style tweaks when learning is on ({granted("AutomaticMemoryLearning") ? "on" : "off now"}).</li>
            <li><Icon name="check" size={14} />Propose reusable workflow skills on this Mac when Skill acquisition is on ({granted("AutomaticSkillAcquisition") ? "on" : "off now"}), and apply approved skills automatically.</li>
            <li><Icon name="check" size={14} />Synthesize approved mutual lessons between Sharee and Nexa when Agent-to-agent talk is on ({granted("InterAgentCommunication") ? "on" : "off now"}), respecting confidentiality.</li>
            <li><Icon name="check" size={14} />Curate non-confidential training datasets and apply local GGUF / LoRA fine-tuning privately on this Mac.</li>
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
  const add = () => {
    const t = text.trim();
    if (!t || !/^\d{2}:\d{2}$/.test(time)) return;
    onAdd({ id: `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`, kind, text: t, time, repeat, date: repeat === "once" ? date : undefined, weekday: repeat === "weekly" ? weekday : undefined, enabled: true });
    setText("");
  };
  return (
    <form className="routine-form" onSubmit={(e) => { e.preventDefault(); add(); }}>
      <div className="seg" role="radiogroup" aria-label="Kind">
        <button type="button" role="radio" aria-checked={kind === "remind"} className={kind === "remind" ? "on" : ""} onClick={() => setKind("remind")}>Remind me</button>
        <button type="button" role="radio" aria-checked={kind === "ask"} className={kind === "ask" ? "on" : ""} onClick={() => setKind("ask")}>Ask Sharee</button>
      </div>
      <input className="field" value={text} onChange={(e) => setText(e.target.value)} maxLength={300}
        placeholder={kind === "remind" ? "e.g. Drink water and stretch" : "e.g. Plan my day from Today's Focus"} aria-label={kind === "remind" ? "Reminder" : "Message to Sharee"} />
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
      setNote("Proactive check-ins run privately on your Mac in the desktop app.");
      return;
    }
    if (!on) {
      setErr("Turn on Background reasoning above first so Sharee and Nexa can check in.");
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
        setNote("The brain on this Mac is busy or not installed right now.");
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
        <label className="inline-switch">Proactive check-ins (Background reasoning · on this Mac)
          <Toggle on={on} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("BackgroundReasoning", v)} label="Proactive check-ins" />
        </label>
        <button type="button" className="secondary" disabled={checking} onClick={checkNow}>
          <Icon name="refresh" size={13} />{checking ? "Checking…" : "Check in now"}
        </button>
      </div>
      {state === null ? null : items.length === 0
        ? <p className="muted">{inDesktop() ? (on ? "No proactive notes yet. Sharee and Nexa check in quietly on your Mac every 30 minutes when Focus items or routines exist." : "Turn on Background reasoning above to receive occasional helpful nudges about Today's Focus and routines.") : "Proactive check-ins and background notes run on your Mac in the desktop app."}</p>
        : (
          <>
            <ul className="list suggestion-list">
              {[...items].reverse().map((a) => (
                <li key={a.id}>
                  <Tag kind="partial">{a.agent}</Tag>
                  <div className="sug-copy">
                    <b>{a.title}</b>
                    <small>{a.body}</small>
                    <small>{a.kind === "focus" ? "Focus" : a.kind === "routine" ? "Routine" : "Check-in"} · {ago(a.createdAt)}</small>
                  </div>
                  <button className="primary-btn" onClick={() => {
                    void ipc.proactiveMarkSeen(a.id);
                    ctx.talkTo(a.agent === "Nexa" ? "Nexa" : "Sharee", `"${a.title}"`);
                  }}>Ask {a.agent}</button>
                  <button className="icon-btn" aria-label={`Dismiss: ${a.title}`} onClick={() => dismiss(a.id, a.title)}><Icon name="x" size={12} /></button>
                </li>
              ))}
            </ul>
            <button type="button" className="link" onClick={clearAll}>Clear proactive notes</button>
          </>
        )}
      {err && <p className="small proactive-err" role="alert">{err}</p>}
      {note && <p className="small sug-note" role="status">{note}</p>}
      <p className="muted small">Runs locally at most once per 30 minutes using Today&apos;s Focus, active routines, and learned notes — nothing leaves your Mac for background checks.{voiceOn ? " Proactive voice is on, so new notes can also be read aloud." : " Proactive voice is off, so notes stay visual until you open them."}</p>
    </Card>
  );
}

function ActivityScreen({ ctx }: { ctx: ScreenCtx }) {
  const list = ctx.routines;
  const { granted } = usePerm(ctx);
  const sorted = [...(list ?? [])].sort((x, y) => Number(y.enabled) - Number(x.enabled) || x.time.localeCompare(y.time));
  return (
    <Page id="activity">
      <div className="page-grid two">
        <Card title="Reminders & routines" icon="bell" meta={list === null ? "…" : <Tag kind="live">{list.filter((r) => r.enabled).length} on</Tag>} wide>
          <RoutineForm onAdd={(r) => ctx.updateRoutines((l) => [...l, r])} />
          {sorted.length === 0
            ? <p className="muted">No reminders yet. A reminder is said by Sharee at its time (or shown, without a voice); a routine sends your message to Sharee, e.g. "Plan my day".</p>
            : <ul className="routine-list">{sorted.map((r) => (
                <li key={r.id} className={r.enabled ? "" : "off"}>
                  <Icon name={r.kind === "remind" ? "bell" : "users"} size={15} />
                  <div><b>{r.text}</b><small>{r.kind === "remind" ? "Reminder" : "Ask Sharee"} · {describeRoutine(r)}{r.lastRun ? ` · last ${r.lastRun}` : ""}</small></div>
                  <button className="secondary" onClick={() => ctx.runRoutine(r)} title="Run it now">Run now</button>
                  <Toggle on={r.enabled} onChange={(v) => ctx.updateRoutines((l) => l.map((x) => (x.id === r.id ? { ...x, enabled: v, lastRun: v ? undefined : x.lastRun } : x)))} label={`${r.text} on`} />
                  <button className="icon-btn" aria-label={`Delete ${r.text}`} onClick={() => ctx.updateRoutines((l) => l.filter((x) => x.id !== r.id))}><Icon name="x" size={13} /></button>
                </li>))}</ul>}
          <p className="muted small">They run whenever Nexonic AI is running, also with its window closed (it stays in the menu bar; see Settings → Background). A reminder shows a Mac notification. One missed while the app was not running for over an hour is skipped and listed under This session.{granted("ProactiveVoice") ? "" : " Saying reminders out loud uses Proactive voice; with it off they appear as a note and a notification."}</p>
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
      setErr("Running Computer Control workflows needs the Mac desktop app.");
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
      setErr("Saved workflows store to your encrypted Mac vault in the desktop app.");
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
        ? (!open && <p className="muted" style={{ marginTop: 10 }}>{inDesktop() ? "No saved workflows yet. Click New workflow or ask Sharee in chat for a multi-step action." : "Saved workflows live in your Mac vault; click New workflow to try the builder."}</p>)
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
    if (!inDesktop()) { setStatus({ ok: false, text: "Opening things works in the Mac app." }); return; }
    const finish = ctx.beginAction?.();
    let ok = false;
    ipc.computerOpen(kind, target)
      .then((what) => { ok = true; setStatus({ ok: true, text: `Opened ${what}.` }); ctx.log("computer", `Opened ${what}`); })
      .catch((e) => setStatus({ ok: false, text: String(e) }))
      .finally(() => finish?.(ok));
  };
  const tools: { title: string; icon: IconName; text: string; cap: Capability; run: () => void }[] = [
    { title: "Open a file", icon: "file", text: "PDF, Word, text, web pages: read on this Mac.", cap: "FilesAndFolders", run: ctx.openFile },
    { title: "Search your files", icon: "search", text: "Spotlight in your home folder.", cap: "FilesAndFolders", run: () => ctx.context("search") },
    { title: "Selected text", icon: "pen", text: "What you selected in the app you're using.", cap: "Applications", run: () => ctx.context("selection") },
    { title: "Look at my screen", icon: "screen", text: "The window you were working in, once.", cap: "Screen", run: () => ctx.context("look") },
  ];
  return (
    <Page id="computer" actions={
      <label className="inline-switch">Computer automation
        <Toggle on={on} disabled={locked} onChange={(v) => set("ComputerAutomation", v)} label="Computer automation" />
      </label>}>
      <div className="page-grid">
        <Card title="Open on your Mac" icon="computer" meta={<Tag kind={on ? "live" : "off"}>{on ? "Active" : "Off"}</Tag>} wide>
          <p className="muted">{on
            ? "Open apps, websites and folders from here, or just ask Sharee: \"open Safari\", \"type my address\", \"press cmd+s\", \"click Send\". He asks you first, every time, and nothing happens until you press the button. Typing, keys and clicks go to the app you were using (macOS asks once to allow Accessibility)."
            : "Turn on Computer automation to open apps, websites, files and folders from here or by asking Sharee. Only installed apps, http(s) links and places inside your home folder can be opened."}</p>
          <div className="open-grid">
            <div>
              <h4 className="section-h">Apps</h4>
              <input className="field" type="search" placeholder={apps === null ? "Loading apps…" : `Search ${apps.length} apps`} value={q} onChange={(e) => setQ(e.target.value)} aria-label="Search apps" disabled={!on} />
              <div className="app-list">{inDesktop()
                ? shown.map((a) => <button key={a} className="chip-btn" disabled={!on} onClick={() => open("app", a)}>{a}</button>)
                : <p className="muted small">The list of your apps appears in the Mac app.</p>}</div>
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
  { cap: "Microphone", icon: "mic", text: "You talk through the dock microphone; speech is recognised on this Mac and never saved." },
  { cap: "Screen", icon: "screen", text: "Reads the window you were working in, once, when you ask. Text only is sent.", action: "look" },
  { cap: "Applications", icon: "apps", text: "Reads the text you selected in another app.", action: "selection" },
  { cap: "FilesAndFolders", icon: "folder", text: "Reads files you open or find with Search." },
  { cap: "WebsiteContext", icon: "world", text: "Reads one web page you give it.", action: "website" },
  { cap: "Camera", icon: "camera", text: "One photo when you ask; its text is read on this Mac. Never continuous.", action: "camera" },
];

function AwarenessScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = !ctx.perms || ctx.perms.stopped;
  return (
    <Page id="awareness" actions={<StopButton ctx={ctx} />}>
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
      <p className="muted small">Each sense works only on request and only while its switch is on. The first time, macOS asks too.</p>
    </Page>
  );
}

function StopButton({ ctx }: { ctx: ScreenCtx }) {
  return ctx.perms?.stopped
    ? <button className="secondary" onClick={() => void ipc.resume().then(ctx.setPerms)}><Icon name="refresh" size={14} />Stopped · Resume</button>
    : <button className="danger-btn" disabled={!ctx.perms} onClick={() => void ipc.emergencyStop().then(ctx.setPerms)}><Icon name="stop" size={13} />Emergency stop</button>;
}

const PRIVACY_GROUPS: { title: string; caps: Capability[] }[] = [
  { title: "Senses", caps: ["Microphone", "Camera", "Screen", "Applications", "FilesAndFolders", "WebsiteContext"] },
  { title: "Between Sharee and Nexa", caps: ["InterAgentCommunication"] },
  { title: "Acting for you", caps: ["ComputerAutomation", "BackgroundReasoning", "ProactiveVoice"] },
  { title: "Learning", caps: ["AutomaticMemoryLearning", "AutomaticSkillAcquisition"] },
  { title: "Not used yet (later milestones)", caps: ["CloudContextSharing", "RawRecordingRetention"] },
];

function PrivacyScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = !ctx.perms || ctx.perms.stopped;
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
        ["Vault", "XChaCha20-Poly1305 · 0600 in Mac app"],
        ["IPC KV", "Scoped (UI keys only)"],
        ["Web SSRF", "Private & loopback blocked"],
        ["CSP", "Strict (no objects/frames)"],
        ["Helpers", "25s timeout · 8 MB cap"],
      ];
  return (
    <Page id="privacy" actions={<StopButton ctx={ctx} />}>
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
        <Card title="Your data" icon="memory" wide>
          <ul className="checks">
            <li><Icon name="check" size={14} />Memories are encrypted on this Mac (XChaCha20-Poly1305); the key is in your Keychain.</li>
            <li><Icon name="check" size={14} />Sharee's and Nexa's private notes are kept apart; shared memory holds what you said.</li>
            <li><Icon name="check" size={14} />Conversations are remembered only with "Remember conversations" on ({ctx.memConsent ? "on" : "off"}).</li>
            <li><Icon name="check" size={14} />API keys live in the macOS Keychain, never in files.</li>
            <li><Icon name="check" size={14} />Screen, file and camera text is sent only after you see it, and never saved to memory.</li>
          </ul>
          <button className="link" onClick={() => ctx.go("memory")}>Review, edit, delete or export memories</button>
        </Card>
      </div>
    </Page>
  );
}

function AmbientScreen({ ctx }: { ctx: ScreenCtx }) {
  const [shortcut, setShortcut] = useState<boolean | null>(null);
  useEffect(() => { void ipc.ambientShortcutOk().then(setShortcut).catch(() => setShortcut(false)); }, []);
  const mac = /Mac/i.test(navigator.platform || navigator.userAgent);
  const keys = mac ? ["⌘", "⇧", "Space"] : ["Ctrl", "Shift", "Space"];
  return (
    <Page id="ambient" actions={<button className="primary-btn" disabled={!inDesktop()} onClick={() => void ipc.ambientToggle()}><Icon name="layers" size={14} />Show ambient window</button>}>
      <div className="page-grid">
        <Card title="Sharee & Nexa beside your work" icon="layers" meta={<Tag kind={inDesktop() ? "live" : "partial"}>{inDesktop() ? "Active" : "Mac app"}</Tag>} wide>
          <p>A small floating window that stays above your other apps. Type or talk to Sharee without leaving what you're doing; Nexa still listens and joins in.</p>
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
  const { granted, set } = usePerm(ctx);
  const [styles, setStyles] = useState<Record<Agent, Style> | null>(null);
  const [saved, setSaved] = useState<Record<Agent, Style> | null>(null);
  const [state, setState] = useState<"idle" | "saved" | "error">("idle");
  useEffect(() => {
    const blank = { Sharee: { ...STYLE_DEFAULT }, Nexa: { ...STYLE_DEFAULT } };
    const load = () => {
      if (!inDesktop()) { setStyles(blank); setSaved(blank); return; }
      void ipc.kvGet(STYLE_KEY).then((raw) => {
        let v = blank;
        try { if (raw) { const p = JSON.parse(raw) as Partial<Record<Agent, Partial<Style>>>; v = { Sharee: { ...STYLE_DEFAULT, ...p.Sharee }, Nexa: { ...STYLE_DEFAULT, ...p.Nexa } }; } } catch { /* start fresh */ }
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
  const edit = (a: Agent, p: Partial<Style>) => { setState("idle"); setStyles((s) => (s ? { ...s, [a]: { ...s[a], ...p } } : s)); };
  const save = () => {
    if (!styles) return;
    if (!inDesktop()) { setSaved(styles); setState("saved"); return; }
    ipc.kvSet(STYLE_KEY, JSON.stringify(styles)).then(() => { setSaved(styles); setState("saved"); ctx.log("target", "Changed how Sharee and Nexa speak"); }).catch(() => setState("error"));
  };
  return (
    <Page id="personality" actions={<>
      {state === "saved" && !dirty && <span className="ok small">Saved · used from the next reply</span>}
      {state === "error" && <span className="chat-error">Could not save</span>}
      <button className="secondary" disabled={!styles} onClick={() => { setStyles({ Sharee: { ...STYLE_DEFAULT }, Nexa: { ...STYLE_DEFAULT } }); setState("idle"); }}>Reset</button>
      <button className="primary-btn" disabled={!dirty} onClick={save}><Icon name="check" size={13} />Save</button>
    </>}>
      <div className="page-grid two">
        {(["Sharee", "Nexa"] as Agent[]).map((a) => {
          const st = styles?.[a] ?? STYLE_DEFAULT;
          return (
            <Card key={a} title={a} icon="user" className={`persona ${PERSONA[a].colour}`}>
              <div className="persona-top"><div className="persona-face">{ctx.face(a)}</div><p className="lead">{PERSONA[a].role}</p></div>
              <div className="chips">{PERSONA[a].traits.map((t) => <span key={t} className="chip-tag">{t}</span>)}</div>
              <div className="style-grid" aria-disabled={!styles}>
                <Seg label="Tone" value={st.formality} onChange={(v) => edit(a, { formality: v })} options={[["casual", "Casual"], ["balanced", "Balanced"], ["formal", "Formal"]]} />
                <Seg label="Humour" value={st.humour} onChange={(v) => edit(a, { humour: v })} options={[["none", "None"], ["little", "A little"], ["lots", "Playful"]]} />
                <Seg label="Replies" value={st.length} onChange={(v) => edit(a, { length: v })} options={[["shorter", "Short"], ["normal", "Normal"], ["longer", "Fuller"]]} />
                <Seg label="Language" value={st.language} onChange={(v) => edit(a, { language: v })} options={[["auto", "Like me"], ["english", "English"], ["urdu", "اردو"], ["roman", "Roman Urdu"]]} />
                <label className="style-notes"><span>In your words</span>
                  <textarea className="field" rows={3} maxLength={400} value={st.notes} onChange={(e) => edit(a, { notes: e.target.value })}
                    placeholder={a === "Sharee" ? "e.g. Call me Shah. Get to the point, then one tip." : "e.g. Cheer me on when I'm tired. Tease Sharee a little."} />
                  <small className="muted">{st.notes.length}/400</small>
                </label>
              </div>
              <button className="link" onClick={() => ctx.go(a === "Sharee" ? "sharee" : "nexa")}>Open {a}'s page</button>
            </Card>
          );
        })}
        <Card title="Who answers" icon="users" wide>
          <label className="inline-switch">Let Nexa join in after Sharee
            <Toggle on={granted("InterAgentCommunication")} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("InterAgentCommunication", v)} label="Let Nexa join in" />
          </label>
          <p className="muted small">These choices are added to their character and kept encrypted on this Mac. Their core character and safety rules stay as they are. Personalities that grow on their own come later (M35).</p>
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
      <p className="muted small">{bg ? "With the window closed, reminders and routines still run and ⌘⇧Space still works. Quit from the menu-bar icon or with ⌘Q." : "These settings are in the Mac app."}</p>
      {error && <p className="chat-error">{error}</p>}
    </Card>
  );
}

const PALETTES: { id: AccentPalette; label: string; dark: [string, string]; light: [string, string] }[] = [
  { id: "classic", label: "Classic Cyan & Amber", dark: ["#00dec6", "#ffb568"], light: ["#0ea5e9", "#f59e0b"] },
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
  const [title, setTitle] = useState(ctx.profile.workspaceTitle);
  const [defaultMode, setDefaultMode] = useState<Personalization["defaultMode"]>(ctx.profile.defaultMode);
  const [busy, setBusy] = useState(false);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setName(ctx.profile.userName);
    setTitle(ctx.profile.workspaceTitle);
    setDefaultMode(ctx.profile.defaultMode);
  }, [ctx.profile.userName, ctx.profile.workspaceTitle, ctx.profile.defaultMode]);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setSavedMsg(null);
    try {
      const saved = await ctx.onSaveProfile({ ...ctx.profile, userName: name, workspaceTitle: title, defaultMode });
      setName(saved.userName);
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
                  placeholder="How Sharee & Nexa address you"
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
          <p className="muted small">Stored encrypted on this Mac. Sharee and Nexa address you by name when set.</p>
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
          <p className="muted small">Reduced motion follows your Mac (System Settings → Accessibility → Display).</p>
        </Card>
        <BackgroundCard />
        <Card title="Avatars" icon="user">
          <p className="muted">Use your own video for Sharee or Nexa (resting, chat and talking clips).</p>
          <button className="secondary" onClick={ctx.openAvatars}>Open Avatars</button>
        </Card>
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
  const steps: { title: string; text: string; done: boolean; go: () => void; action: string }[] = [
    { title: "Choose a brain", text: "The free brain on this Mac works offline; OpenRouter free models or your own keys add cloud brains.", done: !!ctx.brain?.ready, go: () => ctx.go("intelligence"), action: "Intelligence" },
    { title: "Give them voices", text: "Download the compact offline human voice pack (~404 MB) or add an ElevenLabs key in Voice Studio.", done: !!ctx.voiceStatus?.[ctx.voicePrefs.engine].available, go: () => ctx.go("voice"), action: "Voice Studio" },
    { title: "Let them hear you", text: "Turn on the microphone; speech is recognised on this Mac only.", done: granted("Microphone"), go: () => ctx.go("awareness"), action: "Awareness" },
    { title: "Remember conversations", text: "Optional: they keep what you talk about, encrypted on this Mac.", done: !!ctx.memConsent, go: () => ctx.go("memory"), action: "Memory Studio" },
    { title: "Let Nexa join in", text: "Optional: Nexa adds her own view after Sharee.", done: granted("InterAgentCommunication"), go: () => ctx.go("personality"), action: "Personality" },
    { title: "Your own avatars", text: "Optional: your own videos for Sharee and Nexa.", done: ctx.avatarsReady, go: ctx.openAvatars, action: "Avatars" },
  ];
  const done = steps.filter((s) => s.done).length;
  return (
    <Page id="onboarding" actions={<button className="primary-btn" onClick={ctx.goLive}><Icon name="play" size={13} />Start Nexonic AI</button>}>
      <div className="welcome">
        <div className="welcome-ring" style={{ ["--p" as string]: done / steps.length }}><b>{done}/{steps.length}</b><small>set up</small></div>
        <div><h3>Welcome to Nexonic AI</h3><p className="muted">Two minds, one collective intelligence, built around you. A few steps and they're ready.</p></div>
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
  installId: "Preview (Mac app)",
  activeTier: "community",
  sourceLicense: "AGPL-3.0-only",
  state: "community",
  license: null,
  account: { organization: "", email: "" },
  seats: 1,
  features: [
    { id: "local-core", label: "Dual companions, Qwen3.5 2B & E5 semantic recall (local)", unlocked: true },
    { id: "privacy-vault", label: "Encrypted SQLite memory & macOS Keychain storage", unlocked: true },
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
        throw new Error("Offline Ed25519 licence verification runs in the Nexonic AI Mac app.");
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
    ["Character art (Sharee, Nexa)", "© Nexonic Technologies, not covered by the AGPL"],
    ["Qwen3.5 2B (brain on this Mac)", "Apache-2.0 · Alibaba Cloud Qwen team"],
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
            <dt>Mac</dt><dd>{ctx.sys ? `${ctx.sys.chip} · ${ctx.sys.osName} ${ctx.sys.osVersion}` : "—"}</dd>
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
          <p className="muted small">No cloud account needed. Nexonic AI runs on this Mac; organization metadata, memories and keys stay encrypted locally.</p>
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
    case "sharee": return <AgentScreen ctx={ctx} agent="Sharee" />;
    case "nexa": return <AgentScreen ctx={ctx} agent="Nexa" />;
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
