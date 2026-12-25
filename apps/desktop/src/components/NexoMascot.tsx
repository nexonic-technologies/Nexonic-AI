/** Persistent Interactive 3D Nexo Desktop Mascot (M69+).
 *  Renders Nexo as a living 3D glass orb (NexoOrb3D),
 *  supports free dragging & throwing anywhere on screen, rich right-click context menu,
 *  full brain/voice/Custom Rules drawer, optional local camera gaze, and fun mini-activities. */

import { waitingFor } from "../lib/answers";
import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { ActionChip } from "./ActionChip";
import { OperatingBanner } from "./OperatingBanner";
import { ToolBatch } from "./ToolChip";
import { leadsOn } from "../lib/agent";
import { useAgentChain } from "../lib/useAgentChain";
import { useSavedChat } from "../lib/useSavedChat";
import { Reply } from "./Reply";
import { NexoOrb3D } from "./NexoOrb3D";
import { useGrowth } from "../lib/growth";
import { isConversationEnd, useVoiceConversation } from "../lib/voiceConversation";
import { briefingContextLabel, briefingQuery, buildReport, collectSteps, formatStepList, headsUpMessage, reportHeadline, remoteEnd, reportMemoryNote, type TaskReport } from "../lib/report";
import { asTurnContext, readActiveWork, refersToWork, workMemoryNote, type WorkContext } from "../lib/workContext";
import { ai } from "../lib/assistant";
import { useAssistantName } from "../lib/useAssistantName";
import { useConversation, type TurnAction, type TurnTool } from "../lib/conversation";
import { inDesktop, ipc, type BrainStatus, type MascotPrefs, type PermissionsView } from "../lib/ipc";
import {
  DEFAULT_MASCOT_PREFS,
  HIT_ZONE_REACTIONS,
  MASCOT_TIPS,
  computeGaze,
  loadMascotPrefs,
  saveMascotPrefs,
  type MascotActivity,
  type MascotFace,
  type MascotZone,
  timeGreeting,
} from "../lib/mascot";
import { useListening } from "../lib/listen";
import { usePersisted } from "../lib/store";
import { DEFAULT_VOICE_PREFS, useSpeaker, withDefaults, type VoicePrefs } from "../lib/voice";
import "../styles/mascot.css";

interface Props {
  standalone?: boolean;
  onClosePreview?: () => void;
  onNavigate?: (screen: "privacy" | "ambient") => void;
}

interface FloatingFx {
  id: number;
  kind: "bubble" | "heart" | "crumb" | "note";
  x: number;
  y: number;
  size: number;
}

function playTone(freq: number, enabled: boolean) {
  if (!enabled || typeof AudioContext === "undefined") return;
  try {
    const ctx = new AudioContext();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    osc.frequency.setValueAtTime(freq, ctx.currentTime);
    osc.frequency.exponentialRampToValueAtTime(freq * 1.25, ctx.currentTime + 0.08);
    gain.gain.setValueAtTime(0.05, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.14);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.15);
    osc.onended = () => void ctx.close();
  } catch { /* ignore */ }
}

/** Width of the orb's own box (.nexo-3d-wrap). */
const ORB_W = 148;

function defaultPosition(side: "left" | "right"): { x: number; y: number } {
  if (typeof window === "undefined") return { x: 40, y: 40 };
  const w = window.innerWidth;
  const h = window.innerHeight;
  // At the edge, beside the conversation instead of on top of what waits for an answer.
  return { x: side === "left" ? 8 : Math.max(8, w - ORB_W - 8), y: Math.max(72, h - 255) };
}

function clampPos(x: number, y: number): { x: number; y: number } {
  if (typeof window === "undefined") return { x, y };
  return {
    x: Math.max(8, Math.min(window.innerWidth - ORB_W - 8, x)),
    y: Math.max(56, Math.min(window.innerHeight - 255, y)),
  };
}

export function NexoMascot({ standalone = false, onClosePreview, onNavigate }: Props) {
  useAssistantName(standalone);
  const [prefs, setPrefs] = useState<MascotPrefs>(DEFAULT_MASCOT_PREFS);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [perms, setPerms] = useState<PermissionsView | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number } | null>(null);
  const [draft, setDraft] = useState("");
  const [say, setSay] = useState<{ kind: string; text: string } | null>(() => ({
    kind: ai(),
    text: timeGreeting(ai()),
  }));
  const [face, setFace] = useState<MascotFace>("happy");
  const [activity, setActivity] = useState<MascotActivity>("idle");
  const [popWord, setPopWord] = useState<string | null>(null);
  const [tapPulse, setTapPulse] = useState(0);
  const [gaze, setGaze] = useState({ ex: 0, ey: 0, tilt: 0 });
  const [fx, setFx] = useState<FloatingFx[]>([]);
  const [roaming, setRoaming] = usePersisted<boolean>("mascot-roam", true);
  const [savedPos, setSavedPos] = usePersisted<{ x: number; y: number } | null>("mascot-xy", null);
  const [pos, setPos] = useState<{ x: number; y: number }>(() => savedPos ? clampPos(savedPos.x, savedPos.y) : defaultPosition("right"));
  const [dragging, setDragging] = useState(false);
  const [velocity, setVelocity] = useState({ vx: 0, vy: 0 });

  const stageRef = useRef<HTMLDivElement>(null);
  const dragState = useRef<{
    sx: number;
    sy: number;
    ox: number;
    oy: number;
    lx: number;
    ly: number;
    lt: number;
    vx: number;
    vy: number;
    moved: boolean;
  } | null>(null);
  const suppressClick = useRef(false);
  const clickStreak = useRef(0);
  const cookieStreak = useRef(0);
  const petStreak = useRef({ count: 0, lastX: 0, lastDir: 0 });
  const fxId = useRef(1);
  const tipIdx = useRef(0);
  const faceTimer = useRef<number | null>(null);
  const actTimer = useRef<number | null>(null);
  const idleSince = useRef(Date.now());

  const [storedVoice] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const prefsVoice = withDefaults(storedVoice);
  const speaker = useSpeaker(prefsVoice, () => undefined, () => undefined, () => undefined, () => true);
  const convo = useConversation(undefined, speaker.feed);
  const agent = useAgentChain(convo.send);
  useSavedChat(convo);
  const lastMascotTurn = convo.turns[convo.turns.length - 1];
  useEffect(() => {
    if (!agent.operating || !lastMascotTurn || lastMascotTurn.who === "You" || lastMascotTurn.streaming) return;
    if (!leadsOn(lastMascotTurn)) agent.finish();
  }, [agent, lastMascotTurn]);
  // Real growth (memories, learning, skills, completed tasks) colours the orb; refresh after each reply.
  const growth = useGrowth(convo.turns.length);
  // M97: questions about "this" page/document/app read the app you're in (per Screen access).
  const [pendingRead, setPendingRead] = useState<string | null>(null);
  const [memoryOn, setMemoryOn] = useState<boolean | null>(null);
  useEffect(() => {
    if (!inDesktop()) return;
    void ipc.memoryConsent().then((on) => setMemoryOn(!!on)).catch(() => undefined);
  }, []);
  // M100: the orb is Nexonic AI's sub-agent. Agent mode (on by default in the floating orb)
  // lets it operate apps step by step; it shows live activity and a report when done.
  const [agentMode, setAgentMode] = usePersisted<boolean>("orb-agent-mode", true);
  const setAgentWatch = agent.setWatch;
  useEffect(() => {
    if (standalone) setAgentWatch(agentMode);
  }, [standalone, agentMode, setAgentWatch]);
  const [task, setTask] = useState<{ goal: string; from: number; at: number; remoteId?: string } | null>(null);
  const [report, setReport] = useState<TaskReport | null>(null);
  const taskTurns = task ? convo.turns.slice(task.from) : [];
  const liveSteps = collectSteps(taskTurns);
  const waitingStep = liveSteps.some((x) => x.state === "ask");
  const taskBusy = !!task && (agent.operating || convo.busy || waitingStep || pendingRead !== null);
  const beginTask = (goal: string, remoteId?: string) => {
    setReport(null);
    setTask({ goal, from: convo.turns.length, at: Date.now(), remoteId });
  };
  // M108: tell the phone how its task is going.
  const remoteId = task?.remoteId;
  const ask = waitingFor(taskTurns);
  const liveKey = liveSteps.map((x) => `${x.state}:${x.label}`).join("|");
  useEffect(() => {
    if (!remoteId) return;
    void ipc.remoteReport(remoteId, ask ? "waiting" : "running", formatStepList(liveSteps), "", ask).catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [remoteId, liveKey, ask]);
  // A step that needs your OK opens the chat so you can approve it.
  useEffect(() => {
    if (waitingStep && !drawerOpen) setDrawerOpen(true);
  }, [waitingStep, drawerOpen]);
  // The newest message, or the step that waits, stays in view.
  const chatRef = useRef<HTMLUListElement>(null);
  const lastText = convo.turns[convo.turns.length - 1]?.text.length ?? 0;
  useEffect(() => {
    const el = chatRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [convo.turns.length, lastText, liveKey, drawerOpen]);
  // Small talk leaves by itself, so it does not cover what you work on; reports and meetings stay.
  useEffect(() => {
    if (!say || say.kind === "Report" || say.kind === "Coming up") return;
    const t = window.setTimeout(() => setSay(null), 9_000 + say.text.length * 50);
    return () => window.clearTimeout(t);
  }, [say]);
  // When the task settles, write the report (only for tasks that did something).
  useEffect(() => {
    if (!task || taskBusy) return;
    const t = window.setTimeout(() => {
      const turns = convo.turns.slice(task.from);
      const r = buildReport(task.goal, turns, task.at);
      setTask(null);
      if (task.remoteId) {
        const end = remoteEnd(r, agent.note);
        void ipc.remoteReport(task.remoteId, end.state, formatStepList(r.steps), end.outcome).catch(() => undefined);
      }
      if (!r.steps.length) return;
      setReport(r);
      setSay({ kind: "Report", text: reportHeadline(r) });
      if (memoryOn !== false) void ipc.rememberNote(reportMemoryNote(r), "nexo", "episodic").catch(() => undefined);
    }, 1500);
    return () => window.clearTimeout(t);
  }, [task, taskBusy, convo.turns, memoryOn]);


  const settleAction = useCallback((id: number, a: TurnAction) => {
    convo.settle(id, a);
    if (a.state !== "ask") agent.continueAfterAction(a);
    if (a.state !== "ask") {
      void ipc.outcomeRecord(a.kind, a.target, a.state, a.result ?? "").catch(() => undefined);
    }
  }, [convo, agent]);

  const settleTool = useCallback((id: number, index: number, tool: TurnTool) => {
    convo.settleTool(id, index, tool);
    if (tool.state !== "ask") {
      void ipc.outcomeRecord(tool.kind, tool.target, tool.state, tool.output?.title ?? tool.error ?? "").catch(() => undefined);
    }
  }, [convo]);


  const quickPrompt = (template: string) => {
    setCtxMenu(null);
    setDrawerOpen(true);
    setDraft(template);
  };

  const listening = useListening({
    locale: prefsVoice.listenLocale,
    autoSend: true,
    onHeard: setDraft,
    onFinal: (text) => {
      if (!text.trim()) return;
      // While Nexo works in your apps, what you say steers it ("the second one", "stop").
      if (agent.steer(text)) {
        voiceRef.current.heardSomething();
        setDraft("");
        return;
      }
      // M101: "thanks, that's all" closes the voice conversation instead of asking.
      if (isConversationEnd(text)) {
        voiceRef.current.end();
        setSay({ kind: ai(), text: "Okay. Say “Hey Nexo” when you need me." });
        return;
      }
      voiceRef.current.heardSomething();
      void askNexo(text);
    },
    onLevel: () => undefined,
  });
  // M101: after Nexo replies by voice, the mic opens again for a follow-up.
  const voice = useVoiceConversation({
    busy: convo.busy && !agent.operating,
    talking: !!speaker.talking,
    phase: listening.phase,
    start: () => void listening.start(),
    enabled: true,
  });
  const voiceRef = useRef(voice);
  voiceRef.current = voice;
  /** Mic button: start a voice conversation, or end it. */
  const toggleVoice = () => {
    if (listening.phase === "listening" || voice.active) {
      voice.end();
      void listening.stop();
      return;
    }
    speaker.stop();
    voice.begin();
    void listening.start();
  };

  // M98: "Hey Nexo" — the wake word brings up the orb; the rest of the sentence is the question,
  // otherwise Nexo listens for it. Only the window Rust picked receives the event.
  const wakeRef = useRef<(rest: string) => void>(() => undefined);
  const wokeAt = useRef(0);
  wakeRef.current = (rest: string) => {
    wokeAt.current = Date.now();
    setCtxMenu(null);
    setDrawerOpen(true);
    flashFace("happy", 1800);
    // "Hey Nexo" while Nexo is talking interrupts it.
    speaker.stop();
    voiceRef.current.begin();
    if (rest.trim().split(/\s+/).filter(Boolean).length >= 2) {
      voiceRef.current.heardSomething();
      void askNexo(rest);
    } else {
      setSay({ kind: ai(), text: "Yes? I'm listening." });
      void listening.start();
    }
  };
  // Without a microphone there is no conversation to wait for; the reason is shown in the chat.
  useEffect(() => {
    if (!listening.error) return;
    voiceRef.current.end();
    setDrawerOpen(true);
  }, [listening.error]);

  /** M119, the talk shortcut: start talking, or stop everything Nexo does right now. */
  const talkRef = useRef<() => void>(() => undefined);
  talkRef.current = () => {
    if (voice.active || listening.phase !== "idle" || agent.operating || speaker.talking || convo.busy) {
      agent.halt();
      convo.stop();
      speaker.stop();
      voice.end();
      void listening.stop();
      setSay({ kind: ai(), text: "Stopped." });
      return;
    }
    wakeRef.current("");
  };
  /** Asked fresh each time: the brain can have changed in the main window, and this one may just have opened. */
  const brainReady = async (): Promise<boolean> => {
    const b = await ipc.brainStatus().catch(() => null);
    if (b) setBrain(b);
    return !!(b ?? brain)?.ready;
  };
  // M104: Nexo speaks up — morning briefing / weekly summary, and meeting heads-ups.
  const briefRef = useRef<(kind: string, context: string) => unknown>(() => undefined);
  briefRef.current = async (kind: string, context: string) => {
    setCtxMenu(null);
    setDrawerOpen(true);
    flashFace("happy", 1800);
    if (!(await brainReady())) {
      setSay({ kind: ai(), text: "Your briefing is ready, but I need a brain first: pick one in Intelligence." });
      return;
    }
    void agent.ask(briefingQuery(kind), { label: briefingContextLabel(kind), text: context });
  };
  const busyRef = useRef(false);
  busyRef.current = convo.busy || taskBusy || !!task;
  // M108: a task sent from the paired phone runs here like any request.
  const remoteRef = useRef<(id: string, text: string) => unknown>(() => undefined);
  remoteRef.current = async (id: string, text: string) => {
    setCtxMenu(null);
    setDrawerOpen(true);
    flashFace("happy", 1800);
    setSay({ kind: "From your phone", text });
    // Something else is going on: this one waits its turn.
    for (let n = 0; busyRef.current; n++) {
      if (n >= 200) {
        void ipc.remoteReport(id, "failed", [], "Nexo was busy with something else on the computer. Try again later.").catch(() => undefined);
        return;
      }
      if (n === 0) void ipc.remoteReport(id, "running", ["Nexo finishes something else first"], "").catch(() => undefined);
      await new Promise((r) => window.setTimeout(r, 3000));
    }
    if (!(await brainReady())) {
      void ipc.remoteReport(id, "failed", [], "Nexo has no brain on the computer yet: pick one in Intelligence.").catch(() => undefined);
      return;
    }
    beginTask(text, id);
    void agent.ask(text);
  };
  const headsUpId = useRef(-1_000_000);
  const headsRef = useRef<(h: { title: string; at: string; minutes: number }) => void>(() => undefined);
  headsRef.current = (h) => {
    const line = headsUpMessage(h);
    flashFace("thinking", 2200);
    setSay({ kind: "Coming up", text: line });
    headsUpId.current -= 1;
    try { speaker.feed("Nexo", headsUpId.current, line, true); } catch { /* text only */ }
  };
  useEffect(() => {
    // The orb inside the main window stays quiet: there, App handles these events.
    if (!standalone || !inDesktop()) return;
    const offs: (() => void)[] = [];
    let gone = false;
    void import("@tauri-apps/api/event").then(async ({ listen: listenAny }) => {
      // Only what is meant for this window (see desktopWake.ts).
      const listen = <T,>(event: string, run: (e: { payload: T }) => void) => listenAny<T>(event, run, { target: "mascot" });
      const subs = await Promise.all([
        listen<{ rest: string }>("nexo-wake", (e) => wakeRef.current(e.payload?.rest ?? "")),
        listen("nexo-talk", () => talkRef.current()),
        listen<{ kind: string; context: string }>("nexo-briefing", (e) => briefRef.current(e.payload.kind, e.payload.context)),
        listen<{ title: string; at: string; minutes: number }>("nexo-headsup", (e) => headsRef.current(e.payload)),
        listen<{ id: string; text: string }>("remote-task", (e) => remoteRef.current(e.payload.id, e.payload.text)),
      ]);
      if (gone) {
        subs.forEach((u) => u());
        return;
      }
      offs.push(...subs);
      void ipc.mascotReady().catch(() => undefined);
    }).catch(() => undefined);
    return () => { gone = true; offs.forEach((u) => u()); };
  }, [standalone]);
  // Once the woken conversation is done, listen for "Hey Nexo" again right away.
  const wakeIdle = !convo.busy && !convo.speaking && listening.phase === "idle";
  useEffect(() => {
    if (!wakeIdle || !wokeAt.current || Date.now() - wokeAt.current > 5 * 60_000) return;
    const t = window.setTimeout(() => { wokeAt.current = 0; void ipc.wakeResume().catch(() => undefined); }, 2500);
    return () => window.clearTimeout(t);
  }, [wakeIdle]);

  const savedPosRef = useRef(savedPos);
  savedPosRef.current = savedPos;

  useEffect(() => {
    let gone = false;
    void loadMascotPrefs().then((p) => {
      if (gone) return;
      setPrefs(p);
      if (!savedPosRef.current) setPos(defaultPosition(p.side));
    });
    void ipc.brainStatus().then((b) => { if (!gone) setBrain(b); }).catch(() => undefined);
    void ipc.permissions().then((p) => { if (!gone) setPerms(p); }).catch(() => undefined);
    const onWeb = (e: Event) => {
      const custom = e as CustomEvent<MascotPrefs>;
      if (custom.detail) setPrefs(custom.detail);
    };
    window.addEventListener("nexo-mascot-prefs", onWeb);
    if (!inDesktop()) return () => { gone = true; window.removeEventListener("nexo-mascot-prefs", onWeb); };
    const offs: (() => void)[] = [];
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const u1 = await listen<MascotPrefs>("mascot-prefs-changed", (ev) => {
        if (!gone) setPrefs(ev.payload);
      });
      if (gone) { u1(); return; }
      offs.push(u1);
      const u2 = await listen<{ kind?: string; text?: string }>("nexo-mascot-say", (ev) => {
        if (!gone && ev.payload?.text) {
          setSay({ kind: ev.payload.kind || "Activity", text: ev.payload.text });
        }
      });
      if (gone) { u2(); return; }
      offs.push(u2);
    });
    return () => {
      gone = true;
      window.removeEventListener("nexo-mascot-prefs", onWeb);
      for (const u of offs) u();
    };
  }, []);

  // Keep mascot within viewport on window resize
  useEffect(() => {
    if (standalone) return;
    const onResize = () => setPos((p) => clampPos(p.x, p.y));
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [standalone]);

  // Dismiss context menu on outside click or Escape
  useEffect(() => {
    if (!ctxMenu) return;
    const close = () => setCtxMenu(null);
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [ctxMenu]);

  // Sync face with active conversation/voice
  useEffect(() => {
    if (convo.speaking) setFace("speaking");
    else if (convo.waiting || convo.busy) setFace("thinking");
    else if (listening.phase === "listening") setFace("listening");
    else if (activity === "sulk") setFace("shy");
    else if (activity === "idle" && Date.now() - idleSince.current > 30000) setFace("sleep");
  }, [convo.speaking, convo.waiting, convo.busy, listening.phase, activity]);

  // Pointer gaze tracking + petting detection
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      idleSince.current = Date.now();
      if (prefs.cameraGaze) return;
      const el = stageRef.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      const cx = r.left + r.width / 2;
      const cy = r.top + r.height * 0.42;
      setGaze(computeGaze(e.clientX - cx, e.clientY - cy));

      // Petting check (cursor moving back and forth across Nexo 5x)
      if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) {
        const dx = e.clientX - petStreak.current.lastX;
        const dir = dx > 6 ? 1 : dx < -6 ? -1 : 0;
        if (dir !== 0 && dir !== petStreak.current.lastDir) {
          petStreak.current.lastDir = dir;
          petStreak.current.count += 1;
          if (petStreak.current.count >= 5) {
            petStreak.current.count = 0;
            flashFace("love", 2200);
            spawnParticles("heart", 5);
            playTone(740, prefs.soundFx);
            setSay({ kind: ai(), text: "Aww, thank you! Always happy to help." });
          }
        }
        petStreak.current.lastX = e.clientX;
      }
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => window.removeEventListener("pointermove", onMove);
  }, [prefs.cameraGaze, prefs.soundFx]);

  // Gentle autonomous roaming / idle wake-up when unlocked
  useEffect(() => {
    if (standalone || !roaming || dragging || drawerOpen || ctxMenu) return;
    const id = window.setInterval(() => {
      if (Math.random() < 0.45 && activity === "idle") {
        setGaze(computeGaze((Math.random() - 0.5) * 320, (Math.random() - 0.5) * 180));
      }
      if (Date.now() - idleSince.current > 30000) {
        setFace("sleep");
      }
    }, 5500);
    return () => window.clearInterval(id);
  }, [standalone, roaming, dragging, drawerOpen, ctxMenu, activity]);

  // Opt-in local-only camera luminance centroid gaze tracking
  useEffect(() => {
    if (!prefs.cameraGaze || !navigator.mediaDevices?.getUserMedia) return;
    let cancelled = false;
    let stream: MediaStream | null = null;
    let timer = 0;
    const video = document.createElement("video");
    video.playsInline = true;
    video.muted = true;
    const canvas = document.createElement("canvas");
    canvas.width = 32;
    canvas.height = 24;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });

    navigator.mediaDevices
      .getUserMedia({ video: { width: 160, height: 120, facingMode: "user" }, audio: false })
      .then((s) => {
        if (cancelled) {
          s.getTracks().forEach((t) => t.stop());
          return;
        }
        stream = s;
        video.srcObject = s;
        void video.play();
        timer = window.setInterval(() => {
          if (!ctx || video.readyState < 2) return;
          ctx.drawImage(video, 0, 0, 32, 24);
          const data = ctx.getImageData(0, 0, 32, 24).data;
          let sumW = 0;
          let wx = 0;
          let wy = 0;
          for (let y = 0; y < 24; y++) {
            for (let x = 0; x < 32; x++) {
              const idx = (y * 32 + x) * 4;
              const luma = data[idx]! * 0.3 + data[idx + 1]! * 0.59 + data[idx + 2]! * 0.11;
              if (luma > 85) {
                sumW += luma;
                wx += (16 - x) * luma;
                wy += (y - 12) * luma;
              }
            }
          }
          if (sumW > 0) setGaze(computeGaze((wx / sumW) * 24, (wy / sumW) * 22));
        }, 180);
      })
      .catch(() => {
        if (!cancelled) setSay({ kind: "Camera", text: "Camera gaze unavailable — tracking pointer instead." });
      });

    return () => {
      cancelled = true;
      window.clearInterval(timer);
      stream?.getTracks().forEach((t) => t.stop());
    };
  }, [prefs.cameraGaze]);

  const flashFace = useCallback((f: MascotFace, ms = 1800) => {
    setFace(f);
    if (faceTimer.current) window.clearTimeout(faceTimer.current);
    faceTimer.current = window.setTimeout(() => setFace("normal"), ms);
  }, []);

  const spawnParticles = useCallback((kind: FloatingFx["kind"], count: number) => {
    const items: FloatingFx[] = Array.from({ length: count }, () => ({
      id: fxId.current++,
      kind,
      x: 10 + Math.random() * 110,
      y: 25 + Math.random() * 80,
      size: kind === "bubble" ? 14 + Math.random() * 14 : 10,
    }));
    setFx((prev) => [...prev.slice(-14), ...items]);
    window.setTimeout(() => {
      const ids = new Set(items.map((i) => i.id));
      setFx((prev) => prev.filter((item) => !ids.has(item.id)));
    }, 3600);
  }, []);

  // Free drag-and-throw anywhere across screen
  const handlePointerDownDrag = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    setCtxMenu(null);
    idleSince.current = Date.now();
    if (standalone && inDesktop()) {
      void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().startDragging()).catch(() => undefined);
      return;
    }
    const now = performance.now();
    dragState.current = {
      sx: e.clientX,
      sy: e.clientY,
      ox: pos.x,
      oy: pos.y,
      lx: e.clientX,
      ly: e.clientY,
      lt: now,
      vx: 0,
      vy: 0,
      moved: false,
    };

    const onMove = (ev: PointerEvent) => {
      const st = dragState.current;
      if (!st) return;
      const dx = ev.clientX - st.sx;
      const dy = ev.clientY - st.sy;
      if (!st.moved && Math.hypot(dx, dy) < 5) return;
      st.moved = true;
      setDragging(true);
      const t = performance.now();
      const dt = Math.max(0.008, (t - st.lt) / 1000);
      const vx = (ev.clientX - st.lx) / dt;
      const vy = (ev.clientY - st.ly) / dt;
      st.vx = st.vx * 0.55 + vx * 0.45;
      st.vy = st.vy * 0.55 + vy * 0.45;
      st.lx = ev.clientX;
      st.ly = ev.clientY;
      st.lt = t;
      setVelocity({ vx: st.vx, vy: st.vy });
      setPos(clampPos(st.ox + dx, st.oy + dy));
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      const st = dragState.current;
      dragState.current = null;
      if (!st || !st.moved) {
        setDragging(false);
        return;
      }
      suppressClick.current = true;
      window.setTimeout(() => { suppressClick.current = false; }, 60);
      setDragging(false);

      // Smooth throw momentum & edge settle
      let cvx = Math.max(-900, Math.min(900, st.vx * 0.35));
      let cvy = Math.max(-900, Math.min(900, st.vy * 0.35));
      const speed = Math.hypot(st.vx, st.vy);
      if (speed > 1100) {
        flashFace("dizzy", 1800);
        setPopWord("WHEEE!");
        window.setTimeout(() => setPopWord(null), 950);
      }
      setPos((cur) => {
        let nx = cur.x + cvx * 0.14;
        let ny = cur.y + cvy * 0.14;
        const clamped = clampPos(nx, ny);
        if (nx !== clamped.x) cvx *= -0.4;
        if (ny !== clamped.y) cvy *= -0.4;
        setSavedPos(clamped);
        return clamped;
      });
      setVelocity({ vx: 0, vy: 0 });
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const handleZoneTap = (zone: MascotZone) => {
    if (suppressClick.current) return;
    // Tapping the orb while it talks stops the speech.
    if (speaker.talking) {
      speaker.stop();
      return;
    }
    idleSince.current = Date.now();
    clickStreak.current += 1;
    setTapPulse((n) => n + 1);

    if (clickStreak.current >= 6) {
      clickStreak.current = 0;
      setActivity("sulk");
      setPopWord("HMPH!");
      setSay({ kind: ai(), text: "Too many pokes! Catching my breath for a moment…" });
      playTone(280, prefs.soundFx);
      window.setTimeout(() => {
        setActivity("idle");
        setPopWord(null);
      }, 3000);
      return;
    }

    const r = HIT_ZONE_REACTIONS[zone];
    setPopWord(r.label);
    flashFace(clickStreak.current === 4 ? "dizzy" : r.face, 1400);
    playTone(r.freq, prefs.soundFx);
    if (zone === "chest") spawnParticles("heart", 4);
    window.setTimeout(() => {
      setPopWord((cur) => (cur === r.label ? null : cur));
    }, 950);
  };

  const runActivity = (kind: "cookie" | "bubbles" | "dance" | "ride" | "tip") => {
    setCtxMenu(null);
    idleSince.current = Date.now();
    if (!prefs.funActivities && kind !== "tip") {
      setSay({ kind: ai(), text: "Fun activities are paused in Mascot Preferences." });
      return;
    }
    if (actTimer.current) window.clearTimeout(actTimer.current);
    if (kind === "cookie") {
      cookieStreak.current += 1;
      spawnParticles("crumb", 6);
      playTone(640, prefs.soundFx);
      if (cookieStreak.current >= 3) {
        cookieStreak.current = 0;
        flashFace("dizzy", 2400);
        setSay({ kind: "Treat", text: "Sugar rush! That third cookie got me spinning!" });
      } else {
        flashFace("happy", 1800);
        setSay({ kind: "Treat", text: "Crunch! Thank you — ready whenever you need help." });
      }
    } else if (kind === "bubbles") {
      spawnParticles("bubble", 8);
      playTone(760, prefs.soundFx);
      flashFace("wink", 1600);
      setSay({ kind: "Fun", text: "Tap the bubbles to pop them!" });
    } else if (kind === "dance") {
      setActivity("dance");
      spawnParticles("note", 5);
      playTone(580, prefs.soundFx);
      flashFace("love", 2600);
      actTimer.current = window.setTimeout(() => setActivity("idle"), 2800);
    } else if (kind === "ride") {
      setActivity("ride");
      playTone(420, prefs.soundFx);
      flashFace("wink", 2600);
      setSay({ kind: "Float", text: "Floating across your workspace!" });
      actTimer.current = window.setTimeout(() => setActivity("idle"), 2800);
    } else {
      const tip = MASCOT_TIPS[tipIdx.current % MASCOT_TIPS.length]!;
      tipIdx.current += 1;
      flashFace("happy", 2200);
      setSay({ kind: ai(), text: tip });
    }
  };

  const askNexo = async (question: string) => {
    const q = question.trim();
    if (agent.steer(q)) {
      setDraft("");
      return;
    }
    if (!q || convo.busy) return;
    if (!(await brainReady())) {
      setSay({
        kind: ai(),
        text: inDesktop()
          ? "Pick your local Qwen3.5 brain or add an API key in Intelligence first."
          : "Ask Nexo runs with your active brain in the desktop app.",
      });
      return;
    }
    setDraft("");
    setDrawerOpen(true);
    beginTask(q);
    // The floating orb answers about the app you're working in: a browser page, a
    // document, code, an email… Only questions that point at it read the screen.
    if (standalone && inDesktop() && prefs.screenAccess !== "off" && !perms?.stopped && refersToWork(q)) {
      if (prefs.screenAccess === "ask") {
        setPendingRead(q);
        return;
      }
      await askWithWork(q);
      return;
    }
    await agent.ask(q);
  };

  /** Reads the app you were working in, asks with it attached, and (if memory is on) keeps a dated note. */
  const askWithWork = async (q: string) => {
    setPendingRead(null);
    const work: WorkContext | null = await readActiveWork();
    if (!work) {
      setSay({ kind: "Screen", text: "I couldn't read the app you're in. Check Screen permission in Awareness, then ask again." });
      await agent.ask(q);
      return;
    }
    await agent.ask(q, asTurnContext(work));
    if (memoryOn) void ipc.rememberNote(workMemoryNote(work, q), "nexo", "episodic").catch(() => undefined);
  };

  // The desktop orb window is only as big as the orb; it grows for the chat, a speech bubble or the menu.
  const liveVisible = !drawerOpen && !!task && liveSteps.length > 0;
  const expanded = drawerOpen || !!ctxMenu || !!say || liveVisible;
  useEffect(() => {
    if (!standalone || !inDesktop()) return;
    void ipc.mascotSetExpanded(expanded).catch(() => undefined);
  }, [standalone, expanded]);

  const askAboutScreen = async () => {
    setCtxMenu(null);
    if (prefs.screenAccess === "off") {
      setSay({
        kind: "Access",
        text: "Screen access for Mascot is Off. Enable Ask first or Read-only in Privacy.",
      });
      return;
    }
    if (perms?.stopped) {
      setSay({ kind: "Safety", text: "Emergency stop is active. Resume in Privacy & Permissions first." });
      return;
    }
    if (!inDesktop()) {
      setSay({
        kind: "Screen",
        text: "Desktop screen reading activates in the macOS/Windows app (respecting your Custom Rules).",
      });
      return;
    }
    const seen = await ipc.seeScreen().catch(() => null);
    if (!seen) {
      setSay({ kind: "Screen", text: "Grant Screen permission in Awareness to let me read your active window." });
      return;
    }
    setDrawerOpen(true);
    const q = "Explain what is on my active screen and suggest the best next step.";
    await agent.ask(q, {
      label: seen.app || "Active window",
      text: seen.text,
      image: seen.preview ?? undefined,
    });
    if (memoryOn) void ipc.rememberNote(workMemoryNote({ app: seen.app || "Active window", title: seen.title, text: seen.text }, q), "nexo", "episodic").catch(() => undefined);
  };

  const toggleSound = () => {
    setCtxMenu(null);
    const next = { ...prefs, soundFx: !prefs.soundFx };
    setPrefs(next);
    void saveMascotPrefs(next);
  };

  const handleContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const x = typeof window !== "undefined" ? Math.min(window.innerWidth - 240, Math.max(8, e.clientX)) : e.clientX;
    const y = typeof window !== "undefined" ? Math.min(Math.max(12, window.innerHeight - 625), Math.max(12, e.clientY)) : e.clientY;
    setCtxMenu({ x, y });
  };

  // In the app window what the orb says and its chat hang above or below it, towards the middle, so the orb itself stays where it is.
  const shellClass = standalone
    ? `mascot-shell mascot-shell--${prefs.side}`
    : `mascot-float ${pos.x > window.innerWidth / 2 ? "at-right" : "at-left"} ${pos.y < 286 ? "at-top" : ""}`;
  const style = standalone ? undefined : { left: `${pos.x}px`, top: `${pos.y}px` };
  const lastReply = [...convo.turns].reverse().find((t) => t.who !== "You" && (t.text || t.error));

  return (
    <>
      <aside className={shellClass} style={style} aria-label={`${ai()} 3D Desktop Mascot`}>
        {/* The desktop orb is just the orb: Open/Hide live in the right-click menu. */}

        {liveVisible && (
          <div className="nexo-live" role="status" aria-live="polite">
            <div className="nexo-live-h">
              <span className="nexo-live-dot" />
              <b>{agent.paused ? "Waiting" : "Working"}</b>
              <small>step {Math.max(agent.step, liveSteps.length)}{agent.operating ? ` of ${agent.max}` : ""}</small>
              {agent.paused && <button type="button" className="nexo-qpill" onClick={agent.resume}>Continue</button>}
              <button type="button" className="nexo-qpill" onClick={() => { agent.halt(); convo.stop(); }}>Stop</button>
            </div>
            <ol>
              {liveSteps.slice(-4).map((st, i) => (
                <li key={i} className={`st-${st.state}`}>{st.label}</li>
              ))}
            </ol>
          </div>
        )}

        {!drawerOpen && !liveVisible && (say || lastReply?.streaming) && (
          <div className="nexo-say" role="status" onClick={() => { if (say?.kind === "Report") setDrawerOpen(true); }}>
            <span className="nexo-say-k">{lastReply?.streaming ? `${ai()} thinking…` : say?.kind ?? ai()}</span>
            <button type="button" className="nexo-say-close" aria-label="Dismiss speech" onClick={() => setSay(null)}>×</button>
            <div>{lastReply?.streaming ? (lastReply.text || "Thinking…") : say?.text}</div>
          </div>
        )}

        {drawerOpen && (
          <div className="nexo-drawer" role="dialog" aria-label={`Ask ${ai()}`}>
            <div className="nexo-drawer-head">
              <span>{ai()} · 3D Companion</span>
              <span className="mascot-win-btns">
                {!standalone && onNavigate && (
                  <button type="button" className="mascot-icon-btn" title="Mascot access settings" aria-label="Mascot access settings" onClick={() => onNavigate("privacy")}>
                    <Icon name="shield" size={13} />
                  </button>
                )}
                <button type="button" className="mascot-icon-btn" title="Close chat drawer" aria-label="Close chat drawer" onClick={() => setDrawerOpen(false)}>
                  <Icon name="x" size={13} />
                </button>
              </span>
            </div>
            <ul ref={chatRef} className="nexo-drawer-chat" aria-live="polite">
              {convo.turns.length === 0 && (
                <li className="nexo-drawer-turn">
                  <b>{ai()}</b>
                  <p>Drag me anywhere on your screen, right-click for quick actions, or ask me anything!</p>
                </li>
              )}
              {convo.turns.filter((t) => !t.internal).slice(-6).map((t) => (
                <li key={t.id} className={`nexo-drawer-turn ${t.who === "You" ? "you" : ""}`}>
                  <b>{t.who}</b>
                  {t.reasoning && t.who !== "You" && (
                    <details className="nexo-think-details">
                      <summary>Thinking</summary>
                      <small>{t.reasoning}</small>
                    </details>
                  )}
                  {t.plan && t.plan.length > 0 && t.who !== "You" && (
                    <div className="nexo-plan-mini">
                      {t.plan.slice(0, 4).map((p, idx) => (
                        <small key={idx}>{p.checked ? "✓" : "•"} {p.text}</small>
                      ))}
                    </div>
                  )}
                  {t.text && t.who !== "You" ? <Reply text={t.text} streaming={t.streaming} /> : <p dir="auto">{t.text || (t.streaming ? "Thinking…" : t.error || "")}</p>}
                  {t.tools && t.tools.length > 0 && t.who !== "You" && (
                    <ToolBatch
                      tools={t.tools}
                      busyReply={convo.busy}
                      operating={agent.operating && t.id === lastMascotTurn?.id}
                      onSettle={(i, next) => settleTool(t.id, i, next)}
                      onContinue={agent.continueWith}
                    />
                  )}
                  {t.action && t.who !== "You" && (
                    <ActionChip who={t.who} action={t.action} onSettle={(a) => settleAction(t.id, a)} onHeld={agent.hold} watch={agent.operating && t.id === lastMascotTurn?.id} paused={agent.paused} />
                  )}
                </li>
              ))}
              {agent.note && (
                <li className="nexo-drawer-turn" role="status">
                  <small>{agent.note}</small>
                </li>
              )}
            </ul>
            <div className="nexo-drawer-foot">
              {report && (
                <div className="nexo-report" role="region" aria-label="Task report">
                  <div className="nexo-report-h">
                    <b>Report</b>
                    <small>{reportHeadline(report)}</small>
                    <button type="button" className="mascot-icon-btn" aria-label="Close report" onClick={() => setReport(null)}>
                      <Icon name="x" size={11} />
                    </button>
                  </div>
                  <p className="nexo-report-goal">“{report.goal}”</p>
                  <ol>
                    {report.steps.map((st, i) => (
                      <li key={i} className={`st-${st.state}`} title={st.detail}>{st.label}</li>
                    ))}
                  </ol>
                  {report.outcome && <p className="nexo-report-out">{report.outcome}</p>}
                </div>
              )}
              {pendingRead && (
                <div className="nexo-read-ask" role="group" aria-label="Read the app you're working in?">
                  <small>Read the app you're working in to answer this?</small>
                  <span>
                    <button type="button" className="nexo-qpill on" onClick={() => void askWithWork(pendingRead)}>Read and answer</button>
                    <button type="button" className="nexo-qpill" onClick={() => { const q = pendingRead; setPendingRead(null); void agent.ask(q); }}>Answer without</button>
                  </span>
                </div>
              )}
              {memoryOn === false && (
                <div className="nexo-read-ask" role="group" aria-label="Memory">
                  <small>{ai()} forgets our chats and what you worked on. Keep them (encrypted, on this device) so you can ask about them any time?</small>
                  <span>
                    <button type="button" className="nexo-qpill on" onClick={() => void ipc.memorySetConsent(true).then((on) => setMemoryOn(!!on)).catch(() => undefined)}>Remember everything</button>
                  </span>
                </div>
              )}
              {listening.error && <p className="chat-error" role="alert">{listening.error} <button type="button" className="link" onClick={listening.clearError}>OK</button></p>}
              <OperatingBanner agent={agent} className="nexo-watch-banner" buttonClass="nexo-qpill" onStop={() => { agent.halt(); convo.stop(); }} />
              {/* While Nexo works, the steps and what waits for your OK need the room. */}
              <div className="nexo-quick-pills" hidden={agent.operating || waitingStep}>
                <button
                  type="button"
                  className={`nexo-qpill ${agent.watch ? "on" : ""}`}
                  role="switch"
                  aria-checked={agent.watch}
                  title="Agent mode: Nexo opens apps and settings, clicks and types for you step by step while you watch, then reports what it did"
                  onClick={() => { const v = !agent.watch; agent.setWatch(v); if (standalone) setAgentMode(v); }}
                >
                  Agent mode {agent.watch ? "on" : "off"}
                </button>
                <button type="button" className="nexo-qpill" disabled={prefs.screenAccess === "off"} onClick={() => void askAboutScreen()}>
                  Screen ({prefs.screenAccess})
                </button>
                <button type="button" className="nexo-qpill" onClick={() => quickPrompt("Find my file: ")}>
                  Find File
                </button>
                <button type="button" className="nexo-qpill" onClick={() => quickPrompt("Search the web for ")}>
                  Web Search
                </button>
                <button type="button" className="nexo-qpill" onClick={() => quickPrompt("Send an email to ")}>
                  Send Email
                </button>
                <button type="button" className="nexo-qpill" onClick={() => quickPrompt("Change setting: ")}>
                  Settings
                </button>
                <button type="button" className={`nexo-qpill ${voice.active ? "on" : ""}`} onClick={toggleVoice} title="Talk with Nexo: it keeps listening for follow-ups until you say thanks or stay quiet">
                  {voice.active || listening.phase === "listening" ? "End talk" : "Talk"}
                </button>
                {convo.turns.length > 0 && (
                  <button type="button" className="nexo-qpill" onClick={convo.clear}>Clear</button>
                )}
              </div>
              <form className="nexo-drawer-form" onSubmit={(e) => { e.preventDefault(); void askNexo(draft); }}>
                <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={`Ask ${ai()}…`} aria-label={`Ask ${ai()}`} />
                <button type="submit" className="mascot-icon-btn" aria-label="Send" disabled={!draft.trim()}>
                  <Icon name="play" size={12} />
                </button>
              </form>
            </div>
          </div>
        )}

        <div className="nexo-stage">
          <div className={`nexo-3d-wrap ${dragging ? "dragging" : ""}`} ref={stageRef} title="Drag anywhere · Right-click for menu">
            <div className="nexo-fx-layer" aria-hidden="true">
              {popWord && <span className="nexo-pop-word">{popWord}</span>}
              {fx.map((item) =>
                item.kind === "bubble" ? (
                  <button
                    key={item.id}
                    type="button"
                    tabIndex={-1}
                    className="nexo-bubble"
                    style={{ left: item.x, bottom: item.y, width: item.size, height: item.size }}
                    onClick={() => {
                      playTone(880, prefs.soundFx);
                      setFx((prev) => prev.filter((p) => p.id !== item.id));
                    }}
                  />
                ) : (
                  <span
                    key={item.id}
                    className="nexo-bubble"
                    style={{
                      left: item.x,
                      bottom: item.y,
                      width: 9,
                      height: 9,
                      border: 0,
                      background: item.kind === "heart" ? "#fb7185" : item.kind === "note" ? "#818cf8" : "#f59e0b",
                    }}
                  />
                ),
              )}
            </div>
            <NexoOrb3D
              face={face}
              activity={activity}
              gaze={gaze}
              dragging={dragging}
              velocity={velocity}
              tapPulse={tapPulse}
              speaking={!!convo.speaking}
              growth={growth}
              onZoneTap={handleZoneTap}
              onContextMenu={handleContextMenu}
              onPointerDownDrag={handlePointerDownDrag}
              onOpen={() => setDrawerOpen((v) => !v)}
            />
          </div>

          {/* Just the orb: everything that was on the old action bar lives in the right-click menu; double-click opens the conversation. */}
        </div>
      </aside>

      {ctxMenu && (
        <div
          className="nexo-ctx-menu"
          role="menu"
          aria-label={`${ai()} Mascot options`}
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onPointerDown={(e) => e.stopPropagation()}
        >
          <div className="nexo-ctx-head">{ai()} Mascot Menu</div>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); setDrawerOpen(true); }}>
            <span>Ask {ai()} a question</span><small>Brain</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => void askAboutScreen()}>
            <span>Explain active screen</span><small>{prefs.screenAccess}</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => quickPrompt("Find my file: ")}>
            <span>Find a file on computer</span><small>Search</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => quickPrompt("Open website and find out: ")}>
            <span>Browse &amp; research web</span><small>Web</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => quickPrompt("Send an email to ")}>
            <span>Compose &amp; send email</span><small>Mail</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => quickPrompt("Change setting: ")}>
            <span>Change computer/app setting</span><small>System</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); setDrawerOpen(true); toggleVoice(); }}>
            <span>{listening.phase === "listening" ? "Stop listening" : "Voice chat"}</span><small>Mic</small>
          </button>
          <div className="nexo-ctx-sep" />
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => runActivity("cookie")}>
            <span>Give {ai()} a cookie</span><small>Treat</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => runActivity("bubbles")}>
            <span>Blow soap bubbles</span><small>Fun</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => runActivity("ride")}>
            <span>Float across the screen</span><small>3D</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => runActivity("dance")}>
            <span>Dance groove</span><small>3D</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => runActivity("tip")}>
            <span>Tell a joke or tip</span><small>Say</small>
          </button>
          <div className="nexo-ctx-sep" />
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); setRoaming((r) => !r); }}>
            <span>{roaming ? "Park in place" : "Free look / idle"}</span><small>{roaming ? "Active" : "Parked"}</small>
          </button>
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={toggleSound}>
            <span>Sound chimes</span><small>{prefs.soundFx ? "On" : "Off"}</small>
          </button>
          {!standalone && (
            <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); const p = defaultPosition(prefs.side); setPos(p); setSavedPos(p); }}>
              <span>Reset corner position</span><small>Home</small>
            </button>
          )}
          {!standalone && onNavigate && (
            <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); onNavigate("privacy"); }}>
              <span>Mascot access settings</span><small>Privacy</small>
            </button>
          )}
          <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => {
            setCtxMenu(null);
            void ipc.undoList().then((l) => {
              const last = l?.find((e) => !e.undone);
              if (!last) { setSay({ kind: "Undo", text: "Nothing to undo." }); return; }
              void ipc.undoRun(last.id).then((m) => setSay({ kind: "Undo", text: m ?? "Done." })).catch((e) => setSay({ kind: "Undo", text: String(e) }));
            });
          }}>
            <span>Undo last change</span><small>Undo</small>
          </button>
          {standalone && (
            <button type="button" role="menuitem" className="nexo-ctx-item" onClick={() => { setCtxMenu(null); void ipc.ambientOpenMain(); }}>
              <span>Open Nexonic AI</span><small>App</small>
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="nexo-ctx-item"
            onClick={() => {
              setCtxMenu(null);
              if (standalone && inDesktop()) void ipc.mascotHide();
              else onClosePreview?.();
            }}
          >
            <span>Hide {ai()} Mascot</span><small>Close</small>
          </button>
        </div>
      )}
    </>
  );
}
