/** Every screen of the design coverage matrix as a page of its own.
 *  Real data only: where a feature is not built yet the page says so, and
 *  nothing pretends to work. */

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Icon, type IconName } from "../components/Icon";
import { capabilityLabel, inDesktop, ipc, type BrainStatus, type Capability, type MemorySummary, type MemoryView, type PermissionsView, type SystemInfo, type VoiceStatus } from "../lib/ipc";
import type { Turn } from "../lib/conversation";
import type { VoicePrefs } from "../lib/voice";
import "./screens.css";

export type Screen =
  | "presence" | "sharee" | "nexa" | "group" | "hub" | "memory" | "collective" | "evolution" | "activity"
  | "computer" | "awareness" | "voice" | "personality" | "intelligence" | "privacy" | "ambient" | "world"
  | "settings" | "onboarding" | "licensing";

type Agent = "Sharee" | "Nexa";
export type Mode = "world" | "collaborate" | "analyze" | "create" | "automate";

/** The 20 screens of the design coverage matrix, in its order. */
export const SCREENS: { id: Screen; n: string; title: string; sub: string; icon: IconName }[] = [
  { id: "presence", n: "01", title: "Dual Presence", sub: "Sharee, Nexa & you", icon: "presence" },
  { id: "sharee", n: "02", title: "Sharee", sub: "Calm, precise · leads", icon: "user" },
  { id: "nexa", n: "03", title: "Nexa", sub: "Warm, charming · listens", icon: "user" },
  { id: "group", n: "04", title: "Group Conversation", sub: "You, Sharee and Nexa", icon: "users" },
  { id: "hub", n: "05", title: "Visual Hub", sub: "Workspaces & every screen", icon: "hub" },
  { id: "memory", n: "06", title: "Memory Studio", sub: "Everything they remember", icon: "memory" },
  { id: "collective", n: "07", title: "Collective Intelligence", sub: "How the two minds work together", icon: "spark" },
  { id: "evolution", n: "08", title: "Evolution & Learning", sub: "What they learn over time", icon: "evolution" },
  { id: "activity", n: "09", title: "Activity Center", sub: "Tasks and this session", icon: "activity" },
  { id: "computer", n: "10", title: "Computer Control", sub: "Files, apps & workflows", icon: "computer" },
  { id: "awareness", n: "11", title: "Awareness Center", sub: "What they can see and hear", icon: "radar" },
  { id: "voice", n: "12", title: "Voice Studio", sub: "How they sound and listen", icon: "wave" },
  { id: "personality", n: "13", title: "Personality Studio", sub: "Who they are", icon: "target" },
  { id: "intelligence", n: "14", title: "Intelligence Center", sub: "Brains, providers & keys", icon: "intelligence" },
  { id: "privacy", n: "15", title: "Privacy & Permissions", sub: "Every switch in one place", icon: "shield" },
  { id: "ambient", n: "16", title: "Ambient Assistant", sub: "Nexonic outside the window", icon: "layers" },
  { id: "world", n: "17", title: "Your World", sub: "Your day at a glance", icon: "world" },
  { id: "settings", n: "18", title: "Settings", sub: "Personalise & manage", icon: "settings" },
  { id: "onboarding", n: "19", title: "Welcome", sub: "Set up in a few steps", icon: "play" },
  { id: "licensing", n: "20", title: "Licensing & Account", sub: "Licence, version, account", icon: "info" },
];
export const screenInfo = (id: Screen) => SCREENS.find((s) => s.id === id)!;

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
  talkTo: (agent: Agent | "both") => void;
  context: (k: "look" | "selection" | "camera" | "search" | "website") => void;
  openFile: () => void;
  activity: ActivityItem[];
  theme: "dark" | "light";
  onTheme: () => void;
  avatarsReady: boolean;
  // Pieces that live in App (rendered inline on their screen).
  face: (agent: Agent) => ReactNode;
  focusPanel: ReactNode;
  voicePage: ReactNode;
  intelPage: ReactNode;
  memoryReview: ReactNode;
  aboutPage: ReactNode;
  openAvatars: () => void;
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
            <dt>Voice</dt><dd>{voiceReady ? (engine === "openai" ? "OpenAI voice" : "ElevenLabs voice") : "Text only · add a voice key in Voice Studio"}</dd>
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
    { name: "Action", icon: "play", state: "planned", text: "Opening apps and running workflows arrives with Computer Control (M32)." },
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

function EvolutionScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted } = usePerm(ctx);
  const plan: [string, string, string][] = [
    ["M35", "Personality evolution", "Their personalities grow with you, within limits you set."],
    ["M36", "Behavioural learning", "They learn your routines and preferences, with your consent."],
    ["M37", "Skill acquisition", "New abilities added as skills you approve."],
    ["M38", "Mutual learning", "Sharee and Nexa learn from each other's strengths."],
    ["M39", "Local fine-tuning", "The brain on this Mac adapted to you, privately."],
  ];
  return (
    <Page id="evolution">
      <div className="page-grid">
        <Card title="Learning today" icon="evolution" meta={<Tag kind="live">Active</Tag>} wide>
          <ul className="checks">
            <li><Icon name="check" size={14} />Remember what you ask them to ("remember that …"), always.</li>
            <li><Icon name="check" size={14} />Remember conversations when you turn it on ({ctx.memConsent ? "on" : "off now"}).</li>
            <li><Icon name="check" size={14} />Recall by meaning, not just matching words (on this Mac).</li>
            <li><Icon name="check" size={14} />Fold old notes into a few short ones once an area passes 60 notes (brain on this Mac only).</li>
            <li><Icon name="check" size={14} />Nexa keeps her own notes of conversations she listens to.</li>
          </ul>
        </Card>
        <Card title="Coming next" icon="target" meta={<Tag kind="planned">Planned</Tag>} wide>
          <table className="plan-table"><tbody>
            {plan.map(([m, t, d]) => <tr key={m}><td className="mono">{m}</td><td><b>{t}</b></td><td className="muted">{d}</td></tr>)}
          </tbody></table>
          <p className="muted small">The switches for these are in Privacy & Permissions: Memory learning is {granted("AutomaticMemoryLearning") ? "on" : "off"}, Skill acquisition is {granted("AutomaticSkillAcquisition") ? "on" : "off"}. Nothing uses them until these milestones ship.</p>
        </Card>
      </div>
    </Page>
  );
}

function ActivityScreen({ ctx }: { ctx: ScreenCtx }) {
  return (
    <Page id="activity">
      <div className="page-grid two">
        <div className="embed focus-embed">{ctx.focusPanel}</div>
        <Card title="This session" icon="activity" meta={`${ctx.activity.length} events`}>
          {ctx.activity.length === 0
            ? <p className="muted">Nothing yet. Messages, replies, things you showed them and memory changes appear here while the app is open (not saved).</p>
            : <ul className="timeline">{[...ctx.activity].reverse().slice(0, 40).map((a) => (
                <li key={`${a.at}-${a.text}`}><Icon name={a.icon} size={14} /><span>{a.text}</span><small>{new Date(a.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small></li>
              ))}</ul>}
        </Card>
        <Card title="Automation" icon="play" meta={<Tag kind="planned">Planned</Tag>} wide>
          <p className="muted">Scheduled and background tasks arrive with Computer Control (M32) and the background runtime (M40). For now, add tasks to Today's Focus and ask Sharee or Nexa to help you with them.</p>
        </Card>
      </div>
    </Page>
  );
}

function ComputerScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = !ctx.perms || ctx.perms.stopped;
  const tools: { title: string; icon: IconName; text: string; cap: Capability; run: () => void }[] = [
    { title: "Open a file", icon: "file", text: "PDF, Word, text, web pages: read on this Mac.", cap: "FilesAndFolders", run: ctx.openFile },
    { title: "Search your files", icon: "search", text: "Spotlight in your home folder.", cap: "FilesAndFolders", run: () => ctx.context("search") },
    { title: "Selected text", icon: "pen", text: "What you selected in the app you're using.", cap: "Applications", run: () => ctx.context("selection") },
    { title: "Look at my screen", icon: "screen", text: "The window you were working in, once.", cap: "Screen", run: () => ctx.context("look") },
  ];
  return (
    <Page id="computer">
      <h4 className="section-h">What works now <Tag kind="live">Active</Tag></h4>
      <div className="tile-grid">
        {tools.map((t) => (
          <button key={t.title} className="tile" onClick={t.run}>
            <Icon name={t.icon} size={22} /><b>{t.title}</b><small>{t.text}</small>
            <em className={granted(t.cap) ? "ok" : "muted"}>{granted(t.cap) ? `${capabilityLabel[t.cap]} on` : `Needs ${capabilityLabel[t.cap]}`}</em>
          </button>
        ))}
      </div>
      <div className="page-grid">
        <Card title="Control of your Mac" icon="computer" meta={<Tag kind="planned">Planned · M32</Tag>} wide>
          <p className="muted">Opening apps, clicking, typing and running workflows for you is not built yet. When it is, it will ask before each action and stop at once with the emergency stop.</p>
          <label className="inline-switch">Computer automation (unused until M32)
            <Toggle on={granted("ComputerAutomation")} disabled={locked} onChange={(v) => set("ComputerAutomation", v)} label="Computer automation" />
          </label>
        </Card>
      </div>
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
  { title: "Not used yet (later milestones)", caps: ["ComputerAutomation", "BackgroundReasoning", "ProactiveVoice", "AutomaticMemoryLearning", "AutomaticSkillAcquisition", "CloudContextSharing", "RawRecordingRetention"] },
];

function PrivacyScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  const locked = !ctx.perms || ctx.perms.stopped;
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
  return (
    <Page id="ambient">
      <div className="page-grid">
        <Card title="A small Nexonic beside your work" icon="layers" meta={<Tag kind="planned">Planned · M14</Tag>} wide>
          <p>The ambient assistant will be a small floating Sharee and Nexa you can call from any app with a shortcut, without opening this window.</p>
          <p className="muted">It is not built yet. Until then, keep this window open and use the dock: the microphone, "Look at my screen" and "Selected text" already work from here.</p>
          <div className="row-actions">
            <button className="secondary" onClick={() => ctx.go("presence")}>Back to Presence</button>
            <button className="secondary" onClick={() => ctx.go("awareness")}>Awareness Center</button>
          </div>
        </Card>
      </div>
    </Page>
  );
}

function PersonalityScreen({ ctx }: { ctx: ScreenCtx }) {
  const { granted, set } = usePerm(ctx);
  return (
    <Page id="personality">
      <div className="page-grid two">
        {(["Sharee", "Nexa"] as Agent[]).map((a) => (
          <Card key={a} title={a} icon="user" className={`persona ${PERSONA[a].colour}`}>
            <div className="persona-top"><div className="persona-face">{ctx.face(a)}</div><p className="lead">{PERSONA[a].role}</p></div>
            <div className="chips">{PERSONA[a].traits.map((t) => <span key={t} className="chip-tag">{t}</span>)}</div>
            <p className="muted">{PERSONA[a].speaks}</p>
            <button className="link" onClick={() => ctx.go(a === "Sharee" ? "sharee" : "nexa")}>Open {a}'s page</button>
          </Card>
        ))}
        <Card title="Who answers" icon="users" wide>
          <label className="inline-switch">Let Nexa join in after Sharee
            <Toggle on={granted("InterAgentCommunication")} disabled={!ctx.perms || ctx.perms.stopped} onChange={(v) => set("InterAgentCommunication", v)} label="Let Nexa join in" />
          </label>
          <p className="muted small">Shaping their personalities yourself (tone, humour, formality) comes with personality evolution (M35).</p>
        </Card>
      </div>
    </Page>
  );
}

function SettingsScreen({ ctx }: { ctx: ScreenCtx }) {
  const links: { s: Screen; text: string }[] = [
    { s: "voice", text: "Voice Studio" }, { s: "intelligence", text: "Intelligence Center" }, { s: "privacy", text: "Privacy & Permissions" },
    { s: "personality", text: "Personality Studio" }, { s: "onboarding", text: "Run the welcome again" }, { s: "licensing", text: "Licensing & Account" },
  ];
  return (
    <Page id="settings">
      <div className="page-grid">
        <Card title="Appearance" icon={ctx.theme === "dark" ? "moon" : "sun"}>
          <label className="inline-switch">Dark theme<Toggle on={ctx.theme === "dark"} onChange={ctx.onTheme} label="Dark theme" /></label>
          <p className="muted small">Reduced motion follows your Mac (System Settings → Accessibility → Display).</p>
        </Card>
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
    { title: "Give them voices", text: "Paste your ElevenLabs key so Sharee and Nexa speak with their own young voices.", done: !!ctx.voiceStatus?.[ctx.voicePrefs.engine].available, go: () => ctx.go("voice"), action: "Voice Studio" },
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

function LicensingScreen({ ctx }: { ctx: ScreenCtx }) {
  const parts: [string, string][] = [
    ["Nexonic AI", "AGPL-3.0-only · source on GitHub"],
    ["Character art (Sharee, Nexa)", "© Nexonic Technologies, not covered by the AGPL"],
    ["Qwen3.5 2B (brain on this Mac)", "Apache-2.0 · Alibaba Cloud Qwen team"],
    ["multilingual-E5-small (recall by meaning)", "MIT"],
    ["llama.cpp (runs the brains)", "MIT"],
    ["Tauri, React", "MIT / Apache-2.0"],
  ];
  return (
    <Page id="licensing">
      <div className="page-grid">
        <Card title="This copy" icon="info">
          <dl className="facts">
            <dt>Version</dt><dd>{ctx.sys ? `v${ctx.sys.appVersion}` : "—"}</dd>
            <dt>Build</dt><dd>Preview · ad-hoc signed (not notarised yet)</dd>
            <dt>Mac</dt><dd>{ctx.sys ? `${ctx.sys.chip} · ${ctx.sys.osName} ${ctx.sys.osVersion}` : "—"}</dd>
          </dl>
        </Card>
        <Card title="Account" icon="user">
          <p>No account needed. Nexonic AI runs on this Mac; memories stay here and keys are kept in your Keychain.</p>
          <p className="muted small">Licensing and accounts for teams are planned (M42).</p>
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
