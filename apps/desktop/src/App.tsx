import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { type MotionLevel, type PresenceState, type Theme } from "@nexonic/design-system";
import { Icon, type IconName } from "./components/Icon";
import { NeuralCore, NODE_COLORS } from "./components/NeuralCore";
import { DataLinks } from "./components/DataLinks";
import { ContextDialogs, ContextTrigger, useContextCapture } from "./components/ContextDialogs";
import { ActionChip } from "./components/ActionChip";
import { OperatingBanner } from "./components/OperatingBanner";
import { ToolBatch } from "./components/ToolChip";
import { useRoutineEvents, useRoutines, type Routine } from "./lib/routines";
import { CountUp, RollText, SplitText, useCycle } from "./components/MotionText";
import {
  applyPreviewCapability,
  capabilityLabel,
  createPreviewPerms,
  detectAccessProfile,
  formatBytes,
  inDesktop,
  ipc,
  type AccessProfile,
  type BrainStatus,
  type Capability,
  type CompletionResult,
  type MemorySummary,
  type MemoryView,
  type ModelProgress,
  type PermissionsView,
  type Personalization,
  type ProactiveAdvice,
  type ProviderStatus,
  type SystemInfo,
  type UpdateOffer,
  type UpdateStatus,
  type VoiceStatus,
} from "./lib/ipc";
import { contextBrainSummary, type ContextKind, type ContextMenuChoice, type ContextNotice } from "./lib/contextTools";
import { useConversation, type Turn, type TurnAction, type TurnTool } from "./lib/conversation";
import { leadsOn } from "./lib/agent";
import { useAgentChain } from "./lib/useAgentChain";
import { usePersisted, useReducedMotion } from "./lib/store";
import { useSavedChat } from "./lib/useSavedChat";
import { CopyButton, Reply } from "./components/Reply";
import { DEFAULT_VOICE_PREFS, useSpeaker, withDefaults, type VoicePrefs } from "./lib/voice";
import { isConversationEnd, useVoiceConversation } from "./lib/voiceConversation";
import { useListening, type ListenPhase } from "./lib/listen";
import { setLevel } from "./lib/levels";
import { useInteractions } from "./lib/interact";
import { NeuralField } from "./components/NeuralField";
import { StageAura } from "./components/StageAura";
const ChatHistory = lazy(() => import("./components/ChatHistory").then((m) => ({ default: m.ChatHistory })));
const StageBackdrop = lazy(() => import("./components/StageBackdrop").then((m) => ({ default: m.StageBackdrop })));
import { activeTelemetryNode, resolveNodeTelemetry, type CognitiveNodeId } from "./lib/telemetry";
import { SCREENS, type Screen } from "./screens/meta";
import type { ActivityItem, ScreenCtx } from "./screens/Screens";
import { ai, DEFAULT_ASSISTANT_NAME, setAssistantName } from "./lib/assistant";
import { buildFallbackChain, describeActiveBrain } from "./lib/brainUi";
import { chipShort, isAppleOs, systemTooltip } from "./lib/systemChip";
import { trapDialogTabKey, useDialogFocusTrap } from "./lib/a11y";
import { ageSecs, coreMass, useCognition } from "./lib/cognition";

const MemoryReview = lazy(() => import("./components/MemoryReview").then((m) => ({ default: m.MemoryReview })));
const LocalRuntimesPanel = lazy(() => import("./components/LocalRuntimesPanel").then((m) => ({ default: m.LocalRuntimesPanel })));
const VoiceSettings = lazy(() => import("./components/VoiceSettings").then((m) => ({ default: m.VoiceSettings })));
const ScreenView = lazy(() => import("./screens/Screens").then((m) => ({ default: m.ScreenView })));
const NexoMascot = lazy(() => import("./components/NexoMascot").then((m) => ({ default: m.NexoMascot })));

type Section = Screen;
type Mode = "world" | "collaborate" | "analyze" | "create" | "automate";
type Node = "Reasoning" | "Memory" | "Learning" | "Perception" | "Planning" | "Action";
type Agent = "Nexo";

const NAV: { id: Section; icon: IconName; title: string; sub: string }[] = [
  { id: "presence", icon: "presence", title: "Presence", get sub() { return `${ai()} & You`; } },
  { id: "hub", icon: "hub", title: "Visual Hub", sub: "Adaptive Workspaces" },
  { id: "memory", icon: "memory", title: "Memory", sub: "Your Cognitive Memory" },
  { id: "evolution", icon: "evolution", title: "Evolution", sub: "Learning & Self-Training" },
  { id: "activity", icon: "activity", title: "Activity", sub: "Tasks, Goals & Automation" },
  { id: "computer", icon: "computer", title: "Computer Control", sub: "Files, Apps & Workflows" },
  { id: "intelligence", icon: "intelligence", title: "Intelligence", sub: "Models, Providers & Skills" },
  { id: "settings", icon: "settings", title: "Settings", sub: "Personalize & Manage" },
];

const MODES: { id: Mode; icon: IconName; label: string; panels: PanelId[] }[] = [
  { id: "world", icon: "world", label: "Your World", panels: ["focus", "collab", "memory", "awareness"] },
  { id: "collaborate", icon: "chat", label: "Collaborate", panels: ["collab", "focus", "memory"] },
  { id: "analyze", icon: "chart", label: "Analyze", panels: ["memory", "awareness", "collab"] },
  { id: "create", icon: "pen", label: "Create", panels: ["focus", "collab"] },
  { id: "automate", icon: "layers", label: "Automate", panels: ["awareness", "focus"] },
];
type PanelId = "focus" | "collab" | "memory" | "awareness";
const PANEL_META: Record<PanelId, { icon: IconName; label: string; short: string }> = {
  focus: { icon: "target", label: "Today's Focus", short: "Focus" },
  collab: { icon: "chat", label: "Conversation", short: "Chat" },
  memory: { icon: "memory", label: "Memories", short: "Memories" },
  awareness: { icon: "radar", label: "Awareness & System", short: "Awareness" },
};

const NODES: { id: CognitiveNodeId; icon: IconName; pos: string; owner: string; status: string; path: string; pin: [number, number]; hub: [number, number] }[] = [
  { id: "Reasoning", icon: "spark", pos: "n-tl", owner: "Agent runtime (M16)", status: "Waiting for a model provider", path: "M 134 56 H 196 L 236 118", pin: [134, 56], hub: [236, 118] },
  { id: "Perception", icon: "camera", pos: "n-tr", owner: "Awareness (M24–M27)", status: "Camera, microphone and screen are off", path: "M 466 56 H 404 L 364 118", pin: [466, 56], hub: [364, 118] },
  { id: "Memory", icon: "memory", pos: "n-ml", owner: "Memory engine (M20)", status: "Isolation active · encrypted SQLite", path: "M 122 200 H 194", pin: [122, 200], hub: [194, 200] },
  { id: "Planning", icon: "target", pos: "n-mr", owner: "Agent runtime & routines (M16/M40)", status: "Waiting for a brain or active routine", path: "M 478 200 H 406", pin: [478, 200], hub: [406, 200] },
  { id: "Learning", icon: "evolution", pos: "n-bl", owner: "Learning & skills (M36–M39)", status: "On-device learning paused", path: "M 134 344 H 196 L 236 282", pin: [134, 344], hub: [236, 282] },
  { id: "Action", icon: "play", pos: "n-br", owner: "Computer control (M32)", status: "Computer automation is off", path: "M 466 344 H 404 L 364 282", pin: [466, 344], hub: [364, 282] },
];

const NODE_SCREENS: Record<CognitiveNodeId, { screen: Screen; label: string }> = {
  Reasoning: { screen: "intelligence", label: "Open Intelligence" },
  Perception: { screen: "awareness", label: "Open Awareness" },
  Memory: { screen: "memory", label: "Open Memory" },
  Planning: { screen: "activity", label: "Open Activity" },
  Learning: { screen: "evolution", label: "Open Evolution" },
  Action: { screen: "computer", label: "Open Computer Control" },
};
interface Task { id: string; text: string; done: boolean }
/** A note above the message bar, with an optional action. */
type Notice = ContextNotice;

/** Circuit trace from a node to the ring; follows a node that was dragged somewhere else. */
function tracePath(n: (typeof NODES)[number], pos?: { x: number; y: number }) {
  if (!pos) return { d: n.path, pin: n.pin, hub: n.hub };
  const px = (pos.x / 100) * 600;
  const py = (pos.y / 100) * 400;
  const ang = Math.atan2(py - 200, px - 300);
  const hub: [number, number] = [300 + Math.cos(ang) * 110, 200 + Math.sin(ang) * 84];
  const mx = px + (hub[0] - px) * 0.45;
  return { d: `M ${px.toFixed(1)} ${py.toFixed(1)} H ${mx.toFixed(1)} L ${hub[0].toFixed(1)} ${hub[1].toFixed(1)}`, pin: [px, py] as [number, number], hub };
}

const DEFAULT_PERSONALIZATION: Personalization = {
  userName: "",
  assistantName: DEFAULT_ASSISTANT_NAME,
  workspaceTitle: "My Intelligence Environment",
  accent: "classic",
  defaultMode: "world",
};

function userInitials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "";
  if (parts.length === 1) return parts[0]!.slice(0, 2).toUpperCase();
  return `${parts[0]![0] ?? ""}${parts[parts.length - 1]![0] ?? ""}`.toUpperCase();
}

export function App() {
  const reduced = useReducedMotion();
  const [theme, setTheme] = usePersisted<Theme>("theme", "dark");
  const [motion, setMotion] = usePersisted<MotionLevel>("motion", "balanced");
  const [profile, setProfile] = usePersisted<Personalization>("personalization", DEFAULT_PERSONALIZATION);
  // The name people read everywhere follows the saved profile (idempotent; read at render).
  setAssistantName(profile.assistantName);
  const [section, setSection] = useState<Section>("presence");
  const modeManual = useRef(false);
  const [mode, setModeState] = useState<Mode>(() => profile.defaultMode ?? "world");
  const setMode = useCallback((m: Mode) => {
    modeManual.current = true;
    setModeState(m);
  }, []);
  // A live session: Core centres on the left and the conversation opens on the
  // right. Starts with Start or the first message.
  const [live, setLive] = useState(false);
  // The mode bar rests as one chip (the current mode) and pops open on click.
  const [modesOpen, setModesOpen] = useState(false);
  // Workspace cards stay collapsed in a dropdown pill on idle and pop up on demand.
  const [trayOpen, setTrayOpen] = useState(false);
  const [openPanel, setOpenPanel] = useState<PanelId | null>(null);
  const [renderedPanel, setRenderedPanel] = useState<PanelId | null>(null);
  const [panelClosing, setPanelClosing] = useState(false);
  useEffect(() => {
    if (openPanel) {
      setRenderedPanel(openPanel);
      setPanelClosing(false);
      return;
    }
    if (!renderedPanel) return;
    if (reduced) {
      setRenderedPanel(null);
      setPanelClosing(false);
      return;
    }
    setPanelClosing(true);
    const id = window.setTimeout(() => {
      setRenderedPanel(null);
      setPanelClosing(false);
    }, 210);
    return () => window.clearTimeout(id);
  }, [openPanel, renderedPanel, reduced]);
  const goLive = useCallback((on: boolean) => {
    const doc = document as Document & { startViewTransition?: (cb: () => void) => unknown };
    // On Linux the whole app ends in WebKit when this runs without the graphics driver.
    const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent);
    if (!reduced && !linux && typeof doc.startViewTransition === "function") {
      doc.startViewTransition(() => { flushSync(() => setLive(on)); });
    } else {
      setLive(on);
    }
  }, [reduced]);
  /** Opens a screen. Group Conversation is the live layout; Your World is the home stage in that mode. */
  const go = useCallback((s: Screen) => {
    if (s === "group") { setSection("presence"); goLive(true); return; }
    if (s === "world") { setMode("world"); setSection("presence"); return; }
    setSection(s);
  }, [goLive, setMode]);
  // What happened this session, for the Activity Center (kept in memory only).
  const [activity, setActivity] = useState<ActivityItem[]>([]);
  const log = useCallback((icon: IconName, text: string) => setActivity((a) => [...a.slice(-199), { at: Date.now(), icon, text }]), []);
  const [prefill, setPrefill] = useState<{ text: string; at: number }>({ text: "", at: 0 });
  const [node, setNode] = useState<Node | null>(null);
  const [narrow, setNarrow] = useState(() => typeof window !== "undefined" && window.matchMedia("(max-width: 760px)").matches);
  useEffect(() => {
    const mq = window.matchMedia("(max-width: 760px)");
    const sync = () => setNarrow(mq.matches);
    sync();
    mq.addEventListener("change", sync);
    return () => mq.removeEventListener("change", sync);
  }, []);
  // Nodes can be dragged anywhere in the core area; positions are % of the core box.
  const [nodePos, setNodePos] = usePersisted<Partial<Record<Node, { x: number; y: number }>>>("node-pos", {});
  const nodeDrag = useRef<{ id: Node; sx: number; sy: number; moved: boolean } | null>(null);
  const [hoverNode, setHoverNode] = useState<Node | null>(null);
  const [burst, setBurst] = useState<{ id: string; at: number } | null>(null);
  // M109: real work from the six faculties, carried into the core.
  const cognition = useCognition();
  const [coreFeed, setCoreFeed] = useState<{ id: string; at: number } | null>(null);
  const [clock, setClock] = useState(() => Date.now());
  const newestPulse = cognition.recent[0] ?? null;
  useEffect(() => {
    // tick only while something happened recently, so node states expire on time
    if (ageSecs(newestPulse) > 95) return;
    const id = window.setInterval(() => {
      setClock(Date.now());
      if (ageSecs(newestPulse) > 95) window.clearInterval(id);
    }, 1000);
    return () => window.clearInterval(id);
  }, [newestPulse]);
  const [draft, setDraft] = useState("");
  const [, setSentAt] = useState(0);
  const [palette, setPalette] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [providersOpen, setProvidersOpen] = useState(false);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [intelOpen, setIntelOpen] = useState(false);
  const [memOpen, setMemOpen] = useState(false);
  const [providerInfo, setProviderInfo] = useState<ProviderStatus | null>(null);
  const [autoUpdate, setAutoUpdate] = usePersisted<boolean>("auto-update", true);
  // Signed in-app update offer (null: none found yet) and install progress (0–1).
  const [offer, setOffer] = useState<UpdateOffer | null>(null);
  const [offerHidden, setOfferHidden] = useState(false);
  const [installing, setInstalling] = useState<number | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateStatus | null>(null);
  const [sys, setSys] = useState<SystemInfo | null>(null);
  const [perms, setPerms] = useState<PermissionsView | null>(null);
  const [memoryInfo, setMemoryInfo] = useState<MemorySummary | null>(null);
  const [memories, setMemories] = useState<MemoryView[]>([]);
  const [memConsent, setMemConsent] = useState<boolean | null>(null);
  const refreshMemory = useCallback(() => {
    void ipc.memorySummary().then(setMemoryInfo);
    void ipc.memoriesRecent(12).then((items) => { if (items) setMemories(items); });
  }, []);
  const [voiceOpen, setVoiceOpen] = useState(false);
  const [storedVoicePrefs, setVoicePrefs] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const voicePrefs = useMemo(() => withDefaults(storedVoicePrefs), [storedVoicePrefs]);
  const [voiceStatus, setVoiceStatus] = useState<VoiceStatus | null>(null);
  useEffect(() => { void ipc.voiceStatus().then(setVoiceStatus).catch(() => undefined); }, []);
  // One note above the message bar, with an optional action (turn a permission on, open a setting).
  const [notice, setNotice] = useState<Notice | null>(null);
  const missingSaid = useRef(new Set<string>());
  // Real sound levels only: Nexo's spoken words drive the stage, your voice drives the mic.
  const level = useCallback((_who: Agent, v: number) => {
    setLevel("core", v);
  }, []);
  const micLevel = useCallback((v: number) => {
    setLevel("user", v);
    for (const el of document.querySelectorAll<HTMLElement>(".dock .mic, .dock .voice-hero-btn")) el.style.setProperty("--lvl", v.toFixed(2));
  }, []);
  const speaker = useSpeaker(voicePrefs, level, (reason) => {
    // Said once per session: without a voice Nexo simply answers in text.
    if (missingSaid.current.has(reason)) return;
    missingSaid.current.add(reason);
    const said: Notice = { text: `${ai()} is answering in text. ${reason}`, action: { label: "Open Voice", run: () => setVoiceOpen(true) } };
    setNotice(said);
    // Nothing to decide here: it does not stay in front of the conversation.
    window.setTimeout(() => setNotice((now) => (now === said ? null : now)), 12_000);
  }, (message) => setNotice({ text: `The voice could not speak, so the reply stays as text: ${message}`, action: { label: "Open Voice", run: () => setVoiceOpen(true) } }),
  (engine) => !voiceStatus || voiceStatus[engine].available);

  const speakerRef = useRef(speaker);
  speakerRef.current = speaker;
  const permsRef = useRef(perms);
  permsRef.current = perms;
  const granted = (c: Capability, p = perms) => !!p && !p.stopped && p.items.some((i) => i.capability === c && i.granted);
  const convo = useConversation(refreshMemory, speaker.feed);
  // M87: multi-step agent loop (fresh step budget per user request).
  const agent = useAgentChain(convo.send);
  const askRef = useRef(agent.ask);
  askRef.current = agent.ask;
  const chat = useSavedChat(convo, (why) => setNotice({ text: why }));
  // M91: the operation ends when Nexo replies without another tool or action.
  const lastTurn = convo.turns[convo.turns.length - 1];
  useEffect(() => {
    if (!agent.operating || !lastTurn || lastTurn.who === "You" || lastTurn.streaming) return;
    if (!leadsOn(lastTurn)) agent.finish();
  }, [agent, lastTurn]);
  const [heard, setHeard] = useState<{ text: string; at: number }>({ text: "", at: 0 });
  const voiceRef = useRef<ReturnType<typeof useVoiceConversation> | null>(null);
  const listening = useListening({
    locale: voicePrefs.listenLocale,
    autoSend: voicePrefs.autoSend,
    onHeard: (text) => setHeard({ text, at: performance.now() }),
    onFinal: (text) => {
      if (text.trim()) void ipc.cognitionPulse("Perception", "Heard you").catch(() => undefined);
      // While Nexo works in your apps, what you say steers it ("the second one", "stop").
      if (agent.steer(text)) {
        voiceRef.current?.heardSomething();
        setHeard({ text: "", at: performance.now() });
        return;
      }
      // M101: "thanks, that's all" ends the voice conversation.
      if (isConversationEnd(text)) {
        voiceRef.current?.end();
        setHeard({ text: "", at: performance.now() });
        return;
      }
      if (voicePrefs.autoSend && brain?.ready && !convo.busy) {
        voiceRef.current?.heardSomething();
        setHeard({ text: "", at: performance.now() });
        setSentAt(performance.now());
        void agent.ask(text);
      } else {
        setHeard({ text, at: performance.now() });
      }
    },
    onLevel: micLevel,
  });
  // Reminders and routines (Activity Center), run while the app is open.
  const routines = useRoutines();
  const reminderId = useRef(-1);
  const fireRoutine = (r: Routine): boolean => {
    if (r.kind === "ask") {
      if (!brain?.ready || convo.busy) return false; // tried again on the next check
      if (r.requireApproval) {
        log("bell", `Routine awaiting approval: "${r.text}"`);
        setNotice({
          text: `Scheduled routine ready: ${r.text}`,
          action: {
            label: "Approve & run",
            run: () => {
              setNotice(null);
              go("group");
              setSentAt(performance.now());
              void agent.ask(r.text);
              void ipc.outcomeRecord("routine", r.text, "done", "approved");
            },
          },
        });
        return true;
      }
      log("bell", `Routine: asked ${ai()} "${r.text}"`);
      setSentAt(performance.now());
      void agent.ask(r.text);
    } else {
      log("bell", `Reminder: ${r.text}`);
      setNotice({ text: `Reminder: ${r.text}`, action: { label: "Done", run: () => setNotice(null) } });
      if (granted("ProactiveVoice", permsRef.current)) speaker.feed("Nexo", reminderId.current--, `Reminder: ${r.text}`, true);
    }
    void import("@tauri-apps/api/window").then(({ getCurrentWindow, UserAttentionType }) =>
      getCurrentWindow().requestUserAttention(UserAttentionType.Informational)).catch(() => undefined);
    return true;
  };
  useRoutineEvents(routines.list, routines.update, routines.reload, fireRoutine, (r) => log("bell", `Missed while Nexonic AI was not running: ${r.text}`));
  const [actionRunningCount, setActionRunningCount] = useState(0);
  const actionActive = actionRunningCount > 0;
  const beginAction = useCallback(() => {
    let done = false;
    setActionRunningCount((c) => c + 1);
    return (succeeded = false) => {
      if (done) return;
      done = true;
      setActionRunningCount((c) => Math.max(0, c - 1));
      if (succeeded) setBurst({ id: "Action", at: performance.now() });
    };
  }, []);
  // Sync workspace setting changes applied by Nexo's `system_setting` tool (Chat or Mascot)
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<{ key: string; value: string }>("workspace-setting-changed", (ev) => {
        if (gone || !ev.payload) return;
        const { key, value } = ev.payload;
        if (key === "theme" && (value === "dark" || value === "light")) setTheme(value);
        else if (key === "motion" && (value === "off" || value === "minimal" || value === "balanced" || value === "cinematic")) {
          setMotion(value);
        } else if (key === "accent") {
          void ipc.personalizationGet().then((p) => { if (!gone && p) setProfile(p); });
        } else if (key === "access") {
          void ipc.permissions().then((p) => { if (!gone && p) setPerms(p); });
        }
        log("settings", `Applied setting: ${key} -> ${value}`);
      }).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, [log, setMotion, setTheme]);

  // Proactive advice (M34): gentle on-device check-ins when BackgroundReasoning is allowed.
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let stop: (() => void) | undefined;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<ProactiveAdvice>("proactive-advice", (ev) => {
        if (gone) return;
        const a = ev.payload;
        log("spark", `${ai()} advice: ${a.title}`);
        setNotice({
          text: `${ai()}: ${a.title} — ${a.body}`,
          action: {
            label: a.task ? "Do it" : `Ask ${ai()}`,
            run: () => {
              setNotice(null);
              go("group");
              if (a.task) {
                void ipc.ideasTake(a.id).then((t) => { if (t) { setSentAt(performance.now()); void askRef.current(t); } }).catch((e) => setNotice({ text: String(e) }));
                return;
              }
              setPrefill({ text: `Let's talk about "${a.title}": `, at: performance.now() });
              void ipc.proactiveMarkSeen(a.id);
            },
          },
        });
        if (granted("ProactiveVoice", permsRef.current)) {
          speakerRef.current.feed("Nexo", reminderId.current--, `${a.title}. ${a.body}`, true);
        }
      }).then((u) => { if (gone) u(); else stop = u; }),
    );
    return () => { gone = true; stop?.(); };
  }, [go, log]);
  const settleAction = (id: number, a: TurnAction) => {
    convo.settle(id, a);
    if (a.state !== "ask") agent.continueAfterAction(a);
    if (a.state === "done") {
      log("computer", !["app", "url", "file", "folder", "settings"].includes(a.kind) ? (a.result ?? "Done") : `Opened ${a.result ?? a.target}`);
    }
    if (a.state !== "ask") {
      void ipc.outcomeRecord(a.kind, a.target, a.state, a.result ?? "").catch(() => undefined);
    }
  };
  const settleTool = (id: number, index: number, tool: TurnTool) => {
    convo.settleTool(id, index, tool);
    if (tool.state === "done" && tool.output) {
      log("crosshair", `${tool.output.title} read`);
    }
    if (tool.state !== "ask") {
      void ipc.outcomeRecord(tool.kind, tool.target, tool.state, tool.output?.title ?? tool.error ?? "").catch(() => undefined);
    }
  };
  // M101: after a spoken question, the mic reopens for follow-ups until you say thanks or stay quiet.
  const voice = useVoiceConversation({
    busy: convo.busy && !agent.operating,
    talking: !!speaker.talking,
    phase: listening.phase,
    start: () => void listening.start(),
    enabled: voicePrefs.autoSend,
  });
  voiceRef.current = voice;
  const hearing = listening.phase === "listening" || listening.phase === "finishing";
  const micGranted = granted("Microphone");
  const talk = useCallback(async () => {
    if (listening.phase !== "idle" || voice.active) { voice.end(); listening.stop(); return; }
    speaker.stop();
    voice.begin();
    setNotice(null);
    listening.clearError();
    if (!micGranted && inDesktop()) {
      setNotice(perms?.stopped
        ? { text: "Emergency stop is on. Resume in Awareness & System to use the microphone." }
        : { text: "Microphone is off in Nexonic AI.", action: { label: "Turn on the microphone", run: () => {
            void ipc.setPermission("Microphone", true).then((p) => { setPerms(p); setNotice(null); void listening.start(); });
          } } });
      return;
    }
    await listening.start();
  }, [listening, speaker, micGranted, perms, voice]);

  // Context (Phase D): only when the user asks, each behind its own switch in
  // Awareness & System. The user sees and edits everything before it is sent.
  const context = useContextCapture({ perms, onPerms: setPerms, onNotice: setNotice });
  const { reading } = context;
  const activeBrain = contextBrainSummary(brain);

  const activeRoutines = useMemo(() => (routines.list ?? []).filter((r) => r.enabled).length, [routines.list]);
  const telemetryInput = useMemo(
    () => ({
      desktop: inDesktop(),
      brain,
      perms,
      memoryInfo,
      memConsent,
      activeRoutines,
      convoBusy: convo.busy,
      convoWaiting: convo.waiting,
      convoSpeaking: convo.speaking,
      convoActiveBrain: convo.activeBrain,
      hearing,
      reading,
      actionActive,
      live: cognition.faculties,
      nowMs: clock,
    }),
    [brain, perms, memoryInfo, memConsent, activeRoutines, convo.busy, convo.waiting, convo.speaking, convo.activeBrain, hearing, reading, actionActive, cognition.faculties, clock],
  );
  const nodeTelemetry = useMemo(() => resolveNodeTelemetry(telemetryInput), [telemetryInput]);
  const liveTelemetryFocus = useMemo(() => activeTelemetryNode(telemetryInput), [telemetryInput]);
  const nodes = useMemo(
    () =>
      NODES.map((n) => ({
        ...n,
        ...nodeTelemetry[n.id],
      })),
    [nodeTelemetry],
  );
  useEffect(() => {
    if (liveTelemetryFocus) setBurst({ id: liveTelemetryFocus, at: performance.now() });
  }, [liveTelemetryFocus]);

  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);
  useEffect(() => { document.documentElement.dataset.accent = profile.accent; }, [profile.accent]);
  useEffect(() => {
    if (!inDesktop()) return;
    let alive = true;
    let unlisten: (() => void) | undefined;
    void ipc.personalizationGet().then((p) => {
      if (!alive || !p) return;
      setProfile(p);
      if (!modeManual.current) setModeState(p.defaultMode);
    });
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const u = await listen<Personalization>("personalization-changed", (e) => {
        if (alive) setProfile(e.payload);
      });
      if (alive) unlisten = u;
      else u();
    });
    return () => { alive = false; unlisten?.(); };
  }, [setProfile]);

  const saveProfile = useCallback(async (next: Personalization): Promise<Personalization> => {
    const userName = next.userName.trim().replace(/\s+/g, " ");
    if (userName.length > 40) throw new Error("Preferred name should be 40 characters or fewer.");
    const rawTitle = next.workspaceTitle.trim().replace(/\s+/g, " ");
    if (rawTitle.length > 48) throw new Error("Workspace title should be 48 characters or fewer.");
    const rawAi = (next.assistantName ?? "").trim().replace(/\s+/g, " ");
    if (rawAi.length > 24) throw new Error("Assistant name should be 24 characters or fewer.");
    if (rawAi && !/^[\p{L}\p{N} .'-]+$/u.test(rawAi)) throw new Error("Assistant name can use letters, numbers, spaces, hyphens, apostrophes and dots.");
    const normalized: Personalization = {
      userName,
      assistantName: rawAi || DEFAULT_ASSISTANT_NAME,
      workspaceTitle: rawTitle || DEFAULT_PERSONALIZATION.workspaceTitle,
      accent: next.accent,
      defaultMode: next.defaultMode,
    };
    const saved = inDesktop() ? await ipc.personalizationSave(normalized) : normalized;
    if (!saved) return normalized;
    if (saved.defaultMode !== profile.defaultMode) setModeState(saved.defaultMode);
    setProfile(saved);
    return saved;
  }, [profile.defaultMode, setProfile]);

  const resetProfile = useCallback(async (): Promise<Personalization> => {
    const saved = inDesktop() ? await ipc.personalizationReset() : DEFAULT_PERSONALIZATION;
    const out = saved ?? DEFAULT_PERSONALIZATION;
    setProfile(out);
    setModeState(out.defaultMode);
    setMotion("balanced");
    return out;
  }, [setMotion, setProfile]);
  usePointerLight(reduced);
  useInteractions(motion, reduced);
  const modesRef = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const place = () => {
      const nav = modesRef.current;
      const b = nav?.querySelector<HTMLElement>('[aria-pressed="true"]');
      const ink = nav?.querySelector<HTMLElement>(".mode-ink");
      if (b && ink) { ink.style.width = `${b.offsetWidth}px`; ink.style.transform = `translateX(${b.offsetLeft}px)`; }
    };
    place();
    void document.fonts?.ready.then(place);
    // Follow the buttons while the bar opens or closes.
    let raf = 0;
    const until = performance.now() + 520;
    const follow = () => { place(); if (performance.now() < until) raf = requestAnimationFrame(follow); };
    raf = requestAnimationFrame(follow);
    window.addEventListener("resize", place);
    return () => { cancelAnimationFrame(raf); window.removeEventListener("resize", place); };
  }, [mode, modesOpen]);
  // Clicking anywhere else, or Escape, tucks the mode bar away again.
  useEffect(() => {
    if (!modesOpen) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !modesRef.current?.contains(e.target as Element | null)) setModesOpen(false);
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", close);
    return () => { window.removeEventListener("pointerdown", close); window.removeEventListener("keydown", close); };
  }, [modesOpen]);
  const trayRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (live) { setTrayOpen(false); setOpenPanel(null); }
  }, [live]);
  useEffect(() => {
    if (!trayOpen && !openPanel) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent) {
        if (e.key === "Escape") { setTrayOpen(false); setOpenPanel(null); }
        return;
      }
      const target = e.target as Element | null;
      if (trayRef.current?.contains(target) || popoverRef.current?.contains(target)) return;
      setTrayOpen(false);
      setOpenPanel(null);
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", close);
    return () => { window.removeEventListener("pointerdown", close); window.removeEventListener("keydown", close); };
  }, [trayOpen, openPanel]);
  const [mascotOpen, setMascotOpen] = usePersisted<boolean>("mascot-open", true);
  const coreRef = useRef<HTMLDivElement>(null);
  const [measuredTraces, setMeasuredTraces] = useState<Partial<Record<Node, { d: string; pin: [number, number]; hub: [number, number] }>>>({});
  const [traceTick, setTraceTick] = useState(0);
  useLayoutEffect(() => {
    if (section !== "presence") return;
    const core = coreRef.current;
    if (!core) return;
    const measure = () => {
      const cr = core.getBoundingClientRect();
      if (cr.width < 40 || cr.height < 40) return;
      const sx = 600 / cr.width;
      const sy = 400 / cr.height;
      const next: Partial<Record<Node, { d: string; pin: [number, number]; hub: [number, number] }>> = {};
      for (const n of NODES) {
        const btn = core.querySelector<HTMLElement>(`[data-node="${n.id}"]`);
        if (!btn) continue;
        const r = btn.getBoundingClientRect();
        const btnCx = r.left - cr.left + r.width / 2;
        const onLeft = btnCx <= cr.width / 2;
        // Tuck 2px inside the rounded pill edge (nodes sit at z-index 6 above the canvas)
        // so lines integrate flush against every node pill box with zero hairline gap.
        const edgeX = onLeft ? r.right - cr.left - 2 : r.left - cr.left + 2;
        const midY = r.top - cr.top + r.height / 2;
        const px = Math.max(4, Math.min(596, edgeX * sx));
        const py = Math.max(4, Math.min(396, midY * sy));
        const ang = Math.atan2(py - 200, px - 300);
        const hub: [number, number] = [300 + Math.cos(ang) * 108, 200 + Math.sin(ang) * 92];
        const mx = px + (hub[0] - px) * 0.42;
        next[n.id] = {
          d: `M ${px.toFixed(1)} ${py.toFixed(1)} H ${mx.toFixed(1)} L ${hub[0].toFixed(1)} ${hub[1].toFixed(1)}`,
          pin: [px, py],
          hub,
        };
      }
      setMeasuredTraces(next);
      setTraceTick((t) => t + 1);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(core);
    for (const el of core.querySelectorAll<HTMLElement>("[data-node]")) ro.observe(el);
    const onEnd = () => measure();
    core.addEventListener("transitionend", onEnd);
    core.addEventListener("animationend", onEnd);
    window.addEventListener("resize", measure);
    let alive = true;
    void document.fonts?.ready.then(() => { if (alive) measure(); });
    const settleId = window.setTimeout(() => { if (alive) measure(); }, 280);
    return () => {
      alive = false;
      window.clearTimeout(settleId);
      ro.disconnect();
      core.removeEventListener("transitionend", onEnd);
      core.removeEventListener("animationend", onEnd);
      window.removeEventListener("resize", measure);
    };
  }, [section, live, narrow, nodePos]);
  useEffect(() => {
    const onToggle = () => setMascotOpen((v) => !v);
    window.addEventListener("nexo-mascot-toggle", onToggle);
    return () => window.removeEventListener("nexo-mascot-toggle", onToggle);
  }, []);
  useEffect(() => {
    void ipc.systemInfo().then(setSys);
    void ipc.permissions().then(setPerms);
    void ipc.memorySummary().then(setMemoryInfo);
    void ipc.memoriesRecent(12).then((items) => {
      if (items) setMemories(items);
    });
    void ipc.providerStatus().then(setProviderInfo);
    void ipc.brainStatus().then(setBrain);
    void ipc.memoryConsent().then(setMemConsent);
  }, []);
  // Automatic update check: shortly after launch, then every 6 hours.
  useEffect(() => {
    if (!autoUpdate || !inDesktop()) return;
    const run = () => {
      void ipc.updateOffer().then((o) => { if (o) { setOffer(o); setOfferHidden(false); } }).catch(() => {
        void ipc.checkUpdates().then((u) => { if (u) setUpdateInfo(u); });
      });
    };
    const first = window.setTimeout(run, 8000);
    const every = window.setInterval(run, 6 * 60 * 60 * 1000);
    return () => { window.clearTimeout(first); window.clearInterval(every); };
  }, [autoUpdate]);
  const [remoteTask, setRemoteTask] = useState<{ id: string; goal: string; from: number; at: number } | null>(null);
  const wakeCtxRef = useRef<import("./lib/desktopWake").MainWakeCtx>(null!);
  wakeCtxRef.current = {
    brainReady: !!brain?.ready,
    busy: convo.busy,
    turnsLen: convo.turns.length,
    aiName: ai(),
    ask: (text, context) => { setSentAt(performance.now()); return agent.ask(text, context); },
    startVoice: () => { void listening.start(); },
    stopVoice: () => speaker.stop(),
    stopAll: () => {
      if (!voice.active && listening.phase === "idle" && !agent.operating && !speaker.talking && !convo.busy) return false;
      agent.halt();
      convo.stop();
      speaker.stop();
      voice.end();
      void listening.stop();
      return true;
    },
    speak: (line) => { try { speaker.feed("Nexo", reminderId.current--, line, true); } catch { /* text only */ } },
    showMain: () => { go("presence"); goLive(true); },
    setNotice: (text) => setNotice({ text }),
    startRemoteTask: (t) => setRemoteTask(t),
  };
  useEffect(() => {
    if (!remoteTask) return;
    const busy = agent.operating || convo.busy || actionActive || convo.turns.slice(remoteTask.from).some((t) => t.action?.state === "ask" || t.tools?.some((x) => x.state === "ask"));
    if (busy) {
      void import("./lib/desktopWake").then(({ pushRemoteProgress }) => pushRemoteProgress(remoteTask.id, convo.turns, remoteTask.from));
      return;
    }
    const t = window.setTimeout(() => {
      void import("./lib/desktopWake").then(({ finishRemoteTask }) => finishRemoteTask(remoteTask, convo.turns, memConsent));
      setRemoteTask(null);
    }, 1500);
    return () => window.clearTimeout(t);
  }, [remoteTask, agent.operating, actionActive, convo.busy, convo.turns, memConsent]);
  // "Check for Updates…" from the menu-bar / tray menu, and install progress.
  useEffect(() => {
    if (!inDesktop()) return;
    let alive = true;
    const offs: (() => void)[] = [];
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const a = await listen("menu-check-updates", () => checkUpdatesRef.current());
      const b = await listen<{ downloaded: number; total: number | null }>("update-progress", (e) => {
        const { downloaded, total } = e.payload;
        setInstalling(total ? Math.min(1, downloaded / total) : 0);
      });
      const wake = await import("./lib/desktopWake").then(({ registerMainWakeListeners }) => registerMainWakeListeners(() => wakeCtxRef.current));
      if (alive) offs.push(a, b, ...wake); else { a(); b(); wake.forEach((f) => f()); }
    });
    return () => { alive = false; offs.forEach((f) => f()); };
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); setPalette((p) => !p); }
      if (e.key === "Escape") { setPalette(false); setNode(null); setAboutOpen(false); setProvidersOpen(false); setIntelOpen(false); setMemOpen(false); setVoiceOpen(false); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Real states only: offline until a brain is ready, then driven by actual replies.
  const stateOf = (who: Agent): PresenceState =>
    !brain?.ready ? "offline"
    : speaker.talking === who ? "speaking"
    : hearing ? "listening"
    : convo.speaking === who ? "speaking"
    : convo.waiting === who ? "thinking"
    : convo.busy ? "listening"
    : "idle";
  const coreState = stateOf("Nexo");
  // An action or tool waiting for your approval folds the orb into a cube.
  const awaitingApproval = convo.turns.some((t) => t.action?.state === "ask" || t.tools?.some((x) => x.state === "ask"));
  const orbState: PresenceState = awaitingApproval && coreState !== "speaking" ? "attention" : coreState;
  const activeMode = MODES.find((m) => m.id === mode) ?? MODES[0]!;
  const coreFocus = hoverNode ?? node ?? liveTelemetryFocus;
  const mass = coreMass(Math.max(cognition.coreMemories, memoryInfo?.userVisible ?? 0));
  const onArrive = useCallback((id: string) => setCoreFeed({ id, at: performance.now() }), []);
  // Voice drives the ring's energy bands; the core's heartbeat follows
  // Nexo's state (voice or text chat) inside NeuralCore.
  const coreActivity = speaker.talking || hearing ? 1 : 0;

  // A new message (typed, spoken or with context) opens the live layout.
  const seenTurns = useRef(convo.turns.length);
  useEffect(() => {
    if (convo.turns.length > seenTurns.current) {
      for (const t of convo.turns.slice(seenTurns.current)) {
        log(t.who === "You" ? "user" : "spark", t.who === "You" ? `You: ${t.text.slice(0, 80)}${t.context ? ` (with ${t.context.label.toLowerCase()})` : ""}` : `${ai()} answered`);
      }
      setSection("presence");
      if (!live) goLive(true);
    }
    seenTurns.current = convo.turns.length;
  }, [convo.turns.length, live, goLive]);
  const endSession = () => {
    log("stop", "Session ended");
    agent.halt();
    convo.stop();
    speaker.stop();
    listening.cancel();
    goLive(false);
  };
  const trayPanels = activeMode.panels;
  const renderPanelContent = (p: PanelId) => {
    if (p === "focus") return <FocusPanel />;
    if (p === "collab") {
      return (
        <CollabPanel
          onAction={settleAction}
          onTool={settleTool}
          agent={agent}
          onRunAction={beginAction}
          turns={convo.turns}
          busy={convo.busy || !!speaker.talking}
          ready={!!brain?.ready}
          onStop={() => { agent.halt(); convo.stop(); speaker.stop(); }}
          onClear={() => { agent.halt(); speaker.stop(); chat.fresh(); }}
          onGoOn={() => { setSentAt(performance.now()); void agent.ask("Go on exactly where you stopped."); }}
          chat={chat}
          saving={memConsent !== false}
          onIntel={() => setIntelOpen(true)}
        />
      );
    }
    if (p === "memory") {
      return (
        <MemoryPanel
          info={memoryInfo}
          memories={memories}
          consent={memConsent}
          onConsent={(on) => void ipc.memorySetConsent(on).then(setMemConsent)}
          onReview={() => setMemOpen(true)}
          onForget={(id) => {
            void ipc.forgetMemory(id).then(() => {
              setMemories((cur) => cur.filter((x) => x.id !== id));
              void ipc.memorySummary().then(setMemoryInfo);
            });
          }}
        />
      );
    }
    return <AwarenessPanel perms={perms} setPerms={setPerms} sys={sys} />;
  };
  const checkUpdates = () => {
    if (!inDesktop()) {
      setUpdateInfo({
        currentVersion: "0.1.0",
        latestVersion: null,
        updateAvailable: false,
        releaseUrl: "https://github.com/nexonic-technologies/Nexonic-AI/releases",
        websiteUrl: "https://nexonictechnologies.com/",
        message: "Browser preview · launch desktop app for live release checks",
      });
      return;
    }
    // Signed updater first; the release-page check stays as the fallback.
    void ipc.updateOffer().then((o) => {
      if (o) { setOffer(o); setOfferHidden(false); }
      else setNotice({ text: `You're on the latest version of Nexonic AI.` });
    }).catch(() => {
      void ipc.checkUpdates().then((u) => { if (u) setUpdateInfo(u); });
    });
  };
  const checkUpdatesRef = useRef(checkUpdates);
  checkUpdatesRef.current = checkUpdates;
  const installUpdate = () => {
    setInstalling(0);
    void ipc.updateInstall().catch((e: unknown) => {
      setInstalling(null);
      setNotice({ text: String(e) });
    });
  };
  const home = () => setSection("presence");
  const accessProfile = useMemo(() => detectAccessProfile(perms), [perms]);
  const setCapability = useCallback((cap: Capability, on: boolean) => {
    if (inDesktop()) {
      void ipc.setPermission(cap, on).then((p) => { if (p) setPerms(p); });
    } else {
      setPerms((cur) => applyPreviewCapability(cur, cap, on));
    }
  }, []);
  const applyAccessProfile = useCallback((next: "read_write" | "read_only" | "off") => {
    const label = next === "read_write" ? "Full Read & Write access" : next === "read_only" ? "Full Read-Only access" : "All access off";
    if (inDesktop()) {
      void ipc.setPermissionProfile(next)
        .then((p) => { if (p) setPerms(p); log("shield", label); })
        .catch((e) => setNotice({ text: String(e) }));
    } else {
      setPerms(createPreviewPerms(next));
      log("shield", label);
    }
  }, []);
  const screenCtx: ScreenCtx = {
    go,
    sys,
    perms,
    setPerms: (p) => { setPerms(p); if (p) log("shield", p.stopped ? "Emergency stop" : "Permissions changed"); },
    accessProfile,
    applyProfile: applyAccessProfile,
    setCapability,
    brain,
    brainName: activeBrain.name,
    memoryInfo,
    memConsent,
    onConsent: (on) => void ipc.memorySetConsent(on).then((v) => { setMemConsent(v); log("memory", `Remember conversations ${on ? "on" : "off"}`); }),
    turns: convo.turns,
    voicePrefs,
    voiceStatus,
    live,
    goLive: () => { log("play", "Session started"); go("group"); },
    setMode,
    modes: MODES,
    talkTo: (_agent, topic) => { go("group"); setPrefill({ text: topic ? `Let's talk about ${topic}: ` : "", at: performance.now() }); },
    context: (k) => { setSection("presence"); context.trigger(k); },
    openFile: () => { setSection("presence"); context.pickMenu("file"); },
    activity,
    beginAction,
    theme,
    onTheme: () => setTheme(theme === "dark" ? "light" : "dark"),
    motion,
    onMotion: setMotion,
    profile,
    onSaveProfile: saveProfile,
    onResetProfile: resetProfile,
    coreState,
    focusPanel: <FocusPanel />,
    voicePage: (
      <Suspense fallback={null}>
        <VoiceSettings embedded prefs={voicePrefs} onPrefs={setVoicePrefs} listen={listening.status} onRefreshListen={listening.refresh} micGranted={micGranted}
          onPreview={speaker.preview} status={voiceStatus} onStatus={setVoiceStatus} onClose={home} />
      </Suspense>
    ),
    intelPage: <IntelligenceModal embedded status={brain} providerInfo={providerInfo} sys={sys} onStatus={setBrain} onProviderStatus={setProviderInfo} onOpenRouter={() => setProvidersOpen(true)} onClose={home} />,
    memoryReview: (
      <Suspense fallback={null}>
        <MemoryReview embedded onChanged={refreshMemory} onClose={home} />
      </Suspense>
    ),
    aboutPage: <AboutModal embedded sys={sys} autoUpdate={autoUpdate} onAutoUpdate={setAutoUpdate} updateInfo={updateInfo} onCheckUpdates={checkUpdates} onClose={home} />,
    routines: routines.list,
    updateRoutines: routines.update,
    runRoutine: (r) => { setNotice(null); if (!fireRoutine(r)) setNotice({ text: r.kind === "ask" ? `${ai()} needs a brain and a free moment to run that.` : "Could not run it now." }); },
    log,
  };

  return (
    <div className="app" data-mode={mode} data-live={live && section === "presence"} data-desktop={inDesktop()} data-motion={reduced ? "off" : motion}>
      <a href="#main-content" className="skip-link">Skip to main content</a>
      <div className="titlebar" data-tauri-drag-region />
      {offer && !offerHidden && (
        <UpdatePrompt offer={offer} installing={installing} onInstall={installUpdate} onLater={() => setOfferHidden(true)} />
      )}
      <Header
        workspaceTitle={profile.workspaceTitle}
        userName={profile.userName}
        sys={sys}
        activityCount={activity.length}
        accessProfile={accessProfile}
        stopped={Boolean(perms?.stopped)}
        onAccessProfile={applyAccessProfile}
        onSearch={() => setPalette(true)}
        onAbout={() => setAboutOpen(true)}
        onMascot={() => {
          if (inDesktop()) void ipc.mascotToggle();
          else setMascotOpen((v) => !v);
        }}
        mascotOpen={mascotOpen}
        onNotifications={() => go("activity")}
        onProfile={() => go("settings")}
        updateAvailable={Boolean(updateInfo?.updateAvailable)}
        theme={theme}
        onTheme={() => setTheme(theme === "dark" ? "light" : "dark")}
        live={live}
        onStart={() => goLive(true)}
        onStop={endSession}
      />
      <Sidebar section={section} onSection={go} sys={sys} live={live} ready={!!brain?.ready} />
      <main id="main-content" tabIndex={-1} className="main" data-page={section !== "presence"}>
        {section !== "presence" && <NeuralField motion={motion} reduced={reduced} pulse={section} />}
        {section !== "presence" ? <div className="page-shell" key={section}><Suspense fallback={null}><ScreenView screen={section} ctx={screenCtx} /></Suspense></div> : <>
        <section className="stage" aria-label={`${ai()} Presence`} data-theme={theme}>
          <Suspense fallback={null}><StageBackdrop motion={motion} reduced={reduced} activity={coreActivity} focus={coreFocus} theme={theme} feed={coreFeed} mass={mass} /></Suspense>
          <StageAura reduced={reduced} />
          <div className="core" ref={coreRef} data-active={coreActivity > 0} data-state={coreState}>
            <NeuralCore motion={motion} reduced={reduced} activity={coreActivity} focus={coreFocus} state={orbState} feed={coreFeed} mass={mass} />
            <svg className="links" viewBox="0 0 600 400" preserveAspectRatio="none" aria-hidden="true">
              <circle className="hud-ring" cx="300" cy="200" r="108" />
              {nodes.map((n) => {
                const active = hoverNode === n.id || node === n.id;
                const sideClass = n.pos.endsWith("l") ? "left" : "right";
                const rawPos = nodePos[n.id];
                const effPos = live || narrow ? undefined : rawPos;
                const trace = measuredTraces[n.id] ?? tracePath(n, effPos);
                return (
                  <g key={n.id} className={`trace ${sideClass} ${active ? "active" : ""}`} style={{ ["--node-c" as string]: NODE_COLORS[n.id] }}>
                    <path className="trace-base" data-flow={n.id} d={trace.d} />
                  </g>
                );
              })}
            </svg>
            <DataLinks colors={NODE_COLORS} focus={coreFocus} burst={burst} activity={coreActivity} reduced={reduced} layoutKey={`${live}-${narrow}-${traceTick}-${JSON.stringify(nodePos)}`} feed={cognition.feed} onArrive={onArrive} />
            {cognition.feed && (
              <div className="cog-ticker" key={cognition.feed.at} role="status" style={{ ["--node-c" as string]: NODE_COLORS[cognition.feed.id] }}>
                <i aria-hidden="true" /><b>{cognition.feed.id}</b><span>{cognition.feed.label}</span>
              </div>
            )}
            <span className="sr-only" role="status">Autonomous {ai()} · {coreActivity > 0 ? "voice heartbeat active" : "resting"}</span>
            {nodes.map((n) => {
              const rawPos = nodePos[n.id];
              const effPos = live || narrow ? undefined : rawPos;
              return (
              <button key={n.id} className={`node ${n.pos} ${effPos ? "moved" : ""}`} data-node={n.id} data-live={n.active} data-ready={n.ready} data-spot aria-pressed={node === n.id}
                style={{ ["--node-c" as string]: NODE_COLORS[n.id], ...(effPos ? { left: `${effPos.x}%`, top: `${effPos.y}%`, right: "auto", bottom: "auto" } : {}) }}
                title={`${n.status}\nDrag to move · double-click to put back`}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.stopPropagation();
                  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                  nodeDrag.current = { id: n.id, sx: e.clientX, sy: e.clientY, moved: false };
                }}
                onPointerMove={(e) => {
                  const d = nodeDrag.current;
                  if (narrow || !d || d.id !== n.id) return;
                  if (!d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < 5) return;
                  d.moved = true;
                  const core = (e.currentTarget as HTMLElement).closest(".core")!.getBoundingClientRect();
                  const x = Math.min(86, Math.max(14, ((e.clientX - core.left) / core.width) * 100));
                  const y = Math.min(92, Math.max(8, ((e.clientY - core.top) / core.height) * 100));
                  setNodePos((p) => ({ ...p, [n.id]: { x, y } }));
                }}
                onPointerUp={(e) => {
                  const d = nodeDrag.current;
                  nodeDrag.current = null;
                  if (d && !d.moved && e.detail < 2) { setNode((cur) => (cur === n.id ? null : n.id)); setBurst({ id: n.id, at: performance.now() }); }
                }}
                onPointerCancel={() => { nodeDrag.current = null; }}
                onDoubleClick={() => { setNode(null); setNodePos((p) => { const q = { ...p }; delete q[n.id]; return q; }); }}
                onPointerEnter={() => setHoverNode(n.id)} onPointerLeave={() => setHoverNode(null)} onFocus={() => setHoverNode(n.id)} onBlur={() => setHoverNode(null)}>
                <Icon name={n.icon} size={15} /><span>{n.id}</span>
              </button>
              );
            })}
          </div>
          {!live && renderedPanel && (
            <div className="panel-popover" data-closing={panelClosing} ref={popoverRef} role="region" aria-label={PANEL_META[renderedPanel].label}>
              <div className="popover-bar">
                <div className="popover-tabs" role="tablist" aria-label="Overview cards">
                  {trayPanels.map((p) => {
                    const meta = PANEL_META[p];
                    return (
                      <button
                        key={p}
                        type="button"
                        role="tab"
                        aria-selected={openPanel === p}
                        className={`popover-tab ${openPanel === p ? "on" : ""}`}
                        onClick={() => setOpenPanel(p)}
                      >
                        <Icon name={meta.icon} size={14} />
                        <span>{meta.short}</span>
                      </button>
                    );
                  })}
                </div>
                <button type="button" className="ghost popover-close" onClick={() => setOpenPanel(null)} aria-label="Close card" title="Close">
                  <Icon name="x" size={14} />
                </button>
              </div>
              <div className="panel-slot popover-slot">
                {renderPanelContent(renderedPanel)}
              </div>
            </div>
          )}
          <div className="stage-controls">
            <nav className="modes" aria-label="Workspace mode" ref={modesRef} data-open={modesOpen}>
              <span className="mode-ink" aria-hidden="true" />
              {MODES.map((m) => (
                <button key={m.id} className="mode" data-spot aria-pressed={m.id === mode}
                  aria-expanded={m.id === mode ? modesOpen : undefined}
                  tabIndex={modesOpen || m.id === mode ? 0 : -1}
                  onClick={() => {
                    if (!modesOpen) { setTrayOpen(false); setModesOpen(true); return; }
                    setMode(m.id);
                    setModesOpen(false);
                  }}>
                  <Icon name={m.icon} size={16} /><span className="mode-label">{m.label}</span>
                  {m.id === mode && <Icon name="chev" size={13} className="mode-chev" />}
                </button>
              ))}
            </nav>
            <div className="panel-tray" ref={trayRef} data-open={trayOpen} role="group" aria-label="Overview cards">
              <button
                type="button"
                className={`tray-pill tray-trigger ${openPanel ? "has-active" : ""}`}
                data-spot
                aria-expanded={trayOpen}
                onClick={() => { setModesOpen(false); setTrayOpen((o) => !o); }}
                title="Open Overview: Today's Focus, Conversation, Memories, or Awareness cards"
              >
                <Icon name={openPanel ? PANEL_META[openPanel].icon : "layers"} size={16} />
                <span>{openPanel ? PANEL_META[openPanel].label : "Overview"}</span>
                <Icon name="chev" size={13} className="mode-chev" />
              </button>
              {trayPanels.map((p) => {
                const meta = PANEL_META[p];
                const isOpen = openPanel === p;
                return (
                  <button
                    key={p}
                    type="button"
                    className={`tray-pill tray-item ${isOpen ? "on" : ""}`}
                    data-spot
                    aria-pressed={isOpen}
                    tabIndex={trayOpen ? 0 : -1}
                    onClick={() => {
                      setOpenPanel((cur) => (cur === p ? null : p));
                      setTrayOpen(false);
                    }}
                  >
                    <Icon name={meta.icon} size={15} />
                    <span>{meta.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        </section>
        {live && (
          <section className="panels" style={{ ["--cols" as string]: 1 }}>
            <div key="live-chat" className="panel-slot chat-slot">
              {renderPanelContent("collab")}
            </div>
          </section>
        )}
        </>}
        <Dock
          live={live}
          prefill={prefill}
          onDraft={setDraft}
          ready={!!brain?.ready}
          busy={convo.busy && !agent.operating}
          onIntel={() => setIntelOpen(true)}
          onSend={(text) => { speaker.stop(); if (agent.steer(text)) return; setSentAt(performance.now()); void agent.ask(text); }}
          heard={heard}
          mic={listening.phase}
          onMic={() => void talk()}
          notice={listening.error ? { text: listening.error, action: { label: "Open Voice", run: () => setVoiceOpen(true) } } : notice}
          reading={reading}
          onPickContext={context.pickMenu}
        />
      </main>
      {node && <Inspector node={nodes.find((n) => n.id === node)!} onOpenScreen={(s) => { setNode(null); go(s); }} onClose={() => setNode(null)} />}
      {palette && (
        <CommandPalette
          onClose={() => setPalette(false)}
          onSection={(s) => { go(s); setPalette(false); }}
          onMode={(m) => { setMode(m); setPalette(false); }}
          onAbout={() => { setPalette(false); setAboutOpen(true); }}
          onVoice={() => { setPalette(false); setVoiceOpen(true); }}
        />
      )}
      {providersOpen && (
        <ProvidersModal
          status={providerInfo}
          onStatus={setProviderInfo}
          onClose={() => { setProvidersOpen(false); void ipc.brainStatus().then(setBrain); }}
        />
      )}
      {mascotOpen && (
        <Suspense fallback={null}>
          <NexoMascot
            onClosePreview={() => setMascotOpen(false)}
            onNavigate={(s) => go(s)}
          />
        </Suspense>
      )}
      {memOpen && (
        <Suspense fallback={null}>
          <MemoryReview
            onChanged={refreshMemory}
            onClose={() => { setMemOpen(false); setSection("presence"); }}
          />
        </Suspense>
      )}
      <ContextDialogs
        ctx={context.ctx}
        searchOpen={context.searchOpen}
        webOpen={context.webOpen}
        question={draft}
        brain={brain}
        brainLabel={activeBrain.name}
        cloud={activeBrain.cloud}
        fileRef={context.fileRef}
        onFile={(f) => { setSection("presence"); context.openFile(f); }}
        onCloseCtx={() => context.setCtx(null)}
        onCloseSearch={() => context.setSearchOpen(false)}
        onCloseWeb={() => context.setWebOpen(false)}
        onOpenFound={context.openFoundFile}
        onReadWebsite={context.readWebsite}
        onAsk={(question, text, image) => {
          const label = context.ctx?.label;
          if (!label) return;
          context.setCtx(null);
          if (!brain?.ready) { setNotice({ text: `Choose a brain in Intelligence to talk to ${ai()}.`, action: { label: "Open Intelligence", run: () => setIntelOpen(true) } }); return; }
          speaker.stop();
          setHeard({ text: "", at: performance.now() });
          setSentAt(performance.now());
          void agent.ask(question, { label, text, image });
        }}
      />
      {voiceOpen && (
        <Suspense fallback={null}>
          <VoiceSettings
            prefs={voicePrefs}
            onPrefs={setVoicePrefs}
            listen={listening.status}
            onRefreshListen={listening.refresh}
            micGranted={micGranted}
            onPreview={speaker.preview}
            status={voiceStatus}
            onStatus={setVoiceStatus}
            onClose={() => setVoiceOpen(false)}
          />
        </Suspense>
      )}
      {intelOpen && (
        <IntelligenceModal
          status={brain}
          providerInfo={providerInfo}
          sys={sys}
          onStatus={setBrain}
          onProviderStatus={setProviderInfo}
          onOpenRouter={() => { setIntelOpen(false); setProvidersOpen(true); }}
          onClose={() => { setIntelOpen(false); setSection("presence"); }}
        />
      )}
      {aboutOpen && (
        <AboutModal
          sys={sys}
          autoUpdate={autoUpdate}
          onAutoUpdate={setAutoUpdate}
          updateInfo={updateInfo}
          onCheckUpdates={checkUpdates}
          onClose={() => setAboutOpen(false)}
        />
      )}
    </div>
  );
}

/** Feeds the cursor into CSS: --px/--py (−1…1) on the app for parallax, and
 *  --mx/--my (px) on the hovered [data-spot] element for its light. */
function usePointerLight(reduced: boolean) {
  useEffect(() => {
    if (reduced) return;
    const root = document.querySelector<HTMLElement>(".app");
    let raf = 0;
    let ev: PointerEvent | null = null;
    const apply = () => {
      raf = 0;
      if (!ev || !root) return;
      root.style.setProperty("--px", ((ev.clientX / innerWidth) * 2 - 1).toFixed(3));
      root.style.setProperty("--py", ((ev.clientY / innerHeight) * 2 - 1).toFixed(3));
      const spot = (ev.target as Element | null)?.closest?.<HTMLElement>("[data-spot]");
      if (spot) {
        const r = spot.getBoundingClientRect();
        spot.style.setProperty("--mx", `${ev.clientX - r.left}px`);
        spot.style.setProperty("--my", `${ev.clientY - r.top}px`);
      }
    };
    const onMove = (e: PointerEvent) => { ev = e; if (!raf) raf = requestAnimationFrame(apply); };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => { window.removeEventListener("pointermove", onMove); cancelAnimationFrame(raf); };
  }, [reduced]);
}

function Sidebar({ section, onSection, sys, live, ready }: { section: Section; onSection: (s: Section) => void; sys: SystemInfo | null; live: boolean; ready: boolean }) {
  const navRef = useRef<HTMLElement>(null);
  const [ink, setInk] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  // The active marker springs between items; re-measured when the rail
  // expands or the window resizes.
  useLayoutEffect(() => {
    const nav = navRef.current;
    if (!nav) return;
    const measure = () => {
      const el = nav.querySelector<HTMLElement>('[aria-current="page"]');
      setInk(el ? { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight } : null);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(nav);
    return () => ro.disconnect();
  }, [section]);
  return (
    <aside className="sidebar">
      <nav aria-label="Main" ref={navRef}>
        {ink && (
          <span
            className="nav-ink"
            aria-hidden="true"
            style={{
              ["--ink-x" as string]: `${ink.x}px`,
              ["--ink-y" as string]: `${ink.y}px`,
              ["--ink-w" as string]: `${ink.w}px`,
              height: ink.h,
            }}
          />
        )}
        {NAV.map((n) => (
          <button key={n.id} className="nav" data-spot aria-label={n.title} title={n.title} aria-current={section === n.id ? "page" : undefined} onClick={() => onSection(n.id)}>
            <Icon name={n.icon} size={20} />
            <span><b>{n.title}</b><small>{n.sub}</small></span>
          </button>
        ))}
      </nav>
      <div className="dune" aria-hidden="true" />
      <div className="sys-card" data-spot title={systemTooltip(sys, sys ? formatBytes(sys.memoryBytes) : "")}>
        <div className="chip">
          {sys ? (
            isAppleOs(sys.osName) ? (
              <><span className="apple" aria-hidden="true" />{chipShort(sys.chip, sys.osName)}</>
            ) : (
              <><Icon name="chip" size={13} /><span className="chip-os">{chipShort(sys.chip, sys.osName)}</span></>
            )
          ) : (
            <Icon name="chip" size={22} />
          )}
        </div>
        <div>
          <b>Local System</b>
          <small>{sys ? `Nexonic Core v${sys.appVersion}` : "Detecting…"}</small>
          <small className={sys ? "ok" : "muted"}><span className={`dot ${sys ? "" : "off"}`} />{sys ? "Running" : "Not connected"}</small>
        </div>
        <Icon name="chart" size={16} className="bars" />
      </div>
      <button className="agents-chip" aria-label={`Open ${ai()} Studio`} onClick={() => onSection("nexo")}>
        <span className={`core-av ${live ? "live" : ""}`} aria-hidden="true"><Icon name="spark" size={15} /></span>
        <span><span className={`dot ${live || ready ? "" : "off"}`} />{live ? `${ai()} live` : ready ? `${ai()} ready` : `${ai()} on standby`}</span>
        <Icon name="chev" size={14} />
      </button>
    </aside>
  );
}

function Mark() {
  return (
    <span className="nx-mark" aria-hidden="true">
      <svg width="36" height="36" viewBox="0 0 40 40">
        <defs>
          <linearGradient id="nx-hex" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#4F46E5" />
            <stop offset="0.6" stopColor="#7C3AED" />
            <stop offset="1" stopColor="#8B5CF6" />
          </linearGradient>
        </defs>
        <path className="nx-hex-bg" d="M20 2 36 11v18L20 38 4 29V11Z" fill="url(#nx-hex)" />
        <path d="M13.5 27V13l13 14V13" fill="none" stroke="#ffffff" strokeWidth="3.2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </span>
  );
}

function Header({
  workspaceTitle,
  userName,
  sys,
  activityCount,
  accessProfile,
  stopped,
  onAccessProfile,
  onSearch,
  onAbout,
  onMascot,
  mascotOpen,
  onNotifications,
  onProfile,
  updateAvailable,
  theme,
  onTheme,
  live,
  onStart,
  onStop,
}: {
  workspaceTitle: string;
  userName: string;
  sys: SystemInfo | null;
  activityCount: number;
  accessProfile: AccessProfile;
  stopped: boolean;
  onAccessProfile: (profile: "read_write" | "read_only" | "off") => void;
  onSearch: () => void;
  onAbout: () => void;
  onMascot: () => void;
  mascotOpen: boolean;
  onNotifications: () => void;
  onProfile: () => void;
  updateAvailable: boolean;
  theme: Theme;
  onTheme: () => void;
  live: boolean;
  onStart: () => void;
  onStop: () => void;
}) {
  const initials = userInitials(userName);
  return (
    <header className="header">
      <button className="brand" onClick={onAbout} title="About Nexonic AI & Nexonic Technologies">
        <Mark />
        <div><SplitText as="b" text="NEXONIC" delay={60} stagger={40} /><span>INTELLIGENCE</span></div>
      </button>
      <div className="title">
        <SplitText key={workspaceTitle} as="h1" text={workspaceTitle} delay={180} stagger={14} />
        <p>{["Autonomous Intelligence", "Encrypted Local Memory", "Built Around You"].map((w, i) => (
          <span key={w} className={`tag-word${i === 2 ? " tag-ext" : ""}`} style={{ animationDelay: `${520 + i * 140}ms` }}>{i > 0 && <i>·</i>}{w}</span>
        ))}</p>
      </div>
      <div className="access-bar" role="group" aria-label="One-click access permission mode">
        <button
          type="button"
          className={`access-pill ${accessProfile === "read_write" ? "on rw" : ""}`}
          disabled={stopped}
          aria-pressed={accessProfile === "read_write"}
          onClick={() => onAccessProfile("read_write")}
          title="Full Read & Write access to everything"
        >
          Full RW
        </button>
        <button
          type="button"
          className={`access-pill ${accessProfile === "read_only" ? "on ro" : ""}`}
          disabled={stopped}
          aria-pressed={accessProfile === "read_only"}
          onClick={() => onAccessProfile("read_only")}
          title="Full Read-Only perception of everything (no automation/writes)"
        >
          Read-Only
        </button>
        <button
          type="button"
          className={`access-pill ${accessProfile === "off" ? "on off" : ""}`}
          aria-pressed={accessProfile === "off"}
          onClick={() => onAccessProfile("off")}
          title="Turn off all permissions"
        >
          Off
        </button>
      </div>
      <button className={`session-btn ${live ? "on" : ""}`} onClick={live ? onStop : onStart}
        aria-label={live ? "Stop Nexonic AI: end this session" : "Start Nexonic AI"}
        title={live ? `End the session: stops ${ai()}'s voice and the microphone` : `Start a session with ${ai()}`}>
        <span className="session-dot" aria-hidden="true" />
        <Icon name={live ? "stop" : "play"} size={13} />
        <span>{live ? "Stop" : "Start"}<em className="header-ext"> Nexonic AI</em></span>
      </button>
      <button className="search" onClick={onSearch} aria-label="Search memories, files, tasks">
        <Icon name="search" /> <span>Search<em className="header-ext"> memories, files, tasks</em>…</span> <kbd>{isAppleOs(sys?.osName) ? "⌘ K" : "Ctrl K"}</kbd>
      </button>
      {!inDesktop() && <span className="preview-chip" title="Browser preview · desktop services unavailable">Preview</span>}
      <button className="icon-btn plain" onClick={onAbout} aria-label="About and updates" title="About Nexonic AI & Check Updates">
        <Icon name="info" size={19} />
        {updateAvailable && <i className="upd-dot" />}
      </button>
      <button
        className={`icon-btn plain${mascotOpen ? " on" : ""}`}
        onClick={onMascot}
        aria-label={`Toggle interactive ${ai()} Mascot`}
        title={`Toggle interactive ${ai()} Mascot (M69)`}
      >
        <Icon name="spark" size={19} />
      </button>
      <button className="icon-btn plain" onClick={onTheme} aria-label={`Switch to ${theme === "dark" ? "light" : "dark"} theme`}>
        <Icon name={theme === "dark" ? "sun" : "moon"} size={20} />
      </button>
      <button
        className="icon-btn plain"
        onClick={onNotifications}
        aria-label={activityCount > 0 ? `Notifications (${activityCount})` : "Notifications (none)"}
        title="Open Activity Center"
      >
        <Icon name="bell" size={20} />
      </button>
      <button
        className={`avatar${initials ? " named" : ""}`}
        onClick={onProfile}
        aria-label={userName ? `Profile: ${userName}` : "Workspace & profile settings"}
        title={userName ? `${userName} · Workspace & profile settings` : "Workspace & profile settings"}
      >
        {initials || <Icon name="user" size={20} />}
      </button>
    </header>
  );
}

function Panel({ icon, title, meta, children }: { icon: IconName; title: string; meta?: ReactNode; children: ReactNode }) {
  return (
    <article className="panel" data-spot>
      <header><Icon name={icon} /><SplitText as="h3" text={title} delay={560} stagger={12} />{meta && <span className="meta">{meta}</span>}</header>
      {children}
    </article>
  );
}

function FocusPanel() {
  const [browserTasks, setBrowserTasks] = usePersisted<Task[]>("focus", []);
  const [desktopTasks, setDesktopTasks] = useState<Task[]>([]);
  // Edits are held back until the stored list has loaded, so a fast first
  // edit can never be overwritten by (or overwrite) the saved focus list.
  const [loaded, setLoaded] = useState(false);
  const [draft, setDraft] = useState("");
  const desktop = inDesktop();
  const tasks = desktop ? desktopTasks : browserTasks;

  useEffect(() => {
    if (!desktop) return;
    let active = true;
    void ipc.kvGet("focus").then((raw) => {
      if (!active) return;
      setLoaded(true);
      if (raw) {
        try {
          const parsed = JSON.parse(raw) as Task[];
          if (Array.isArray(parsed)) {
            setDesktopTasks(parsed);
            return;
          }
        } catch {
          /* ignore malformed stored value */
        }
      }
      try {
        const legacy = localStorage.getItem("nexonic:focus");
        if (legacy) {
          const parsed = JSON.parse(legacy) as Task[];
          if (Array.isArray(parsed) && parsed.length > 0) {
            setDesktopTasks(parsed);
            void ipc.kvSet("focus", JSON.stringify(parsed)).then(() => {
              localStorage.removeItem("nexonic:focus");
            });
          }
        }
      } catch {
        /* localStorage unavailable */
      }
    });
    return () => { active = false; };
  }, [desktop]);

  const updateTasks = (updater: (prev: Task[]) => Task[]) => {
    if (!desktop) {
      setBrowserTasks(updater);
      return;
    }
    if (!loaded) return;
    setDesktopTasks(updater);
  };

  // Persist after React commits the change (side effects stay out of updaters).
  const saved = useRef<string | null>(null);
  useEffect(() => {
    if (!desktop || !loaded) return;
    const json = JSON.stringify(desktopTasks);
    if (saved.current === null) { saved.current = json; return; }
    if (json === saved.current) return;
    saved.current = json;
    void ipc.kvSet("focus", json);
  }, [desktop, loaded, desktopTasks]);

  const done = tasks.filter((t) => t.done).length;
  const add = () => {
    const text = draft.trim();
    if (!text) return;
    updateTasks((t) => [...t, { id: crypto.randomUUID(), text, done: false }]);
    setDraft("");
  };
  return (
    <Panel icon="target" title="Today's Focus" meta={tasks.length ? <><CountUp value={done} />&nbsp;of&nbsp;<CountUp value={tasks.length} />&nbsp;completed</> : undefined}>
      {tasks.length > 0 && <div className="progress"><i style={{ width: `${(done / tasks.length) * 100}%` }} /></div>}
      <ul className="tasks">
        {tasks.map((t) => (
          <li key={t.id}>
            <label>
              <input type="checkbox" checked={t.done} onChange={() => updateTasks((all) => all.map((x) => x.id === t.id ? { ...x, done: !x.done } : x))} />
              <span>{t.text}</span>
            </label>
            <button className="ghost" aria-label={`Remove ${t.text}`} onClick={() => updateTasks((all) => all.filter((x) => x.id !== t.id))}><Icon name="x" size={14} /></button>
          </li>
        ))}
      </ul>
      {tasks.length === 0 && <p className="empty">Nothing planned yet. Add what matters today.</p>}
      <form className="add" onSubmit={(e) => { e.preventDefault(); add(); }}>
        <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Add a focus item" aria-label="New focus item" />
        <button type="submit" aria-label="Add"><Icon name="plus" size={16} /></button>
      </form>
    </Panel>
  );
}

function CollabPanel({
  onAction,
  onTool,
  agent,
  onRunAction,
  turns,
  busy,
  ready,
  onStop,
  onClear,
  onGoOn,
  onIntel,
  chat,
  saving,
}: {
  onAction: (id: number, a: TurnAction) => void;
  onTool: (id: number, index: number, t: TurnTool) => void;
  agent: ReturnType<typeof useAgentChain>;
  onRunAction: () => (succeeded?: boolean) => void;
  turns: Turn[];
  busy: boolean;
  ready: boolean;
  onStop: () => void;
  /** A new conversation. */
  onClear: () => void;
  onGoOn: () => void;
  onIntel: () => void;
  chat: ReturnType<typeof useSavedChat>;
  saving: boolean;
}) {
  const [history, setHistory] = useState(false);
  const { watch, operating } = agent;
  const end = useRef<HTMLLIElement>(null);
  const last = turns[turns.length - 1];
  // Also when only a step to approve was added to the reply.
  const settled = `${last?.streaming}|${last?.cut}|${last?.error}|${last?.action?.state}|${last?.tools?.map((t) => t.state).join()}`;
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [turns.length, last?.text, settled]);
  const watchToggle = (
    <label className="watch-wrap" title="Watch mode: let Nexo click, type and open apps step by step while you watch. Sending, buying, deleting and passwords still ask.">
      <span className="watch-label">Watch</span>
      <button
        type="button"
        className={`pill watch-toggle ${watch ? "on" : ""}`}
        role="switch"
        aria-checked={watch}
        aria-label="Watch mode"
        onClick={() => agent.setWatch(!watch)}
      >
        Watch mode {watch ? "on" : "off"}
      </button>
    </label>
  );
  const meta = (
    <>
      {watchToggle}
      {busy
        ? <button className="panel-stop" onClick={onStop} title="Stop the reply" aria-label="Stop the reply"><Icon name="stop" size={12} /></button>
        : turns.length > 0
          ? <button className="ghost chat-clear" onClick={() => { setHistory(false); onClear(); }} title="Start a new conversation"><Icon name="plus" size={12} />New</button>
          : <><span className={`dot ${ready ? "" : "off"}`} />{ready ? "Ready" : "No model"}</>}
      {inDesktop() && !busy && <button className="ghost chat-clear" aria-expanded={history} onClick={() => setHistory((h) => !h)}><Icon name="layers" size={12} />History</button>}
    </>
  );
  return (
    <Panel icon="chat" title="Conversation" meta={meta}>
      {history && !busy ? (
        <Suspense fallback={null}><ChatHistory current={chat.id.current} saving={saving} onClose={() => setHistory(false)} onGone={chat.gone}
          onOpen={(id, saved) => { agent.halt(); if (chat.open(id, saved)) setHistory(false); }} /></Suspense>
      ) : turns.length === 0 ? (
        <div className="empty-state">
          <div className="core-solo-badge"><span className="c-core">{ai().slice(0, 1).toUpperCase() || "N"}</span></div>
          {ready ? (
            <>
              <p>Say something below. {ai()} answers with unified reasoning, encrypted memory, and on-device voice.</p>
              <small>Replies come from the brain chosen in Intelligence, streamed as they are written.</small>
            </>
          ) : (
            <>
              <p>Choose a brain in <button className="link" onClick={onIntel}>Intelligence</button> to talk to {ai()}.</p>
              <small>On this computer (offline) or a cloud provider with your own key.</small>
            </>
          )}
        </div>
      ) : (
        <ul className="chat" aria-live="polite">
          {turns.map((t) => t.internal ? (
            <li key={t.id} className="chat-turn agent-step" aria-label="Agent step">
              <small className="chat-attach" title={t.context?.text.slice(0, 400)}><Icon name="crosshair" size={11} />{t.context?.label ?? "Tool results"} → {t.text.split(":")[0]}</small>
            </li>
          ) : (
            <li key={t.id} className={`chat-turn ${t.who.toLowerCase()}`}>
              <b>{t.who}</b>
              {t.context && <small className="chat-attach" title={t.context.text.slice(0, 400)}><Icon name="crosshair" size={11} />{t.context.label}</small>}
              {t.context?.image && <img className="chat-pic" src={t.context.image} alt={`${t.context.label}: the picture sent`} />}
              {t.reasoning && (
                <details className="chat-reasoning" open={t.streaming && !t.text}>
                  <summary>{t.streaming && !t.text ? "Reasoning step by step…" : "Reasoning & self-check"}</summary>
                  <p>{t.reasoning}</p>
                </details>
              )}
              {t.plan && t.plan.length > 0 && (
                <ol className="chat-plan" aria-label="Execution plan">
                  {t.plan.map((s, idx) => (
                    <li key={`${idx}-${s.text}`} className={s.checked ? "checked" : ""}>
                      <span>{s.checked ? "✓" : `${idx + 1}.`}</span>
                      <span>{s.text}</span>
                    </li>
                  ))}
                </ol>
              )}
              {t.text ? (t.who === "You" ? <p dir="auto">{t.text}</p> : <Reply text={t.text} streaming={t.streaming} />) : t.streaming ? <p className="muted">{t.reasoning ? "Drafting answer…" : "Thinking…"}</p> : null}
              {t.tools && t.tools.length > 0 && t.who !== "You" && (
                <ToolBatch tools={t.tools} busyReply={busy} operating={operating && t.id === last?.id} onSettle={(i, next) => onTool(t.id, i, next)} onContinue={agent.continueWith} />
              )}
              {t.action && t.who !== "You" && <ActionChip who={t.who} action={t.action} onSettle={(a) => onAction(t.id, a)} onRunAction={onRunAction} onHeld={agent.hold} watch={operating && t.id === last?.id} paused={agent.paused} />}
              {t.error && <p className="chat-error">{t.error}</p>}
              {t.note && !t.streaming && <small className="chat-note" title={t.note}>The chosen brain was unavailable; this one answered instead.</small>}
              {t.cut && !t.streaming && (
                <small className="chat-note">This answer reached its length limit.{t.id === last?.id && !busy && <>{" "}<button type="button" className="link" onClick={onGoOn}>Go on</button></>}</small>
              )}
              {t.brain && !t.streaming && <small>{t.brain}{t.remembered ? ` · remembered ${t.remembered} ${t.remembered === 1 ? "thing" : "things"}` : ""}{t.text && <> · <CopyButton text={t.text} /></>}</small>}
            </li>
          ))}
          <OperatingBanner agent={agent} as="li" className="chat-turn watch-banner" onStop={() => { agent.halt(); onStop(); }} />
          {agent.note && <li className="chat-turn agent-step" role="status"><small>{agent.note}</small></li>}
          <li ref={end} aria-hidden="true" />
        </ul>
      )}
    </Panel>
  );
}

const fmtGB = (n: number) => `${(n / 1024 ** 3).toFixed(2)} GB`;

function IntelligenceModal({
  status,
  providerInfo,
  sys,
  onStatus,
  onProviderStatus,
  onOpenRouter,
  onClose,
  embedded = false,
}: {
  status: BrainStatus | null;
  providerInfo: ProviderStatus | null;
  sys: SystemInfo | null;
  onStatus: (s: BrainStatus) => void;
  onProviderStatus: (s: ProviderStatus) => void;
  onOpenRouter: () => void;
  onClose: () => void;
  embedded?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(!embedded, dialogRef);
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [models, setModels] = useState<Record<string, string>>({});
  const [scope, setScope] = useState<"all" | "local" | "cloud">("all");
  const [testing, setTesting] = useState<string | null>(null);
  const [testNote, setTestNote] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [error, setError] = useState<string | null>(null);
  const run = (p: Promise<BrainStatus | null>) =>
    void p.then((s) => { if (s) { onStatus(s); setError(null); } }).catch((e) => setError(String(e)));
  const local = status?.local;
  const [dl, setDl] = useState<ModelProgress | null>(null);
  const download = () => {
    setDl({ stage: "downloading", doneBytes: 0, totalBytes: local?.sizeBytes ?? 0 });
    void ipc.brainDownloadLocal(setDl)
      .then((s) => { if (s) onStatus(s); setError(null); })
      .catch((e) => setError(String(e)))
      .finally(() => setDl(null));
  };
  const verify = (id: string) => {
    setTesting(id);
    setError(null);
    void ipc.brainTestProvider(id)
      .then((reply) => { if (reply) setTestNote((t) => ({ ...t, [id]: { ok: true, text: reply } })); })
      .catch((e) => setTestNote((t) => ({ ...t, [id]: { ok: false, text: String(e) } })))
      .finally(() => setTesting(null));
  };
  const toggleAllowPaid = (allow: boolean) => {
    void ipc.setRouterPolicy(allow, providerInfo?.preferredModel ?? null)
      .then(async (p) => {
        if (p) onProviderStatus(p);
        const b = await ipc.brainStatus();
        if (b) onStatus(b);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  };
  const localNote = !status
    ? "Open the desktop app to manage models."
    : !local?.supported
      ? "Not available on this computer."
      : !local.installed
        ? "Not downloaded yet. Download it once to think offline, with nothing leaving this computer."
        : local.loaded
          ? `Loaded · ${local.contextTokens?.toLocaleString() ?? "—"} token memory`
          : "Installed · loads on the first message (about a second)";
  const summary = describeActiveBrain(status);
  const chain = buildFallbackChain(status);
  const body = (
    <>
      {!embedded && (
        <header>
          <Icon name="intelligence" size={22} />
          <div>
            <h3>Intelligence</h3>
            <small>Choose the brain {ai()} thinks with</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
      )}

        <div className={`intel-summary ${summary.ready ? "" : "warn"}`}>
          <div>
            <b>{summary.label}</b>
            <div className="intel-tags">
              <span className={summary.ready ? "free-tag" : "key-tag"}>{summary.ready ? "Ready" : "Setup needed"}</span>
              <small>{summary.privacyTag} · {summary.visionTag}</small>
            </div>
          </div>
          {summary.nextAction === "download" && !dl && (
            <button type="button" className="primary-btn" onClick={download}>
              Download offline ({local ? fmtGB(local.sizeBytes) : "1.19 GB"})
            </button>
          )}
          {summary.nextAction === "key" && (
            <button type="button" className="secondary" onClick={() => setScope("cloud")}>Jump to Cloud APIs</button>
          )}
        </div>

        <div className="intel-tabs" role="tablist" aria-label="Brain category">
          {(["all", "local", "cloud"] as const).map((tab) => (
            <button key={tab} type="button" role="tab" aria-selected={scope === tab}
              className={scope === tab ? "on" : ""} onClick={() => setScope(tab)}>
              {tab === "all" ? "All brains" : tab === "local" ? "On-device" : "Cloud APIs"}
            </button>
          ))}
        </div>

        {scope !== "cloud" && (
          <>
            <label className={`brain-card ${status?.active === "local" ? "on" : ""}`}>
              <input type="radio" name="brain" aria-label={`Use on-device ${local?.name ?? "Qwen3.5 2B"}`} checked={status?.active === "local"} disabled={!status}
                onChange={() => run(ipc.brainSetActive("local"))} />
              <div>
                <b>
                  On this computer · {local?.name ?? "Qwen3.5 2B"}
                  {local?.installed && local.supported && <span className="free-tag">Installed</span>}
                </b>
                <small>Offline and private: nothing leaves this computer. {local ? `${fmtGB(local.sizeBytes)} · ${local.licence}` : ""}{sys ? ` · ${formatBytes(sys.memoryBytes)} memory` : ""}</small>
                <small className={local?.installed && local.supported ? "ok" : "warn"}>{localNote}</small>
                {local?.memoryTier && (
                  <small className={local.recommendedLocal === false ? "warn" : "muted"}>
                    {local.memoryTier}{local.memoryNote ? ` — ${local.memoryNote}` : ""}
                  </small>
                )}
                {status && local?.supported && !local.installed && (dl ? (
                  <div className="model-dl" role="progressbar" aria-label="Downloading the on-device model" aria-valuemin={0} aria-valuemax={100}
                    aria-valuenow={dl.totalBytes ? Math.round((dl.doneBytes / dl.totalBytes) * 100) : 0}>
                    <i style={{ width: `${dl.totalBytes ? Math.max(3, Math.round((dl.doneBytes / dl.totalBytes) * 100)) : 3}%` }} />
                    <small>{dl.stage === "verifying" ? "Checking the download…" : `${fmtGB(dl.doneBytes)} of ${fmtGB(dl.totalBytes)}`}</small>
                  </div>
                ) : (
                  <button type="button" className="primary-btn model-dl-btn" onClick={(e) => { e.preventDefault(); download(); }}>
                    Download ({local ? fmtGB(local.sizeBytes) : "1.19 GB"})
                  </button>
                ))}
                {status && local?.installed && local.supported && (
                  <div className="brain-row">
                    <button type="button" className="secondary" disabled={testing === "local"}
                      onClick={(e) => { e.preventDefault(); verify("local"); }}>
                      {testing === "local" ? "Checking…" : "Verify file"}
                    </button>
                    {testNote.local && <small className={testNote.local.ok ? "ok" : "warn"}>{testNote.local.text}</small>}
                  </div>
                )}
                {local?.embeddings && <small className="ok">Memory recall by meaning: on this computer ({"multilingual-E5-small"})</small>}
              </div>
            </label>
            <Suspense fallback={null}>
              <LocalRuntimesPanel status={status} onStatus={onStatus} />
            </Suspense>
          </>
        )}

        {scope !== "local" && (
          <>
            <h4 className="intel-h">Cloud · your own key</h4>
            {(status?.providers ?? []).map((p) => {
              const currentModel = models[p.id] ?? p.model;
              const note = testNote[p.id];
              return (
                <div key={p.id} className={`brain-card ${status?.active === p.id ? "on" : ""}`}>
                  <input type="radio" name="brain" aria-label={`Use ${p.name}`} checked={status?.active === p.id}
                    onChange={() => run(ipc.brainSetActive(p.id))} />
                  <div>
                    <b>
                      {p.name}
                      {p.free && <span className="free-tag">Free key</span>}
                      {p.hasKey && <span className="key-tag">Key saved</span>}
                      {p.seesPictures && <span className="free-tag">Vision</span>}
                    </b>
                    <small>{p.note} <a href={p.keyUrl} target="_blank" rel="noreferrer">Get a key <Icon name="external" size={11} /></a></small>
                    {p.id === "openrouter" && (
                      <>
                        <label className="brain-guard">
                          <input type="checkbox" checked={!!status?.openrouterAllowPaid}
                            onChange={(e) => toggleAllowPaid(e.target.checked)} />
                          <span>{status?.openrouterAllowPaid ? "Paid OpenRouter models allowed" : "Free-only cost guard active (paid models blocked)"}</span>
                        </label>
                        <button type="button" className="link brain-more" onClick={onOpenRouter}>Browse live free-model catalogue…</button>
                      </>
                    )}
                    <div className="brain-row">
                      <input type="password" autoComplete="off" spellCheck={false} placeholder={p.hasKey ? "Replace key…" : "Paste API key"}
                        aria-label={`${p.name} API key`} value={keys[p.id] ?? ""} onChange={(e) => setKeys((k) => ({ ...k, [p.id]: e.target.value }))} />
                      <button type="button" className="secondary" disabled={!(keys[p.id] ?? "").trim()}
                        onClick={() => { run(ipc.brainSaveKey(p.id, keys[p.id] ?? "")); setKeys((k) => ({ ...k, [p.id]: "" })); }}>Save</button>
                      {p.hasKey && (
                        <button type="button" className="secondary" disabled={testing === p.id}
                          onClick={() => verify(p.id)}>{testing === p.id ? "Testing…" : "Test"}</button>
                      )}
                      {p.hasKey && <button type="button" className="ghost" onClick={() => run(ipc.brainClearKey(p.id))}>Remove</button>}
                    </div>
                    {p.presets.length > 0 && (
                      <div className="brain-presets" aria-label={`${p.name} presets`}>
                        {p.presets.map((preset) => (
                          <button key={preset.id} type="button"
                            className={`brain-preset ${currentModel === preset.id ? "on" : ""}`}
                            onClick={() => { setModels((m) => ({ ...m, [p.id]: preset.id })); run(ipc.brainSetModel(p.id, preset.id)); }}>
                            {preset.label}
                          </button>
                        ))}
                      </div>
                    )}
                    <div className="brain-row">
                      <input spellCheck={false} aria-label={`${p.name} model`} value={currentModel}
                        onChange={(e) => setModels((m) => ({ ...m, [p.id]: e.target.value }))}
                        onBlur={() => { const v = models[p.id]; if (v !== undefined && v !== p.model) run(ipc.brainSetModel(p.id, v || p.defaultModel)); }} />
                      <small>model</small>
                    </div>
                    {note && <small className={note.ok ? "ok" : "warn"}>{note.text}</small>}
                  </div>
                </div>
              );
            })}
          </>
        )}

        <h4 className="intel-h">Reasoning &amp; fallback</h4>
        <label className="brain-card fallback">
          <input type="checkbox" checked={status ? status.showReasoning : true} disabled={!status}
            onChange={(e) => run(ipc.brainSetReasoning(e.target.checked))} />
          <div>
            <b>Visible step-by-step reasoning on complex asks</b>
            <small>Allows Nexo to verify facts, edge cases, and multi-step plans inside a collapsible self-check block before replying.</small>
          </div>
        </label>
        <label className="brain-card fallback">
          <input type="checkbox" checked={!!status?.autoRoute} disabled={!status}
            onChange={(e) => run(ipc.brainSetAutoRoute(e.target.checked))} />
          <div>
            <b>Pick the brain for each task</b>
            <small>Quick questions are answered on this computer; long, complex or picture questions go to your connected cloud brain (when you saved a key). Each reply shows which brain answered.</small>
          </div>
        </label>
        <label className="brain-card fallback">
          <input type="checkbox" checked={!!status?.fallbackAny} disabled={!status}
            onChange={(e) => run(ipc.brainSetFallback(e.target.checked))} />
          <div>
            <b>Also try my other connected cloud providers</b>
            <small>The brain on this computer is always tried first (nothing leaves your computer). Turn this on to also try the other providers you saved a key for; your conversation is then sent to that provider.</small>
            {chain.length > 0 && <small className="brain-chain">Order: {chain.join(" → ")}</small>}
          </div>
        </label>
        {error && <p className="chat-error" role="alert">{error}</p>}
        <p className="muted intel-foot">Keys are stored in your system credential vault and sent only to the provider you choose. Cloud replies send your conversation to that provider.</p>
    </>
  );

  if (embedded) {
    return (
      <section className="about-dialog intel-dialog" aria-label="Intelligence">
        {body}
      </section>
    );
  }

  return (
    <div className="scrim" onClick={onClose}>
      <div
        ref={dialogRef}
        className="about-dialog intel-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Intelligence"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}
      >
        {body}
      </div>
    </div>
  );
}

function MemoryPanel({
  info,
  memories,
  consent,
  onConsent,
  onReview,
  onForget,
}: {
  info: MemorySummary | null;
  memories: MemoryView[];
  consent: boolean | null;
  onConsent: (on: boolean) => void;
  onReview: () => void;
  onForget: (id: number) => void;
}) {
  const count = info?.userVisible ?? null;
  return (
    <Panel icon="memory" title="Memories" meta={count === null ? "—" : <><CountUp value={count} />&nbsp;stored · <button className="link" onClick={onReview}>Review</button></>}>
      {consent !== null && (
        <div className="mem-consent">
          <span>
            <b>Remember conversations</b>
            <small>{consent ? "On · kept encrypted on this computer" : "Off · only \u201cremember that\u2026\u201d is kept"}</small>
          </span>
          <button className={`pill ${consent ? "on" : ""}`} role="switch" aria-checked={consent}
            aria-label="Remember our conversations" onClick={() => onConsent(!consent)}>{consent ? "On" : "Off"}</button>
        </div>
      )}
      {memories.length > 0 ? (
        <ul className="tasks mem-list">
          {memories.map((m) => (
            <li key={m.id}>
              <span className={`mem-tag ${m.domain}`}>{m.domain}</span>
              <span className="mem-text" title={m.text}>{m.text}</span>
              <button className="ghost" aria-label={`Forget memory ${m.id}`} onClick={() => onForget(m.id)}>
                <Icon name="x" size={14} />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <div className="empty-state">
          <p>{count === null ? "Memory engine not reachable in this preview." : info?.storage_error ? "Encrypted storage could not open, so nothing is saved after you quit. Your existing data was not touched." : info?.persistent ? "No memories yet · encrypted SQLite active." : "No memories yet."}</p>
          <small>Private memories for {ai()} stay separate from shared memory. You can review, correct or delete anything.</small>
        </div>
      )}
    </Panel>
  );
}

const AWARE: Capability[] = ["Camera", "Microphone", "Screen", "Applications", "FilesAndFolders", "WebsiteContext"];
const AWARE_ICON: Record<string, IconName> = { Camera: "camera", Microphone: "mic", Screen: "screen", Applications: "apps", FilesAndFolders: "folder", WebsiteContext: "world" };

function AwarenessPanel({ perms, setPerms, sys }: { perms: PermissionsView | null; setPerms: (p: PermissionsView | null) => void; sys: SystemInfo | null }) {
  const granted = useMemo(() => new Map(perms?.items.map((i) => [i.capability, i.granted])), [perms]);
  return (
    <Panel icon="radar" title="Awareness & System" meta={perms?.stopped
      ? <button className="panel-stop resume" onClick={() => void ipc.resume().then(setPerms)}>Stopped · Resume</button>
      : <button className="panel-stop" disabled={!perms} title="Emergency stop: revoke everything" aria-label="Emergency stop" onClick={() => void ipc.emergencyStop().then(setPerms)}><Icon name="stop" size={12} /></button>}>
      <ul className="aware">
        {AWARE.map((c) => {
          const on = granted.get(c) ?? false;
          return (
            <li key={c}>
              <Icon name={AWARE_ICON[c]!} size={16} />
              <span>{capabilityLabel[c]}</span>
              <button className={`pill ${on ? "on" : ""}`} role="switch" aria-checked={on} disabled={!perms}
                aria-label={`${capabilityLabel[c]} access`}
                onClick={() => void ipc.setPermission(c, !on).then(setPerms)}>{on ? "Active" : "Off"}</button>
            </li>
          );
        })}
        <li className="local">
          <Icon name="chip" size={16} /><span>Local Processing</span>
          <em><span className={`dot ${sys ? "" : "off"}`} />{sys ? `On (${chipShort(sys.chip, sys.osName)})` : "—"}</em>
          <Icon name="chev" size={14} />
        </li>
      </ul>
    </Panel>
  );
}

function Dock({
  live,
  prefill,
  onDraft,
  onSend,
  ready,
  busy,
  onIntel,
  heard,
  mic,
  onMic,
  notice,
  reading,
  onPickContext,
}: {
  live: boolean;
  /** Text put into the message box from elsewhere (e.g. proactive suggestion). */
  prefill: { text: string; at: number };
  onDraft: (text: string) => void;
  onSend: (text: string) => void;
  ready: boolean;
  busy: boolean;
  onIntel: () => void;
  /** Words recognised while the user talks (or the finished phrase to review). */
  heard: { text: string; at: number };
  mic: ListenPhase;
  onMic: () => void;
  notice: Notice | null;
  /** Which context is being read right now. */
  reading: ContextKind | null;
  onPickContext: (c: ContextMenuChoice) => void;
}) {
  const [menu, setMenu] = useState(false);
  const [text, setText] = useState("");
  const [note, setNote] = useState<string | null>(null);
  useEffect(() => {
    if (!prefill.at) return;
    setText(prefill.text);
    onDraft(prefill.text);
    window.setTimeout(() => document.querySelector<HTMLInputElement>(".talk input")?.focus(), 60);
  }, [prefill, onDraft]);
  useEffect(() => {
    if (!heard.at) return;
    setText(heard.text);
    onDraft(heard.text);
  }, [heard, onDraft]);
  const micLabel = mic === "listening" ? "Listening · click when you are done"
    : mic === "starting" ? "Starting the microphone…"
    : mic === "finishing" ? "Finishing what you said…"
    : `Talk to ${ai()}`;
  const hint = useCycle([`Ask ${ai()} anything…`, `Ask ${ai()} to plan your morning…`, `Ask ${ai()} to review your project…`, `Ask ${ai()} to automate a workflow…`], 4200);
  const voicePrompt = heard.text
    ? heard.text
    : mic === "listening"
      ? `Listening… speak naturally to ${ai()}`
      : mic === "starting"
        ? "Starting microphone…"
        : mic === "finishing"
          ? "Finishing what you said…"
          : `Tap the mic to speak with ${ai()}`;

  const focusControl = (
    <ContextTrigger
      reading={reading}
      onPick={onPickContext}
      menuOpen={menu}
      onMenuOpen={setMenu}
    />
  );

  const dockNotes = (
    <>
      {note && !ready && <p className="dock-note" role="status">{note} <button className="link" onClick={() => { setNote(null); onIntel(); }}>Open Intelligence</button></p>}
      {!note && notice && (
        <p className="dock-note" role="status">{notice.text}{" "}
          {notice.action && <button className="link" onClick={notice.action.run}>{notice.action.label}</button>}
        </p>
      )}
    </>
  );

  if (!live) {
    return (
      <footer className="dock dock--voice">
        <div className="voice-console">
          <span className="voice-wave-glyph" aria-hidden="true"><Icon name="wave" size={20} /></span>
          <div className="voice-console-copy">
            <span className="voice-console-tag"><i className={`dot ${mic !== "idle" ? "" : "off"}`} />{mic !== "idle" ? "Voice Session" : "Voice Chat"}</span>
            <p className="voice-console-prompt">{voicePrompt}</p>
          </div>
          <button type="button" className="voice-hero-btn" data-state={mic} aria-pressed={mic !== "idle"} aria-label={micLabel} title={micLabel} onClick={onMic}>
            <span className="voice-hero-ring" aria-hidden="true" />
            <Icon name="mic" size={20} />
            <span>{mic === "listening" ? "Listening…" : mic === "starting" ? "Starting…" : mic === "finishing" ? "Finishing…" : "Talk by Voice"}</span>
          </button>
          {focusControl}
        </div>
        {dockNotes}
      </footer>
    );
  }

  return (
    <footer className="dock">
      <div className="talk-wrap">
        <form className="talk" onSubmit={(e) => {
          e.preventDefault();
          if (!text.trim() || busy) return;
          if (!ready) { setNote(`Choose a brain in Intelligence to talk to ${ai()}.`); return; }
          onSend(text);
          setText("");
          onDraft("");
        }}>
          <Icon name="wave" size={24} />
          <span className="talk-field">
            <input value={text} onChange={(e) => { setText(e.target.value); onDraft(e.target.value); setNote(null); }} aria-label={`Message to ${ai()}`} />
            {!text && <span className="talk-hint" aria-hidden="true"><RollText value={hint} /></span>}
          </span>
          <button type="button" className="mic" data-state={mic} aria-pressed={mic !== "idle"} aria-label={micLabel} title={micLabel} onClick={onMic}><Icon name="mic" size={22} /></button>
        </form>
        {focusControl}
      </div>
      {dockNotes}
    </footer>
  );
}

function Inspector({ node, onOpenScreen, onClose }: { node: { id: CognitiveNodeId; icon: IconName; owner: string; status: string; active: boolean; ready: boolean }; onOpenScreen: (s: Screen) => void; onClose: () => void }) {
  const dest = NODE_SCREENS[node.id];
  return (
    <aside className="inspector" role="dialog" aria-label={`${node.id} inspector`}>
      <header>
        <Icon name={node.icon} />
        <h3>{node.id}</h3>
        <span className={`pill ${node.active || node.ready ? "on" : ""}`}>{node.active ? "Live" : node.ready ? "Ready" : "Off"}</span>
        <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
      </header>
      <dl>
        <dt>Status</dt><dd>{node.status}</dd>
        <dt>Powered by</dt><dd>{node.owner}</dd>
      </dl>
      <p className="muted">This node lights up only for real events from its service. Drag any node to reposition it, or double-click to reset.</p>
      <div className="row-actions">
        <button type="button" className="secondary" onClick={() => onOpenScreen(dest.screen)}>{dest.label}</button>
      </div>
    </aside>
  );
}

/** New-release prompt: shown when a signed update is available. */
function UpdatePrompt({ offer, installing, onInstall, onLater }: { offer: UpdateOffer; installing: number | null; onInstall: () => void; onLater: () => void }) {
  const busy = installing !== null;
  return (
    <aside className="update-prompt" role="dialog" aria-live="polite" aria-label={`Nexonic AI ${offer.version} is available`}>
      <div className="update-prompt-head">
        <span className="update-prompt-icon" aria-hidden="true"><Icon name="refresh" size={16} /></span>
        <div>
          <b>Nexonic AI {offer.version} is ready</b>
          <small>You have {offer.current}. {busy ? "Installing; the app restarts when done." : "Update now or later from the menu."}</small>
        </div>
      </div>
      {offer.notes && !busy && <p className="update-prompt-notes">{offer.notes}</p>}
      {busy ? (
        <div className="update-prompt-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((installing ?? 0) * 100)}>
          <i style={{ width: `${Math.max(4, Math.round((installing ?? 0) * 100))}%` }} />
        </div>
      ) : (
        <div className="update-prompt-actions">
          <button type="button" className="primary-btn" onClick={onInstall}>Update now</button>
          <button type="button" className="secondary" onClick={onLater}>Later</button>
        </div>
      )}
    </aside>
  );
}

function AboutModal({
  sys,
  autoUpdate,
  onAutoUpdate,
  updateInfo,
  onCheckUpdates,
  onClose,
  embedded = false,
}: {
  sys: SystemInfo | null;
  autoUpdate: boolean;
  onAutoUpdate: (v: boolean) => void;
  updateInfo: UpdateStatus | null;
  onCheckUpdates: () => void;
  onClose: () => void;
  embedded?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(!embedded, dialogRef);

  const body = (
    <>
      <header>
        <Mark />
        <div>
          <h3>Nexonic AI</h3>
          <small>Built by Nexonic Technologies · v{sys?.appVersion ?? "0.1.0"}</small>
        </div>
        {!embedded && <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>}
      </header>
      <p className="about-lead">
        <b>{ai()}</b> — an autonomous intelligence engine built around privacy-by-default engineering,
        encrypted local memory, and on-device Apple Silicon execution.
      </p>
      <dl className="about-meta">
        <dt>Company</dt><dd>Nexonic Technologies (founded by Shahrukh Khalid)</dd>
        <dt>Website</dt><dd><a href="https://nexonictechnologies.com/" target="_blank" rel="noreferrer">nexonictechnologies.com <Icon name="external" size={12} /></a></dd>
        <dt>Open Source</dt><dd><a href="https://github.com/nexonic-technologies/Nexonic-AI" target="_blank" rel="noreferrer">github.com/nexonic-technologies/Nexonic-AI <Icon name="external" size={12} /></a></dd>
        <dt>Licence</dt><dd>AGPL-3.0-only</dd>
      </dl>
      <div className="about-updates">
        <div>
          <b>Software Updates</b>
          <small>{updateInfo ? updateInfo.message : "Automatic check looks for signed GitHub releases on launch."}</small>
        </div>
        <div className="about-actions">
          <label className="auto-chk">
            <input type="checkbox" checked={autoUpdate} onChange={(e) => onAutoUpdate(e.target.checked)} />
            <span>Auto-check</span>
          </label>
          <button className="secondary" onClick={onCheckUpdates}>
            <Icon name="refresh" size={14} />Check for Updates
          </button>
        </div>
      </div>
    </>
  );

  if (embedded) {
    return (
      <section className="about-dialog" aria-label="About Nexonic AI">
        {body}
      </section>
    );
  }

  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="about-dialog" role="dialog" aria-modal="true" aria-label="About Nexonic AI" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        {body}
      </div>
    </div>
  );
}

function CommandPalette({
  onClose,
  onSection,
  onMode,
  onAbout,
  onVoice,
}: {
  onClose: () => void;
  onSection: (s: Section) => void;
  onMode: (m: Mode) => void;
  onAbout: () => void;
  onVoice: () => void;
}) {
  const [q, setQ] = useState("");
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(true, dialogRef);
  const items = [
    ...SCREENS.map((n) => ({ key: `s-${n.id}`, label: `Go to ${n.title}`, run: () => onSection(n.id) })),
    ...MODES.map((m) => ({ key: `m-${m.id}`, label: `Switch to ${m.label}`, run: () => onMode(m.id) })),
    { key: "voice", label: `Voice: how ${ai()} sounds and listens`, run: onVoice },
    { key: "about-updates", label: "About Nexonic AI & Check Updates", run: onAbout },
  ].filter((i) => i.label.toLowerCase().includes(q.toLowerCase()));
  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="palette" role="dialog" aria-modal="true" aria-label="Command palette" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder="Type a command…" aria-label="Command"
          onKeyDown={(e) => { if (e.key === "Enter" && items[0]) items[0].run(); }} />
        <ul>{items.map((i) => <li key={i.key}><button onClick={i.run}>{i.label}</button></li>)}</ul>
      </div>
    </div>
  );
}

function ProvidersModal({
  status,
  onStatus,
  onClose,
}: {
  status: ProviderStatus | null;
  onStatus: (next: ProviderStatus) => void;
  onClose: () => void;
}) {
  const desktop = inDesktop();
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [testReply, setTestReply] = useState<CompletionResult | null>(null);
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(true, dialogRef);

  const run = async (fn: () => Promise<ProviderStatus | null>) => {
    setBusy(true);
    setErr(null);
    try {
      const next = await fn();
      if (next) onStatus(next);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="scrim" onClick={onClose}>
      <div ref={dialogRef} className="about-dialog providers-dialog" role="dialog" aria-modal="true" aria-label="Intelligence providers and model router" onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}>
        <header>
          <Icon name="intelligence" size={22} />
          <div>
            <h3>Intelligence · OpenRouter</h3>
            <small>
              {!desktop
                ? "Browser preview · launch desktop app for credential vault"
                : status?.hasKey
                  ? `Connected · Credential vault (${status.keyHint ?? "saved"})`
                  : "Not configured · stored in system credential vault only"}
            </small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>

        <form
          className="provider-key-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (!desktop || !apiKeyDraft.trim()) return;
            void run(async () => {
              const next = await ipc.saveProviderKey(apiKeyDraft);
              if (next) setApiKeyDraft("");
              return next;
            });
          }}
        >
          <input
            type="password"
            value={apiKeyDraft}
            disabled={!desktop || busy}
            onChange={(e) => setApiKeyDraft(e.target.value)}
            placeholder={desktop ? "Paste OpenRouter API key (sk-or-…)" : "Desktop credential vault required"}
            aria-label="OpenRouter API key"
          />
          <button type="submit" className="secondary" disabled={!desktop || busy || !apiKeyDraft.trim()}>
            Save key
          </button>
          {desktop && status?.hasKey && (
            <button type="button" className="secondary" disabled={busy} onClick={() => void run(() => ipc.clearProviderKey())}>
              Clear Key
            </button>
          )}
        </form>

        <dl className="about-meta">
          <dt>Routing Policy</dt>
          <dd>
            <label className="auto-chk">
              <input
                type="checkbox"
                checked={status?.allowPaid ?? false}
                disabled={!desktop || busy}
                onChange={(e) => void run(() => ipc.setRouterPolicy(e.target.checked, status?.preferredModel ?? null))}
              />
              <span>Allow paid models (off by default — free pool first)</span>
            </label>
          </dd>
          <dt>Catalogue</dt>
          <dd className="cat-row">
            <span>{status ? `${status.freeCount} free · ${status.totalCount} total · ${status.cooldownCount} on cooldown` : "4 built-in free fallbacks"}</span>
            <button type="button" className="secondary" disabled={!desktop || busy} onClick={() => void run(() => ipc.refreshModels())}>
              <Icon name="refresh" size={14} />Refresh
            </button>
          </dd>
          <dt>Preferred</dt>
          <dd>
            <select
              className="model-select"
              disabled={!desktop || busy}
              value={status?.preferredModel ?? ""}
              onChange={(e) => void run(() => ipc.setRouterPolicy(status?.allowPaid ?? false, e.target.value || null))}
              aria-label="Preferred OpenRouter model"
            >
              <option value="">Auto (free pool + 429 cooldown fallback)</option>
              {(status?.models ?? []).map((m) => (
                <option key={m.id} value={m.id}>{m.isFree ? `[Free] ${m.id}` : m.id}</option>
              ))}
            </select>
          </dd>
        </dl>

        <div className="about-updates">
          <div>
            <b>Router Check (M17)</b>
            <small>
              {err
                ? err
                : testReply
                  ? `${testReply.model} (${testReply.attempts} attempt${testReply.attempts === 1 ? "" : "s"}): ${testReply.content}`
                  : "Free models stay default; 429 rate limits automatically cool down and fail over."}
            </small>
          </div>
          <button
            type="button"
            className="secondary"
            disabled={!desktop || busy || !status?.hasKey}
            onClick={async () => {
              setBusy(true);
              setErr(null);
              setTestReply(null);
              try {
                const res = await ipc.testCompletion("Reply with OK in three words or fewer.");
                if (res) setTestReply(res);
              } catch (e) {
                setErr(e instanceof Error ? e.message : String(e));
              } finally {
                setBusy(false);
              }
            }}
          >
            Test Router
          </button>
        </div>
      </div>
    </div>
  );
}
