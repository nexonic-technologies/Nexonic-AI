import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { presenceLabel, type MotionLevel, type PresenceState, type Theme } from "@nexonic/design-system";
import { Icon, type IconName } from "./components/Icon";
import { NeuralCore, NODE_COLORS } from "./components/NeuralCore";
import { DataLinks } from "./components/DataLinks";
import { LiveFace, type FaceAtlas, type Gaze, type Mood } from "./components/LiveFace";
import type { PendingContext } from "./components/ContextSheet";
import { ActionChip } from "./components/ActionChip";
import { useRoutineEvents, useRoutines, type Routine } from "./lib/routines";
import { useCustomAvatars } from "./lib/avatars";
import { VideoFace, type ClipFaces, type ClipName, type ClipSet, type FaceBox } from "./components/VideoFace";
import { MOOD_LABEL, TEMPERAMENT, usePresenceMood } from "./lib/presenceMood";
import { CountUp, RollText, SplitText, useCycle } from "./components/MotionText";
import { capabilityLabel, formatBytes, inDesktop, ipc, type Personalization, type VoiceStatus, type ContextText, type FoundFile, type BrainStatus, type Capability, type CompletionResult, type MemorySummary, type MemoryView, type PermissionsView, type ProviderStatus, type SystemInfo, type UpdateStatus } from "./lib/ipc";
import { useConversation, type Turn, type TurnAction } from "./lib/conversation";
import { usePersisted, useReducedMotion } from "./lib/store";
import { DEFAULT_VOICE_PREFS, useSpeaker, withDefaults, type VoicePrefs } from "./lib/voice";
import { useListening, type ListenPhase } from "./lib/listen";
import { setLevel } from "./lib/levels";
import { StageAura } from "./components/StageAura";
import { StageBackdrop } from "./components/StageBackdrop";
import { activeTelemetryNode, resolveNodeTelemetry, type CognitiveNodeId } from "./lib/telemetry";
import { SCREENS, type Screen } from "./screens/meta";
import type { ActivityItem, ScreenCtx } from "./screens/Screens";
import shareeNeutral from "./assets/characters/sharee.webp";
import nexaNeutral from "./assets/characters/nexa.webp";

const MemoryReview = lazy(() => import("./components/MemoryReview").then((m) => ({ default: m.MemoryReview })));
const VoiceSettings = lazy(() => import("./components/VoiceSettings").then((m) => ({ default: m.VoiceSettings })));
const ContextSheet = lazy(() => import("./components/ContextSheet").then((m) => ({ default: m.ContextSheet })));
const SearchSheet = lazy(() => import("./components/ContextSheet").then((m) => ({ default: m.SearchSheet })));
const WebsiteSheet = lazy(() => import("./components/ContextSheet").then((m) => ({ default: m.WebsiteSheet })));
const AvatarsModal = lazy(() => import("./components/AvatarsModal").then((m) => ({ default: m.AvatarsModal })));
const ScreenView = lazy(() => import("./screens/Screens").then((m) => ({ default: m.ScreenView })));

type Section = Screen;
type Mode = "world" | "collaborate" | "analyze" | "create" | "automate";
type Node = "Reasoning" | "Memory" | "Learning" | "Perception" | "Planning" | "Action";
type Agent = "Sharee" | "Nexa";

const FALLBACK: Record<Agent, string> = { Sharee: shareeNeutral, Nexa: nexaNeutral };

// Live-portrait atlas rendered on Apple Silicon by services/presence/render_atlas.py.
const ATLAS_FILES = import.meta.glob<string>("./assets/live/*/*.webp", { eager: true, query: "?url", import: "default" });
type Manifest = { yaws: number[]; pitches: number[]; exprYaws: number[]; faces?: Record<string, { cx: number; cy: number; w: number }> };
const ATLAS_MANIFEST = import.meta.glob<Manifest>("./assets/live/manifest.json", { eager: true, import: "default" });
function loadAtlas(who: Agent): FaceAtlas | null {
  const manifest = Object.values(ATLAS_MANIFEST)[0];
  if (!manifest) return null;
  const frames: Record<string, string> = {};
  const dir = `/live/${who.toLowerCase()}/`;
  for (const [path, url] of Object.entries(ATLAS_FILES)) {
    const at = path.indexOf(dir);
    if (at >= 0) frames[path.slice(at + dir.length, -".webp".length)] = url;
  }
  if (!frames["g_0_0_o"]) return null;
  return { yaws: manifest.yaws, pitches: manifest.pitches, exprYaws: manifest.exprYaws, frames, face: manifest.faces?.[who.toLowerCase()] };
}
const ATLAS: Record<Agent, FaceAtlas | null> = { Sharee: loadAtlas("Sharee"), Nexa: loadAtlas("Nexa") };

// Real video clips (services/presence/process_clip.py): colour and alpha packed side by side.
const CLIP_FILES = import.meta.glob<string>("./assets/clips/*/*.mp4", { eager: true, query: "?url", import: "default" });
const CLIP_MANIFEST = import.meta.glob<{ faces: Record<string, FaceBox>; clips?: Record<string, ClipFaces> }>("./assets/clips/manifest.json", { eager: true, import: "default" });
type VideoSet = { clips: ClipSet; face?: FaceBox; clipFaces?: ClipFaces };
function loadClips(who: Agent): VideoSet | null {
  const clips: ClipSet = {};
  const dir = `/clips/${who.toLowerCase()}/`;
  for (const [path, url] of Object.entries(CLIP_FILES)) {
    const at = path.indexOf(dir);
    if (at >= 0) clips[path.slice(at + dir.length, -".mp4".length) as ClipName] = url;
  }
  if (!clips.idle) return null;
  const m = Object.values(CLIP_MANIFEST)[0];
  return { clips, face: m?.faces[who.toLowerCase()], clipFaces: m?.clips?.[who.toLowerCase()] };
}
const CLIPS: Record<Agent, VideoSet | null> = { Sharee: loadClips("Sharee"), Nexa: loadClips("Nexa") };


const NAV: { id: Section; icon: IconName; title: string; sub: string }[] = [
  { id: "presence", icon: "presence", title: "Presence", sub: "Sharee, Nexa & You" },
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
  { id: "collaborate", icon: "users", label: "Collaborate", panels: ["collab", "focus", "memory"] },
  { id: "analyze", icon: "chart", label: "Analyze", panels: ["memory", "awareness", "collab"] },
  { id: "create", icon: "pen", label: "Create", panels: ["focus", "collab"] },
  { id: "automate", icon: "layers", label: "Automate", panels: ["awareness", "focus"] },
];
type PanelId = "focus" | "collab" | "memory" | "awareness";
const PANEL_META: Record<PanelId, { icon: IconName; label: string; short: string }> = {
  focus: { icon: "target", label: "Today's Focus", short: "Focus" },
  collab: { icon: "users", label: "Conversation", short: "Chat" },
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

interface Task { id: string; text: string; done: boolean }
type ContextKind = "screen" | "selection" | "file" | "camera" | "website";
type ContextAction = "look" | "selection" | "camera" | "search" | "website";
/** A note above the message bar, with an optional action. */
type Notice = { text: string; action?: { label: string; run: () => void } };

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
  const [section, setSection] = useState<Section>("presence");
  const modeManual = useRef(false);
  const [mode, setModeState] = useState<Mode>(() => profile.defaultMode ?? "world");
  const setMode = useCallback((m: Mode) => {
    modeManual.current = true;
    setModeState(m);
  }, []);
  // A live session: Sharee, the core and Nexa stack on the left and the
  // conversation opens on the right. Starts with Start or the first message.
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
    if (!reduced && typeof doc.startViewTransition === "function") {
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
  const screenFile = useRef<HTMLInputElement>(null);
  const [node, setNode] = useState<Node | null>(null);
  // Nodes can be dragged anywhere in the core area; positions are % of the core box.
  const [nodePos, setNodePos] = usePersisted<Partial<Record<Node, { x: number; y: number }>>>("node-pos", {});
  const nodeDrag = useRef<{ id: Node; sx: number; sy: number; moved: boolean } | null>(null);
  const [hoverNode, setHoverNode] = useState<Node | null>(null);
  const [burst, setBurst] = useState<{ id: string; at: number } | null>(null);
  const [draft, setDraft] = useState("");
  const [sentAt, setSentAt] = useState(0);
  const [greetAt, setGreetAt] = useState<Record<Agent, number>>({ Sharee: 0, Nexa: 0 });
  const [palette, setPalette] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [providersOpen, setProvidersOpen] = useState(false);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [intelOpen, setIntelOpen] = useState(false);
  const [memOpen, setMemOpen] = useState(false);
  const [providerInfo, setProviderInfo] = useState<ProviderStatus | null>(null);
  const [autoUpdate, setAutoUpdate] = usePersisted<boolean>("auto-update", false);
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
  const avatars = useCustomAvatars();
  const [avatarsOpen, setAvatarsOpen] = useState(false);
  /** The user's own clips replace the bundled ones. With their own idle clip,
   *  the bundled chat clip (a different face) is dropped unless they added
   *  their own chat clip too. Undefined until the app knows (no flash). */
  const videoFor = (who: Agent): VideoSet | null | undefined => {
    if (!avatars.ready) return undefined;
    const own = avatars.clips[who === "Sharee" ? "sharee" : "nexa"] ?? {};
    const base = CLIPS[who];
    if (!own.idle && !own.chat && !own.talk) return base;
    const clips: ClipSet = own.idle ? { idle: own.idle.url } : { ...(base?.clips ?? {}) };
    const clipFaces: ClipFaces = own.idle ? { idle: own.idle.face } : { ...(base?.clipFaces ?? {}), ...(base?.face && !base?.clipFaces?.idle ? { idle: base.face } : {}) };
    for (const kind of ["chat", "talk"] as const) {
      const c = own[kind];
      if (c) { clips[kind] = c.url; clipFaces[kind] = c.face; }
    }
    if (!clips.idle) return base;
    return { clips, face: own.idle?.face ?? base?.face, clipFaces };
  };
  // One note above the message bar, with an optional action (turn a permission on, open a setting).
  const [notice, setNotice] = useState<Notice | null>(null);
  const missingSaid = useRef(new Set<string>());
  // The waveform under each of them follows real sound only: their spoken words, or your voice while you talk.
  const level = useCallback((who: Agent, v: number) => {
    setLevel(who === "Sharee" ? "sharee" : "nexa", v);
    document.querySelector<HTMLElement>(`.presence.${who.toLowerCase()} .wave`)?.style.setProperty("--lvl", v.toFixed(2));
  }, []);
  const micLevel = useCallback((v: number) => {
    setLevel("user", v);
    for (const el of document.querySelectorAll<HTMLElement>(".presence .wave, .dock .mic, .dock .voice-hero-btn")) el.style.setProperty("--lvl", v.toFixed(2));
  }, []);
  const speaker = useSpeaker(voicePrefs, level, (reason) => {
    // Said once per session: without a voice they simply answer in text.
    if (missingSaid.current.has(reason)) return;
    missingSaid.current.add(reason);
    setNotice({ text: `Sharee and Nexa are answering in text. ${reason}`, action: { label: "Open Voice", run: () => setVoiceOpen(true) } });
  }, (message) => setNotice({ text: `The voice could not speak, so the reply stays as text: ${message}`, action: { label: "Open Voice", run: () => setVoiceOpen(true) } }),
  (engine) => !voiceStatus || voiceStatus[engine].available);

  const permsRef = useRef(perms);
  permsRef.current = perms;
  const granted = (c: Capability, p = perms) => !!p && !p.stopped && p.items.some((i) => i.capability === c && i.granted);
  const convo = useConversation(refreshMemory, speaker.feed, () => granted("InterAgentCommunication", permsRef.current));
  const [heard, setHeard] = useState<{ text: string; at: number }>({ text: "", at: 0 });
  const listening = useListening({
    locale: voicePrefs.listenLocale,
    autoSend: voicePrefs.autoSend,
    onHeard: (text) => setHeard({ text, at: performance.now() }),
    onFinal: (text) => {
      if (voicePrefs.autoSend && brain?.ready && !convo.busy) {
        setHeard({ text: "", at: performance.now() });
        setSentAt(performance.now());
        void convo.send(text);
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
      log("bell", `Routine: asked Sharee "${r.text}"`);
      setSentAt(performance.now());
      void convo.send(r.text);
    } else {
      log("bell", `Reminder: ${r.text}`);
      setNotice({ text: `Reminder: ${r.text}`, action: { label: "Done", run: () => setNotice(null) } });
      if (granted("ProactiveVoice", permsRef.current)) speaker.feed("Sharee", reminderId.current--, `Reminder: ${r.text}`, true);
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
  const settleAction = (id: number, a: TurnAction) => {
    convo.settle(id, a);
    if (a.state === "done") {
      log("computer", a.kind === "workflow" || ["type", "press", "click", "wait"].includes(a.kind) ? (a.result ?? "Done") : `Opened ${a.result ?? a.target}`);
    }
  };
  const hearing = listening.phase === "listening" || listening.phase === "finishing";
  const micGranted = granted("Microphone");
  const talk = useCallback(async () => {
    if (listening.phase !== "idle") { listening.stop(); return; }
    speaker.stop();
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
  }, [listening, speaker, micGranted, perms]);

  // Context (Phase D): only when the user asks, each behind its own switch in
  // Awareness & System. The user sees and edits everything before it is sent.
  const [ctx, setCtx] = useState<PendingContext | null>(null);
  const [reading, setReading] = useState<ContextKind | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [webOpen, setWebOpen] = useState(false);
  /** True when `cap` is on; otherwise a note offers to turn it on and try again. */
  const need = (cap: Capability, name: string, retry: () => void): boolean => {
    setNotice(null);
    if (!inDesktop()) { setNotice({ text: "This works in the desktop app." }); return false; }
    if (granted(cap)) return true;
    setNotice(perms?.stopped
      ? { text: "Emergency stop is on. Resume in Awareness & System first." }
      : { text: `${name} is off in Nexonic AI. It is used only when you ask.`, action: { label: `Turn on ${name}`, run: () => {
          void ipc.setPermission(cap, true).then((p) => { setPerms(p); setNotice(null); window.setTimeout(retry, 0); });
        } } });
    return false;
  };
  const fromText = (icon: IconName, title: string, c: ContextText): PendingContext => {
    const source = c.label.replace(/^[^·]+·\s*/, "");
    return { icon, title, source, label: c.label, text: c.text, truncated: c.truncated, preview: c.preview };
  };
  const readAs = async (kind: ContextKind, get: () => Promise<PendingContext | null>) => {
    setReading(kind);
    try {
      const c = await get();
      if (c) setCtx(c);
      return true;
    } catch (err) {
      setNotice({ text: String(err) });
      return false;
    } finally {
      setReading(null);
    }
  };
  const actions = useRef({
    look: () => {},
    selection: () => {},
    camera: () => {},
    search: () => {},
    website: () => {},
  });
  actions.current = {
    look: () => {
      if (!need("Screen", "Screen", () => actions.current.look())) return;
      void readAs("screen", async () => {
        const s = await ipc.seeScreen();
        if (!s) return null;
        const where = s.title ? `${s.app} — ${s.title}` : s.app;
        return { icon: "crosshair", title: "Look at my screen", source: where, label: `Screen · ${where}`, text: s.text, truncated: s.truncated, preview: s.preview, ask: "What do you see on my screen? Help me with it." };
      });
    },
    selection: () => {
      if (!need("Applications", "Applications", () => actions.current.selection())) return;
      void readAs("selection", async () => { const c = await ipc.contextSelection(); return c && fromText("apps", "Selected text", c); });
    },
    camera: () => {
      if (!need("Camera", "Camera", () => actions.current.camera())) return;
      void readAs("camera", async () => {
        const c = await ipc.contextCamera();
        return c && { ...fromText("camera", "Show something to the camera", c), source: "One photo, taken just now", ask: "What does this say? Help me with it." };
      });
    },
    search: () => { if (need("FilesAndFolders", "Files & Folders", () => actions.current.search())) setSearchOpen(true); },
    website: () => { if (need("WebsiteContext", "Website context", () => actions.current.website())) setWebOpen(true); },
  };
  const openFile = (file: File) => {
    if (!need("FilesAndFolders", "Files & Folders", () => undefined)) return;
    void readAs("file", async () => { const c = await ipc.contextFile(file); return c && fromText("file", "A file", c); });
  };
  const activeBrain = brain?.active === "local" || !brain
    ? { name: `${brain?.local.name ?? "the brain"} on this Mac`, cloud: false }
    : { name: brain.providers.find((p) => p.id === brain.active)?.name ?? brain.active, cloud: true };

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
    }),
    [brain, perms, memoryInfo, memConsent, activeRoutines, convo.busy, convo.waiting, convo.speaking, convo.activeBrain, hearing, reading, actionActive],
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
    const normalized: Personalization = {
      userName,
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
  useEffect(() => {
    if (!autoUpdate || !inDesktop()) return;
    void ipc.checkUpdates().then((u) => { if (u) setUpdateInfo(u); });
  }, [autoUpdate]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); setPalette((p) => !p); }
      if (e.key === "Escape") { setPalette(false); setNode(null); setAboutOpen(false); setProvidersOpen(false); setIntelOpen(false); setMemOpen(false); setVoiceOpen(false); setAvatarsOpen(false); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Agents have no model provider yet (M17), so both are honestly offline.
  // Real states only: offline until a brain is ready, then driven by actual replies.
  const stateOf = (who: Agent): PresenceState =>
    !brain?.ready ? "offline"
    : speaker.talking === who ? "speaking"
    : hearing ? "listening"
    : convo.speaking === who ? "speaking"
    : convo.waiting === who ? "thinking"
    : convo.busy ? "listening"
    : "idle";
  const activeMode = MODES.find((m) => m.id === mode) ?? MODES[0]!;
  const coreFocus = hoverNode ?? node ?? liveTelemetryFocus;
  // Active voice only (real speech spoken or heard) wakes the core heartbeat;
  // silent text chat leaves the core in calm resting mode.
  const coreActivity = speaker.talking || hearing ? 1 : 0;
  const presence = usePresenceMood({
    draft,
    sentAt,
    greetAt,
    reduced,
    agentEl: (who) => document.querySelector<HTMLElement>(`.presence.${who.toLowerCase()} .portrait-stage`),
    inputEl: () => document.querySelector<HTMLElement>(".talk-field"),
  });
  const shareeVideo = videoFor("Sharee");
  const nexaVideo = videoFor("Nexa");
  // Owner, 29 Nov: when nobody is talking they stay in listening/watching mode
  // (the calm resting clip); the talking clip loops only while that one speaks.
  const clipFor = (who: Agent, video: VideoSet | null | undefined): ClipName =>
    speaker.talking === who && video?.clips.talk ? "talk" : "idle";

  // A new message (typed, spoken or with context) opens the live layout.
  const seenTurns = useRef(convo.turns.length);
  useEffect(() => {
    if (convo.turns.length > seenTurns.current) {
      for (const t of convo.turns.slice(seenTurns.current)) {
        log(t.who === "You" ? "user" : "users", t.who === "You" ? `You: ${t.text.slice(0, 80)}${t.context ? ` (with ${t.context.label.toLowerCase()})` : ""}` : `${t.who} ${t.who === "Nexa" ? "spoke" : "answered"}`);
      }
      setSection("presence");
      if (!live) goLive(true);
    }
    seenTurns.current = convo.turns.length;
  }, [convo.turns.length, live, goLive]);
  const endSession = () => {
    log("stop", "Session ended");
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
          onRunAction={beginAction}
          turns={convo.turns}
          busy={convo.busy || !!speaker.talking}
          ready={!!brain?.ready}
          onStop={() => { convo.stop(); speaker.stop(); }}
          onClear={convo.clear}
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
    void ipc.checkUpdates().then((u) => { if (u) setUpdateInfo(u); });
  };
  const home = () => setSection("presence");
  const screenCtx: ScreenCtx = {
    go,
    sys,
    perms,
    setPerms: (p) => { setPerms(p); if (p) log("shield", p.stopped ? "Emergency stop" : "Permissions changed"); },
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
    talkTo: (agent) => { go("group"); setPrefill({ text: agent === "both" ? "Both of you, " : `${agent}, `, at: performance.now() }); },
    context: (k) => { setSection("presence"); actions.current[k](); },
    openFile: () => screenFile.current?.click(),
    activity,
    beginAction,
    theme,
    onTheme: () => setTheme(theme === "dark" ? "light" : "dark"),
    motion,
    onMotion: setMotion,
    profile,
    onSaveProfile: saveProfile,
    onResetProfile: resetProfile,
    avatarsReady: Boolean(avatars.status && (avatars.status.sharee.idle || avatars.status.nexa.idle)),
    face: (who) => {
      const v = videoFor(who);
      return v
        ? <VideoFace clips={v.clips} face={v.face} clipFaces={v.clipFaces} fallback={FALLBACK[who]} want={speaker.talking === who && v.clips.talk ? "talk" : "idle"} reduced={reduced} label={`${who} portrait`} />
        : <img src={FALLBACK[who]} alt={`${who} portrait`} />;
    },
    focusPanel: <FocusPanel />,
    voicePage: (
      <Suspense fallback={null}>
        <VoiceSettings prefs={voicePrefs} onPrefs={setVoicePrefs} listen={listening.status} onRefreshListen={listening.refresh} micGranted={micGranted}
          banter={granted("InterAgentCommunication")} banterLocked={!perms || perms.stopped}
          onBanter={(on) => void ipc.setPermission("InterAgentCommunication", on).then(setPerms)}
          onPreview={speaker.preview} status={voiceStatus} onStatus={setVoiceStatus} onClose={home} />
      </Suspense>
    ),
    intelPage: <IntelligenceModal status={brain} sys={sys} onStatus={setBrain} onOpenRouter={() => setProvidersOpen(true)} onClose={home} />,
    memoryReview: (
      <Suspense fallback={null}>
        <MemoryReview onChanged={refreshMemory} onClose={home} />
      </Suspense>
    ),
    aboutPage: <AboutModal sys={sys} autoUpdate={autoUpdate} onAutoUpdate={setAutoUpdate} updateInfo={updateInfo} onCheckUpdates={checkUpdates} onClose={home} onAvatars={() => setAvatarsOpen(true)} />,
    openAvatars: () => setAvatarsOpen(true),
    routines: routines.list,
    updateRoutines: routines.update,
    runRoutine: (r) => { if (!fireRoutine(r)) setNotice({ text: r.kind === "ask" ? "Sharee needs a brain and a free moment to run that." : "Could not run it now." }); },
    log,
  };

  return (
    <div className="app" data-mode={mode} data-live={live && section === "presence"} data-desktop={inDesktop()}>
      <div className="titlebar" data-tauri-drag-region />
      <input ref={screenFile} type="file" hidden accept=".txt,.md,.csv,.json,.pdf,.docx,.doc,.rtf,.odt,.html,.htm"
        onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) { setSection("presence"); openFile(f); } }} />
      <Header
        workspaceTitle={profile.workspaceTitle}
        userName={profile.userName}
        activityCount={activity.length}
        onSearch={() => setPalette(true)}
        onAbout={() => setAboutOpen(true)}
        onNotifications={() => go("activity")}
        onProfile={() => go("settings")}
        updateAvailable={Boolean(updateInfo?.updateAvailable)}
        theme={theme}
        onTheme={() => setTheme(theme === "dark" ? "light" : "dark")}
        live={live}
        onStart={() => goLive(true)}
        onStop={endSession}
      />
      <Sidebar section={section} onSection={go} sys={sys} live={live} />
      <main className="main" data-page={section !== "presence"}>
        {section !== "presence" ? <Suspense fallback={null}><ScreenView screen={section} ctx={screenCtx} /></Suspense> : <>
        <section className="stage" aria-label="Presence" data-theme={theme}>
          <StageBackdrop motion={motion} reduced={reduced} activity={coreActivity} focus={coreFocus} theme={theme} />
          <StageAura reduced={reduced} />
          <Presence
            name="Sharee"
            side="left"
            state={stateOf("Sharee")}
            mood={presence.Sharee.mood}
            gaze={presence.Sharee.gaze}
            clip={clipFor("Sharee", shareeVideo)}
            reduced={reduced}
            onGreet={() => setGreetAt((g) => ({ ...g, Sharee: performance.now() }))}
            onVoice={() => setVoiceOpen(true)}
            video={shareeVideo}
          />
          <div className="core" data-active={coreActivity > 0}>
            <NeuralCore motion={motion} reduced={reduced} activity={coreActivity} focus={coreFocus} />
            <svg className="links" viewBox="0 0 600 400" preserveAspectRatio="none" aria-hidden="true">
              <circle className="hud-ring" cx="300" cy="200" r="108" />
              {nodes.map((n) => {
                const active = hoverNode === n.id || node === n.id;
                const sideClass = n.pos.endsWith("l") ? "left" : "right";
                const rawPos = nodePos[n.id];
                const effPos = live ? undefined : rawPos;
                return (
                  <g key={n.id} className={`trace ${sideClass} ${active ? "active" : ""}`} style={{ ["--node-c" as string]: NODE_COLORS[n.id] }}>
                    <path className="trace-base" data-flow={n.id} d={tracePath(n, effPos).d} />
                  </g>
                );
              })}
            </svg>
            <DataLinks colors={NODE_COLORS} focus={coreFocus} burst={burst} activity={coreActivity} reduced={reduced} layoutKey={`${live}-${JSON.stringify(nodePos)}`} />
            <span className="sr-only" role="status">Collective Intelligence core · {coreActivity > 0 ? "voice heartbeat active" : "resting"}</span>
            {nodes.map((n) => {
              const rawPos = nodePos[n.id];
              const effPos = live ? undefined : rawPos;
              return (
              <button key={n.id} className={`node ${n.pos} ${effPos ? "moved" : ""}`} data-node={n.id} data-live={n.active} data-ready={n.ready} data-spot aria-pressed={node === n.id}
                style={{ ["--node-c" as string]: NODE_COLORS[n.id], ...(effPos ? { left: `${effPos.x}%`, top: `${effPos.y}%`, right: "auto", bottom: "auto" } : {}) }}
                title="Drag to move · double-click to put back"
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  e.stopPropagation();
                  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                  nodeDrag.current = { id: n.id, sx: e.clientX, sy: e.clientY, moved: false };
                }}
                onPointerMove={(e) => {
                  const d = nodeDrag.current;
                  if (!d || d.id !== n.id) return;
                  if (!d.moved && Math.hypot(e.clientX - d.sx, e.clientY - d.sy) < 5) return;
                  d.moved = true;
                  const core = (e.currentTarget as HTMLElement).closest(".core")!.getBoundingClientRect();
                  const x = Math.min(92, Math.max(8, ((e.clientX - core.left) / core.width) * 100));
                  const y = Math.min(94, Math.max(6, ((e.clientY - core.top) / core.height) * 100));
                  setNodePos((p) => ({ ...p, [n.id]: { x, y } }));
                }}
                onPointerUp={(e) => {
                  const d = nodeDrag.current;
                  nodeDrag.current = null;
                  if (d && !d.moved && e.detail < 2) { setNode(n.id); setBurst({ id: n.id, at: performance.now() }); }
                }}
                onDoubleClick={() => { setNode(null); setNodePos((p) => { const q = { ...p }; delete q[n.id]; return q; }); }}
                onPointerEnter={() => setHoverNode(n.id)} onPointerLeave={() => setHoverNode(null)} onFocus={() => setHoverNode(n.id)} onBlur={() => setHoverNode(null)}>
                <Icon name={n.icon} size={15} /><span>{n.id}</span>
              </button>
              );
            })}
          </div>
          <Presence
            name="Nexa"
            side="right"
            state={stateOf("Nexa")}
            mood={presence.Nexa.mood}
            gaze={presence.Nexa.gaze}
            clip={clipFor("Nexa", nexaVideo)}
            reduced={reduced}
            onGreet={() => setGreetAt((g) => ({ ...g, Nexa: performance.now() }))}
            onVoice={() => setVoiceOpen(true)}
            video={nexaVideo}
          />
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
          busy={convo.busy}
          onIntel={() => setIntelOpen(true)}
          onSend={(text) => { speaker.stop(); setSentAt(performance.now()); void convo.send(text); }}
          heard={heard}
          mic={listening.phase}
          onMic={() => void talk()}
          notice={listening.error ? { text: listening.error, action: { label: "Open Voice", run: () => setVoiceOpen(true) } } : notice}
          reading={reading}
          onContext={(k) => actions.current[k]()}
          onFile={openFile}
        />
      </main>
      {node && <Inspector node={nodes.find((n) => n.id === node)!} onClose={() => setNode(null)} />}
      {palette && (
        <CommandPalette
          onClose={() => setPalette(false)}
          onSection={(s) => { go(s); setPalette(false); }}
          onMode={(m) => { setMode(m); setPalette(false); }}
          onAbout={() => { setPalette(false); setAboutOpen(true); }}
          onVoice={() => { setPalette(false); setVoiceOpen(true); }}
          onAvatars={() => { setPalette(false); setAvatarsOpen(true); }}
        />
      )}
      {providersOpen && (
        <ProvidersModal
          status={providerInfo}
          onStatus={setProviderInfo}
          onClose={() => { setProvidersOpen(false); void ipc.brainStatus().then(setBrain); }}
        />
      )}
      {memOpen && (
        <Suspense fallback={null}>
          <MemoryReview
            onChanged={refreshMemory}
            onClose={() => { setMemOpen(false); setSection("presence"); }}
          />
        </Suspense>
      )}
      {avatarsOpen && (
        <Suspense fallback={null}>
          <AvatarsModal status={avatars.status} onChanged={() => void avatars.refresh()} onClose={() => setAvatarsOpen(false)} />
        </Suspense>
      )}
      {ctx && (
        <Suspense fallback={null}>
          <ContextSheet
            ctx={ctx}
            question={draft}
            brain={activeBrain.name}
            cloud={activeBrain.cloud}
            pictures={!!brain?.pictures}
            onClose={() => setCtx(null)}
            onAsk={(question, text, image) => {
              const label = ctx.label;
              setCtx(null);
              if (!brain?.ready) { setNotice({ text: "Choose a brain in Intelligence to talk to Sharee and Nexa.", action: { label: "Open Intelligence", run: () => setIntelOpen(true) } }); return; }
              speaker.stop();
              setHeard({ text: "", at: performance.now() });
              setSentAt(performance.now());
              void convo.send(question, { label, text, image });
            }}
          />
        </Suspense>
      )}
      {searchOpen && (
        <Suspense fallback={null}>
          <SearchSheet
            onClose={() => setSearchOpen(false)}
            onSearch={(q) => ipc.contextSearch(q)}
            onOpen={(f: FoundFile) => {
              setSearchOpen(false);
              void readAs("file", async () => { const c = await ipc.contextOpenFound(f.path); return c && fromText("file", "A file", c); });
            }}
          />
        </Suspense>
      )}
      {webOpen && (
        <Suspense fallback={null}>
          <WebsiteSheet
            onClose={() => setWebOpen(false)}
            onRead={async (url) => {
              setReading("website");
              try {
                const c = await ipc.contextWebsite(url);
                if (c) { setWebOpen(false); setCtx(fromText("world", "A website", c)); }
              } finally {
                setReading(null);
              }
            }}
          />
        </Suspense>
      )}
      {voiceOpen && (
        <Suspense fallback={null}>
          <VoiceSettings
            prefs={voicePrefs}
            onPrefs={setVoicePrefs}
            listen={listening.status}
            onRefreshListen={listening.refresh}
            micGranted={micGranted}
            banter={granted("InterAgentCommunication")}
            banterLocked={!perms || perms.stopped}
            onBanter={(on) => void ipc.setPermission("InterAgentCommunication", on).then(setPerms)}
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
          sys={sys}
          onStatus={setBrain}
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
          onAvatars={() => { setAboutOpen(false); setAvatarsOpen(true); }}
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

function Sidebar({ section, onSection, sys, live }: { section: Section; onSection: (s: Section) => void; sys: SystemInfo | null; live: boolean }) {
  return (
    <aside className="sidebar">
      <nav aria-label="Main">
        {NAV.map((n) => (
          <button key={n.id} className="nav" data-spot aria-current={section === n.id ? "page" : undefined} onClick={() => onSection(n.id)}>
            <Icon name={n.icon} size={20} />
            <span><b>{n.title}</b><small>{n.sub}</small></span>
          </button>
        ))}
      </nav>
      <div className="dune" aria-hidden="true" />
      <div className="sys-card" data-spot title={sys ? `${sys.chip} · ${formatBytes(sys.memoryBytes)} unified memory · ${sys.cpuCores} cores · ${sys.osName} ${sys.osVersion}` : undefined}>
        <div className="chip"><span className="apple" aria-hidden="true"></span>{sys ? chipShort(sys.chip) : "—"}</div>
        <div>
          <b>Local System</b>
          <small>{sys ? `Nexonic Core v${sys.appVersion}` : "Detecting…"}</small>
          <small className={sys ? "ok" : "muted"}><span className={`dot ${sys ? "" : "off"}`} />{sys ? "Running" : "Not connected"}</small>
        </div>
        <Icon name="chart" size={16} className="bars" />
      </div>
      <button className="agents-chip" aria-label="Agent availability">
        <span className="duo-av"><img src={shareeNeutral} alt="" /><img src={nexaNeutral} alt="" /></span>
        <span><span className={`dot ${live ? "" : "off"}`} />{live ? "Session live" : "Both on standby"}</span>
        <Icon name="chev" size={14} />
      </button>
    </aside>
  );
}

function chipShort(brand: string): string {
  const m = brand.match(/Apple\s+(M\d+(?:\s+(?:Pro|Max|Ultra))?)/i);
  return m?.[1] ?? brand.split(" ").slice(-1)[0] ?? brand;
}

function Mark() {
  return (
    <span className="nx-mark" aria-hidden="true">
      <svg width="36" height="36" viewBox="0 0 40 40">
        <defs>
          <linearGradient id="nx-hex" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#4F46E5" />
            <stop offset="0.55" stopColor="#7C3AED" />
            <stop offset="1" stopColor="#00DEC6" />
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
  activityCount,
  onSearch,
  onAbout,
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
  activityCount: number;
  onSearch: () => void;
  onAbout: () => void;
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
        <p>{["Two Minds", "One Collective Intelligence", "Built Around You"].map((w, i) => (
          <span key={w} className={`tag-word${i === 2 ? " tag-ext" : ""}`} style={{ animationDelay: `${520 + i * 140}ms` }}>{i > 0 && <i>·</i>}{w}</span>
        ))}</p>
      </div>
      <button className={`session-btn ${live ? "on" : ""}`} onClick={live ? onStop : onStart}
        aria-label={live ? "Stop Nexonic AI: end this session" : "Start Nexonic AI"}
        title={live ? "End the session: stops their voices and the microphone" : "Start a session with Sharee and Nexa"}>
        <span className="session-dot" aria-hidden="true" />
        <Icon name={live ? "stop" : "play"} size={13} />
        <span>{live ? "Stop" : "Start"}<em className="header-ext"> Nexonic AI</em></span>
      </button>
      <button className="search" onClick={onSearch} aria-label="Search memories, files, tasks">
        <Icon name="search" /> <span>Search<em className="header-ext"> memories, files, tasks</em>…</span> <kbd>⌘ K</kbd>
      </button>
      {!inDesktop() && <span className="preview-chip" title="Browser preview · desktop services unavailable">Preview</span>}
      <button className="icon-btn plain" onClick={onAbout} aria-label="About and updates" title="About Nexonic AI & Check Updates">
        <Icon name="info" size={19} />
        {updateAvailable && <i className="upd-dot" />}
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

const WAVE = [3, 5, 4, 7, 5, 9, 6, 11, 8, 14, 10, 17, 12, 20, 14, 18, 11, 15, 9, 12, 7, 10, 6, 8, 5, 6, 4, 5, 3, 4, 3, 2];

function Presence({
  name,
  side,
  state,
  mood,
  gaze,
  clip,
  reduced,
  onGreet,
  onVoice,
  video,
}: {
  name: Agent;
  side: "left" | "right";
  state: PresenceState;
  mood: Mood;
  gaze: () => Gaze;
  clip: ClipName;
  reduced: boolean;
  onGreet: () => void;
  onVoice: () => void;
  /** Undefined while the app checks for the user's own clips: nothing is shown yet. */
  video: VideoSet | null | undefined;
}) {
  const live = video !== null || ATLAS[name] !== null;
  // The waveform only moves for real audio; hover and moods never fake it.
  const liveMotion = state === "speaking" || state === "listening";
  const activeState = state === "listening" || state === "thinking" || state === "speaking";
  // With real video the face shows what it shows; the tag only names real states.
  const moodLabel = video
    ? clip === "chat"
      ? "Chatting"
      : activeState
        ? presenceLabel[state]
        : "Present"
    : MOOD_LABEL[mood];
  const stateTitle = state === "offline"
    ? `${name} · offline until a local or cloud model is chosen`
    : `${name} · ${presenceLabel[state]}`;

  return (
    <div
      className={`presence ${side} ${name.toLowerCase()} ${live ? "is-live" : ""}`}
      data-mood={mood}
      data-state={state}
    >
      <div className="aura" />
      <button
        type="button"
        className="portrait-stage"
        onClick={onGreet}
        aria-label={`${name}, ${moodLabel.toLowerCase()}. Click to say hello.`}
      >
        <span className="holo-spot" aria-hidden="true" />
        <span className="holo-ring" aria-hidden="true" />
        {video === undefined ? (
          <span className="portrait-pending" aria-hidden="true" />
        ) : video ? (
          <VideoFace clips={video.clips} face={video.face} clipFaces={video.clipFaces} fallback={FALLBACK[name]} want={clip} reduced={reduced} label={`${name} portrait`} />
        ) : (
        <LiveFace
          atlas={ATLAS[name]}
          fallback={FALLBACK[name]}
          mood={mood}
          gaze={gaze}
          temperament={TEMPERAMENT[name]}
          reduced={reduced}
          label={`${name} portrait`}
        />
        )}
        <span className="holo-hud" aria-hidden="true">
          <b><RollText value={moodLabel} /></b>
        </span>
      </button>
      <div className="who" title={stateTitle}>
        <div className="who-id">
          <span className={`dot ${state === "offline" ? "off" : "on"}`} aria-hidden="true" />
          <SplitText as="h2" className="agent-name" text={name.toUpperCase()} delay={side === "left" ? 620 : 720} stagger={55} />
          {activeState && (
            <span className="agent-status">
              <RollText value={presenceLabel[state]} />
            </span>
          )}
        </div>
        <div className="voice">
          {side === "left" && <button className="mic-sm" onClick={onVoice} title={`${name}'s voice`} aria-label={`${name}'s voice settings`}><Icon name="wave" size={16} /></button>}
          <div className="wave" data-live={liveMotion} aria-hidden="true">
            {WAVE.map((h, i) => <i key={i} style={{ height: `${h + 2}px`, ["--wi" as string]: i }} />)}
          </div>
          {side === "right" && <button className="mic-sm" onClick={onVoice} title={`${name}'s voice`} aria-label={`${name}'s voice settings`}><Icon name="wave" size={16} /></button>}
        </div>
      </div>
    </div>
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
  onRunAction,
  turns,
  busy,
  ready,
  onStop,
  onClear,
  onIntel,
}: {
  onAction: (id: number, a: TurnAction) => void;
  onRunAction: () => (succeeded?: boolean) => void;
  turns: Turn[];
  busy: boolean;
  ready: boolean;
  onStop: () => void;
  onClear: () => void;
  onIntel: () => void;
}) {
  const end = useRef<HTMLLIElement>(null);
  const last = turns[turns.length - 1];
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [turns.length, last?.text]);
  const meta = busy
    ? <button className="panel-stop" onClick={onStop} title="Stop the reply" aria-label="Stop the reply"><Icon name="stop" size={12} /></button>
    : turns.length > 0
      ? <button className="ghost chat-clear" onClick={onClear}>Clear</button>
      : <><span className={`dot ${ready ? "" : "off"}`} />{ready ? "Ready" : "No model"}</>;
  return (
    <Panel icon="users" title="Conversation" meta={meta}>
      {turns.length === 0 ? (
        <div className="empty-state">
          <div className="duo"><span className="c-sharee">S</span><span className="c-nexa">N</span></div>
          {ready ? (
            <>
              <p>Say something below. Sharee answers; Nexa listens and joins in when she has something to say. Name Nexa to talk to her, or ask "both".</p>
              <small>Replies come from the brain chosen in Intelligence, streamed as they are written.</small>
            </>
          ) : (
            <>
              <p>Choose a brain in <button className="link" onClick={onIntel}>Intelligence</button> to talk to Sharee and Nexa.</p>
              <small>On this Mac (offline) or a cloud provider with your own key.</small>
            </>
          )}
        </div>
      ) : (
        <ul className="chat" aria-live="polite">
          {turns.map((t) => (
            <li key={t.id} className={`chat-turn ${t.who.toLowerCase()}`}>
              <b>{t.who}</b>
              {t.context && <small className="chat-attach" title={t.context.text.slice(0, 400)}><Icon name="crosshair" size={11} />{t.context.label}</small>}
              {t.context?.image && <img className="chat-pic" src={t.context.image} alt={`${t.context.label}: the picture sent`} />}
              {t.text ? <p>{t.text}{t.streaming && <span className="caret" aria-hidden="true" />}</p> : t.streaming ? <p className="muted">Thinking…</p> : null}
              {t.action && t.who !== "You" && <ActionChip who={t.who} action={t.action} onSettle={(a) => onAction(t.id, a)} onRunAction={onRunAction} />}
              {t.error && <p className="chat-error">{t.error}</p>}
              {t.note && !t.streaming && <small className="chat-note" title={t.note}>The chosen brain was unavailable; this one answered instead.</small>}
              {t.brain && !t.streaming && <small>{t.brain}{t.remembered ? ` · remembered ${t.remembered} ${t.remembered === 1 ? "thing" : "things"}` : ""}</small>}
            </li>
          ))}
          <li ref={end} aria-hidden="true" />
        </ul>
      )}
    </Panel>
  );
}

const fmtGB = (n: number) => `${(n / 1024 ** 3).toFixed(2)} GB`;

function IntelligenceModal({
  status,
  sys,
  onStatus,
  onOpenRouter,
  onClose,
}: {
  status: BrainStatus | null;
  sys: SystemInfo | null;
  onStatus: (s: BrainStatus) => void;
  onOpenRouter: () => void;
  onClose: () => void;
}) {
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [models, setModels] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const run = (p: Promise<BrainStatus | null>) =>
    void p.then((s) => { if (s) { onStatus(s); setError(null); } }).catch((e) => setError(String(e)));
  const local = status?.local;
  const localNote = !status
    ? "Open the desktop app to manage models."
    : !local?.supported
      ? "Runs on Apple Silicon Macs."
      : !local.installed
        ? "Not included in this build (development build). Release builds ship it inside the app."
        : local.loaded
          ? `Loaded · ${local.contextTokens?.toLocaleString() ?? "—"} token memory`
          : "Installed · loads on the first message (about a second)";
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog" role="dialog" aria-label="Intelligence" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="intelligence" size={22} />
          <div>
            <h3>Intelligence</h3>
            <small>Choose the brain Sharee and Nexa think with</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>

        <label className={`brain-card ${status?.active === "local" ? "on" : ""}`}>
          <input type="radio" name="brain" checked={status?.active === "local"} disabled={!status}
            onChange={() => run(ipc.brainSetActive("local"))} />
          <div>
            <b>On this Mac · {local?.name ?? "Qwen3.5 2B"}</b>
            <small>Offline and private: nothing leaves your Mac. {local ? `${fmtGB(local.sizeBytes)} · ${local.licence}` : ""}{sys ? ` · ${formatBytes(sys.memoryBytes)} memory` : ""}</small>
            <small className={local?.installed && local.supported ? "ok" : "warn"}>{localNote}</small>
            {local?.embeddings && <small className="ok">Memory recall by meaning: on this Mac ({"multilingual-E5-small"})</small>}
          </div>
        </label>

        <h4 className="intel-h">Cloud · your own key</h4>
        {(status?.providers ?? []).map((p) => (
          <div key={p.id} className={`brain-card ${status?.active === p.id ? "on" : ""}`}>
            <input type="radio" name="brain" aria-label={`Use ${p.name}`} checked={status?.active === p.id}
              onChange={() => run(ipc.brainSetActive(p.id))} />
            <div>
              <b>{p.name}{p.free && <span className="free-tag">Free key</span>}{p.hasKey && <span className="key-tag">Key saved</span>}</b>
              <small>{p.note} <a href={p.keyUrl} target="_blank" rel="noreferrer">Get a key <Icon name="external" size={11} /></a></small>
              {p.id === "openrouter" && <button className="link brain-more" onClick={onOpenRouter}>Free models, paid-model guard and test…</button>}
              <div className="brain-row">
                <input type="password" autoComplete="off" spellCheck={false} placeholder={p.hasKey ? "Replace key…" : "Paste API key"}
                  aria-label={`${p.name} API key`} value={keys[p.id] ?? ""} onChange={(e) => setKeys((k) => ({ ...k, [p.id]: e.target.value }))} />
                <button className="secondary" disabled={!(keys[p.id] ?? "").trim()}
                  onClick={() => { run(ipc.brainSaveKey(p.id, keys[p.id] ?? "")); setKeys((k) => ({ ...k, [p.id]: "" })); }}>Save</button>
                {p.hasKey && <button className="ghost" onClick={() => run(ipc.brainClearKey(p.id))}>Remove</button>}
              </div>
              <div className="brain-row">
                <input spellCheck={false} aria-label={`${p.name} model`} value={models[p.id] ?? p.model}
                  onChange={(e) => setModels((m) => ({ ...m, [p.id]: e.target.value }))}
                  onBlur={() => { const v = models[p.id]; if (v !== undefined && v !== p.model) run(ipc.brainSetModel(p.id, v || p.defaultModel)); }} />
                <small>model</small>
              </div>
            </div>
          </div>
        ))}
        <h4 className="intel-h">If the chosen brain fails</h4>
        <label className="brain-card fallback">
          <input type="checkbox" checked={!!status?.fallbackAny} disabled={!status}
            onChange={(e) => run(ipc.brainSetFallback(e.target.checked))} />
          <div>
            <b>Also try my other connected cloud providers</b>
            <small>The brain on this Mac is always tried first (nothing leaves your Mac). Turn this on to also try the other providers you saved a key for; your conversation is then sent to that provider.</small>
          </div>
        </label>
        {error && <p className="chat-error" role="alert">{error}</p>}
        <p className="muted intel-foot">Keys are stored in your macOS Keychain and sent only to the provider you choose. Cloud replies send your conversation to that provider.</p>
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
            <small>{consent ? "On · kept encrypted on this Mac" : "Off · only \u201cremember that\u2026\u201d is kept"}</small>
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
          <small>Private memories for Sharee and Nexa stay separate from shared memory. You can review, correct or delete anything.</small>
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
          <em><span className={`dot ${sys ? "" : "off"}`} />{sys ? `On (${chipShort(sys.chip)})` : "—"}</em>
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
  onContext,
  onFile,
}: {
  live: boolean;
  /** Text put into the message box from elsewhere (e.g. "Talk to Nexa"). */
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
  onContext: (k: ContextAction) => void;
  onFile: (f: File) => void;
}) {
  const [menu, setMenu] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  const pick = (k: ContextAction) => { setMenu(false); onContext(k); };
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
    : "Talk to Sharee and Nexa";
  const hint = useCycle(["Talk to Sharee, Nexa, or both…", "Ask Nexa to plan your morning…", "Ask Sharee to review your project…", "Ask both to debate an idea…"], 4200);
  const voicePrompt = heard.text
    ? heard.text
    : mic === "listening"
      ? "Listening… speak naturally to Sharee & Nexa"
      : mic === "starting"
        ? "Starting microphone…"
        : mic === "finishing"
          ? "Finishing what you said…"
          : "Tap the mic to speak with Sharee & Nexa";

  const focusControl = (
    <div className="focus-wrap">
      <button type="button" className="focus-btn" data-state={reading ? "looking" : "idle"} onClick={() => setMenu((m) => !m)} disabled={reading !== null}
        aria-haspopup="menu" aria-expanded={menu}
        title={reading ? "Reading…" : "Give them something to look at"} aria-label={reading ? "Reading what you chose" : "Give Sharee and Nexa something to look at"}>
        <Icon name="crosshair" size={20} />
      </button>
      {menu && (
        <div className="context-menu" role="menu" onMouseLeave={() => setMenu(false)}>
          <button type="button" role="menuitem" onClick={() => pick("look")}><Icon name="screen" size={16} /><span><b>Look at my screen</b><small>The window you are working in, once</small></span></button>
          <button type="button" role="menuitem" onClick={() => pick("selection")}><Icon name="apps" size={16} /><span><b>Selected text</b><small>What you selected in another app</small></span></button>
          <button type="button" role="menuitem" onClick={() => { setMenu(false); fileRef.current?.click(); }}><Icon name="file" size={16} /><span><b>A file…</b><small>Text, PDF, Word, Markdown</small></span></button>
          <button type="button" role="menuitem" onClick={() => pick("website")}><Icon name="world" size={16} /><span><b>A website…</b><small>Paste a link</small></span></button>
          <button type="button" role="menuitem" onClick={() => pick("camera")}><Icon name="camera" size={16} /><span><b>Show something to the camera</b><small>One photo of a page or note, now</small></span></button>
        </div>
      )}
    </div>
  );

  const fileInput = (
    <input ref={fileRef} type="file" hidden accept=".txt,.md,.markdown,.csv,.tsv,.json,.log,.xml,.yaml,.yml,.pdf,.docx,.doc,.rtf,.odt,.html,.htm"
      onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) onFile(f); }} />
  );

  const dockNotes = (
    <>
      {note && <p className="dock-note" role="status">{note} <button className="link" onClick={() => { setNote(null); onIntel(); }}>Open Intelligence</button></p>}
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
          {fileInput}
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
          if (!ready) { setNote("Choose a brain in Intelligence to talk to Sharee and Nexa."); return; }
          onSend(text);
          setText("");
          onDraft("");
        }}>
          <Icon name="wave" size={24} />
          <span className="talk-field">
            <input value={text} onChange={(e) => { setText(e.target.value); onDraft(e.target.value); setNote(null); }} aria-label="Message to Sharee and Nexa" />
            {!text && <span className="talk-hint" aria-hidden="true"><RollText value={hint} /></span>}
          </span>
          <button type="button" className="mic" data-state={mic} aria-pressed={mic !== "idle"} aria-label={micLabel} title={micLabel} onClick={onMic}><Icon name="mic" size={22} /></button>
        </form>
        {focusControl}
        {fileInput}
      </div>
      {dockNotes}
    </footer>
  );
}

function Inspector({ node, onClose }: { node: { id: CognitiveNodeId; icon: IconName; owner: string; status: string; active: boolean; ready: boolean }; onClose: () => void }) {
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
      <p className="muted">This node lights up only for real events from its service. Idle drift in the core is decorative.</p>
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
  onAvatars,
}: {
  sys: SystemInfo | null;
  autoUpdate: boolean;
  onAutoUpdate: (v: boolean) => void;
  updateInfo: UpdateStatus | null;
  onCheckUpdates: () => void;
  onClose: () => void;
  onAvatars: () => void;
}) {
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog" role="dialog" aria-label="About Nexonic AI" onClick={(e) => e.stopPropagation()}>
        <header>
          <Mark />
          <div>
            <h3>Nexonic AI</h3>
            <small>Built by Nexonic Technologies · v{sys?.appVersion ?? "0.1.0"}</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
        <p className="about-lead">
          Two independent digital minds — <b>Sharee</b> and <b>Nexa</b> — built around privacy-by-default engineering,
          encrypted local memory, and on-device Apple Silicon intelligence.
        </p>
        <dl className="about-meta">
          <dt>Company</dt><dd>Nexonic Technologies (founded by Shahrukh Khalid)</dd>
          <dt>Website</dt><dd><a href="https://nexonictechnologies.com/" target="_blank" rel="noreferrer">nexonictechnologies.com <Icon name="external" size={12} /></a></dd>
          <dt>Open Source</dt><dd><a href="https://github.com/nexonic-technologies/Nexonic-AI" target="_blank" rel="noreferrer">github.com/nexonic-technologies/Nexonic-AI <Icon name="external" size={12} /></a></dd>
          <dt>Licence</dt><dd>AGPL-3.0-only (character artwork © Nexonic Technologies)</dd>
        </dl>
        <div className="about-updates">
          <div>
            <b>Avatars</b>
            <small>Use your own video for Sharee or Nexa, or go back to the original.</small>
          </div>
          <div className="about-actions">
            <button className="secondary" onClick={onAvatars}><Icon name="user" size={14} />Avatars…</button>
          </div>
        </div>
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
  onAvatars,
}: {
  onClose: () => void;
  onSection: (s: Section) => void;
  onMode: (m: Mode) => void;
  onAbout: () => void;
  onVoice: () => void;
  onAvatars: () => void;
}) {
  const [q, setQ] = useState("");
  const items = [
    ...SCREENS.map((n) => ({ key: `s-${n.id}`, label: `Go to ${n.title}`, run: () => onSection(n.id) })),
    ...MODES.map((m) => ({ key: `m-${m.id}`, label: `Switch to ${m.label}`, run: () => onMode(m.id) })),
    { key: "voice", label: "Voice: how Sharee and Nexa sound and listen", run: onVoice },
    { key: "avatars", label: "Avatars: use your own video for Sharee or Nexa", run: onAvatars },
    { key: "about-updates", label: "About Nexonic AI & Check Updates", run: onAbout },
  ].filter((i) => i.label.toLowerCase().includes(q.toLowerCase()));
  return (
    <div className="scrim" onClick={onClose}>
      <div className="palette" role="dialog" aria-label="Command palette" onClick={(e) => e.stopPropagation()}>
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
      <div className="about-dialog providers-dialog" role="dialog" aria-label="Intelligence providers and model router" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="intelligence" size={22} />
          <div>
            <h3>Intelligence · OpenRouter</h3>
            <small>
              {!desktop
                ? "Browser preview · launch desktop app for macOS Keychain"
                : status?.hasKey
                  ? `Connected · Keychain (${status.keyHint ?? "saved"})`
                  : "Not configured · stored in macOS Keychain only"}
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
            placeholder={desktop ? "Paste OpenRouter API key (sk-or-…)" : "Desktop Keychain required"}
            aria-label="OpenRouter API key"
          />
          <button type="submit" className="secondary" disabled={!desktop || busy || !apiKeyDraft.trim()}>
            Save to Keychain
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
