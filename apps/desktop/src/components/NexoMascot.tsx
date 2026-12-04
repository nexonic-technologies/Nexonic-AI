/** Persistent Interactive Nexo Desktop Mascot (M69).
 *  Matches nexonictechnologies.com's glossy indigo Nexo companion while connecting
 *  directly to Nexo's full on-device/cloud brain, voice, memory, Custom Rules, and
 *  user-configured screen/camera boundaries. */

import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { ActionChip } from "./ActionChip";
import { ai } from "../lib/assistant";
import { useConversation } from "../lib/conversation";
import { inDesktop, ipc, type BrainStatus, type MascotPrefs, type PermissionsView } from "../lib/ipc";
import {
  DEFAULT_MASCOT_PREFS,
  HIT_ZONE_REACTIONS,
  MASCOT_TIPS,
  computeGaze,
  loadMascotPrefs,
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
  /** True when running inside its own Tauri ?mascot=1 floating corner window. */
  standalone?: boolean;
  /** Optional callback to hide/close preview in the main browser view. */
  onClosePreview?: () => void;
  /** Opens a specific section when in browser/preview mode (e.g. "privacy" or "ambient"). */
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
  } catch { /* ignore audio policy errors */ }
}

export function NexoMascot({ standalone = false, onClosePreview, onNavigate }: Props) {
  const [prefs, setPrefs] = useState<MascotPrefs>(DEFAULT_MASCOT_PREFS);
  const [brain, setBrain] = useState<BrainStatus | null>(null);
  const [perms, setPerms] = useState<PermissionsView | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [draft, setDraft] = useState("");
  const [say, setSay] = useState<{ kind: string; text: string } | null>(() => ({
    kind: ai(),
    text: timeGreeting(ai()),
  }));
  const [face, setFace] = useState<MascotFace>("happy");
  const [activity, setActivity] = useState<MascotActivity>("idle");
  const [popWord, setPopWord] = useState<string | null>(null);
  const [squish, setSquish] = useState(false);
  const [blinking, setBlinking] = useState(false);
  const [gaze, setGaze] = useState({ ex: 0, ey: 0, tilt: 0 });
  const [fx, setFx] = useState<FloatingFx[]>([]);

  const svgRef = useRef<SVGSVGElement>(null);
  const clickStreak = useRef(0);
  const cookieStreak = useRef(0);
  const fxId = useRef(1);
  const tipIdx = useRef(0);
  const faceTimer = useRef<number | null>(null);
  const actTimer = useRef<number | null>(null);

  const [storedVoice] = usePersisted<VoicePrefs>("voice", DEFAULT_VOICE_PREFS);
  const prefsVoice = withDefaults(storedVoice);
  const speaker = useSpeaker(prefsVoice, () => undefined, () => undefined, () => undefined, () => true);
  const convo = useConversation(undefined, speaker.feed);

  const listening = useListening({
    locale: prefsVoice.listenLocale,
    autoSend: true,
    onHeard: setDraft,
    onFinal: (text) => {
      if (text.trim()) void askNexo(text);
    },
    onLevel: () => undefined,
  });

  // Sync mascot prefs, brain & permissions
  useEffect(() => {
    void loadMascotPrefs().then(setPrefs);
    void ipc.brainStatus().then(setBrain).catch(() => undefined);
    void ipc.permissions().then(setPerms).catch(() => undefined);
    const onWeb = (e: Event) => {
      const custom = e as CustomEvent<MascotPrefs>;
      if (custom.detail) setPrefs(custom.detail);
    };
    window.addEventListener("nexo-mascot-prefs", onWeb);
    if (!inDesktop()) return () => window.removeEventListener("nexo-mascot-prefs", onWeb);
    let stop: (() => void) | null = null;
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<MascotPrefs>("mascot-prefs-changed", (ev) => setPrefs(ev.payload)).then((u) => {
        stop = u;
      }),
    );
    return () => {
      window.removeEventListener("nexo-mascot-prefs", onWeb);
      stop?.();
    };
  }, []);

  // Natural blinking loop (every 2.4 - 5s)
  useEffect(() => {
    let alive = true;
    let id = 0;
    const schedule = () => {
      id = window.setTimeout(() => {
        if (!alive) return;
        setBlinking(true);
        window.setTimeout(() => alive && setBlinking(false), 120);
        schedule();
      }, 2400 + Math.random() * 2600);
    };
    schedule();
    return () => {
      alive = false;
      window.clearTimeout(id);
    };
  }, []);

  // Sync expression with real brain/voice state
  useEffect(() => {
    if (convo.speaking) setFace("speaking");
    else if (convo.waiting || convo.busy) setFace("thinking");
    else if (listening.phase === "listening") setFace("listening");
    else if (activity === "sulk") setFace("shy");
    else if (activity === "idle") setFace("normal");
  }, [convo.speaking, convo.waiting, convo.busy, listening.phase, activity]);

  // Pointer gaze tracking
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (prefs.cameraGaze) return;
      const el = svgRef.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      const cx = r.left + r.width / 2;
      const cy = r.top + r.height * 0.42;
      setGaze(computeGaze(e.clientX - cx, e.clientY - cy));
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => window.removeEventListener("pointermove", onMove);
  }, [prefs.cameraGaze]);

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
                wx += (16 - x) * luma; // mirror user-facing webcam
                wy += (y - 12) * luma;
              }
            }
          }
          if (sumW > 0) {
            setGaze(computeGaze((wx / sumW) * 24, (wy / sumW) * 22));
          }
        }, 180);
      })
      .catch(() => {
        setSay({ kind: "Camera", text: "Camera gaze unavailable — tracking pointer instead." });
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
      x: 10 + Math.random() * 90,
      y: 20 + Math.random() * 60,
      size: kind === "bubble" ? 14 + Math.random() * 14 : 10,
    }));
    setFx((prev) => [...prev.slice(-14), ...items]);
    window.setTimeout(() => {
      const ids = new Set(items.map((i) => i.id));
      setFx((prev) => prev.filter((item) => !ids.has(item.id)));
    }, 3600);
  }, []);

  const handleZoneClick = (zone: MascotZone) => {
    clickStreak.current += 1;
    setSquish(true);
    window.setTimeout(() => setSquish(false), 180);

    if (clickStreak.current >= 6) {
      clickStreak.current = 0;
      setActivity("sulk");
      setPopWord("HMPH!");
      setSay({ kind: ai(), text: "Too many pokes! Turning away for a moment…" });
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
      spawnParticles("bubble", 7);
      playTone(760, prefs.soundFx);
      flashFace("wink", 1600);
      setSay({ kind: "Fun", text: "Tap the bubbles to pop them!" });
    } else if (kind === "dance") {
      setActivity("dance");
      spawnParticles("note", 4);
      playTone(580, prefs.soundFx);
      flashFace("love", 2600);
      actTimer.current = window.setTimeout(() => setActivity("idle"), 2800);
    } else if (kind === "ride") {
      setActivity("ride");
      playTone(420, prefs.soundFx);
      flashFace("wink", 2400);
      setSay({ kind: "Jetpack", text: "Thrusters engaged — flying across your workspace!" });
      actTimer.current = window.setTimeout(() => setActivity("idle"), 2600);
    } else {
      const tip = MASCOT_TIPS[tipIdx.current % MASCOT_TIPS.length]!;
      tipIdx.current += 1;
      flashFace("happy", 2200);
      setSay({ kind: ai(), text: tip });
    }
  };

  const askNexo = async (question: string) => {
    const q = question.trim();
    if (!q || convo.busy) return;
    if (!brain?.ready) {
      setSay({
        kind: ai(),
        text: inDesktop()
          ? "Pick your local Qwen3.5 brain or add an API key in Intelligence first."
          : "Ask Nexo runs with your active brain in the Mac/desktop app.",
      });
      return;
    }
    setDraft("");
    setDrawerOpen(true);
    await convo.send(q);
  };

  const askAboutScreen = async () => {
    if (prefs.screenAccess === "off") {
      setSay({
        kind: "Access",
        text: "Screen access for Mascot is currently Off. Enable Ask or Read-only in Privacy or Mascot Settings.",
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
    await convo.send("Explain what is on my active screen and suggest the best next step.", {
      label: seen.app || "Active window",
      text: seen.text,
      image: seen.preview ?? undefined,
    });
  };

  const shellClass = standalone
    ? `mascot-shell mascot-shell--${prefs.side}`
    : `mascot-float ${prefs.side === "left" ? "mascot-float--left" : ""}`;

  const visorBusy = face === "thinking" || face === "speaking" || face === "listening";
  const lastReply = [...convo.turns].reverse().find((t) => t.who !== "You" && (t.text || t.error));

  return (
    <aside className={shellClass} aria-label={`${ai()} Desktop Mascot`}>
      {standalone && (
        <div className="mascot-topbar" data-tauri-drag-region>
          <span className="mascot-status-pill" data-tauri-drag-region>
            <span className={`mascot-status-dot ${visorBusy ? "busy" : prefs.cameraGaze ? "gaze" : ""}`} />
            {ai()} · {prefs.cameraGaze ? "Camera gaze" : prefs.screenAccess === "read_only" ? "Read-only" : "Companion"}
          </span>
          <span className="mascot-win-btns">
            <button
              type="button"
              className="mascot-icon-btn"
              title="Open Nexonic AI"
              aria-label="Open Nexonic AI"
              onClick={() => void ipc.ambientOpenMain()}
            >
              <Icon name="external" size={13} />
            </button>
            <button
              type="button"
              className="mascot-icon-btn"
              title="Hide mascot"
              aria-label="Hide mascot"
              onClick={() => void ipc.mascotHide()}
            >
              <Icon name="x" size={13} />
            </button>
          </span>
        </div>
      )}

      {!drawerOpen && (say || lastReply?.streaming) && (
        <div className="nexo-say" role="status">
          <span className="nexo-say-k">{lastReply?.streaming ? `${ai()} thinking…` : say?.kind ?? ai()}</span>
          <button
            type="button"
            className="nexo-say-close"
            aria-label="Dismiss speech"
            onClick={() => setSay(null)}
          >
            ×
          </button>
          <div>{lastReply?.streaming ? (lastReply.text || "Thinking…") : say?.text}</div>
        </div>
      )}

      {drawerOpen && (
        <div className="nexo-drawer" role="dialog" aria-label={`Ask ${ai()}`}>
          <div className="nexo-drawer-head">
            <span>{ai()} · Quick Companion</span>
            <span className="mascot-win-btns">
              {!standalone && onNavigate && (
                <button
                  type="button"
                  className="mascot-icon-btn"
                  title="Mascot access settings"
                  aria-label="Mascot access settings"
                  onClick={() => onNavigate("privacy")}
                >
                  <Icon name="shield" size={13} />
                </button>
              )}
              <button
                type="button"
                className="mascot-icon-btn"
                title="Close chat drawer"
                aria-label="Close chat drawer"
                onClick={() => setDrawerOpen(false)}
              >
                <Icon name="x" size={13} />
              </button>
            </span>
          </div>

          <ul className="nexo-drawer-chat" aria-live="polite">
            {convo.turns.length === 0 && (
              <li className="nexo-drawer-turn">
                <b>{ai()}</b>
                <p>Ask anything, share your active screen, or use my voice &amp; fun dock below.</p>
              </li>
            )}
            {convo.turns.slice(-6).map((t) => (
              <li key={t.id} className={`nexo-drawer-turn ${t.who === "You" ? "you" : ""}`}>
                <b>{t.who}</b>
                <p>{t.text || (t.streaming ? "Thinking…" : t.error || "")}</p>
                {t.action && t.who !== "You" && (
                  <ActionChip who={t.who} action={t.action} onSettle={(a) => convo.settle(t.id, a)} />
                )}
              </li>
            ))}
          </ul>

          <div className="nexo-drawer-foot">
            <div className="nexo-quick-pills">
              <button
                type="button"
                className="nexo-qpill"
                disabled={prefs.screenAccess === "off"}
                onClick={() => void askAboutScreen()}
              >
                Explain Screen ({prefs.screenAccess})
              </button>
              <button
                type="button"
                className="nexo-qpill"
                onClick={() => void listening[listening.phase === "listening" ? "stop" : "start"]()}
              >
                {listening.phase === "listening" ? "Stop Mic" : "Voice"}
              </button>
              {convo.turns.length > 0 && (
                <button type="button" className="nexo-qpill" onClick={convo.clear}>
                  Clear
                </button>
              )}
            </div>
            <form
              className="nexo-drawer-form"
              onSubmit={(e) => {
                e.preventDefault();
                void askNexo(draft);
              }}
            >
              <input
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                placeholder={`Ask ${ai()}…`}
                aria-label={`Ask ${ai()}`}
              />
              <button type="submit" className="mascot-icon-btn" aria-label="Send" disabled={!draft.trim()}>
                <Icon name="play" size={12} />
              </button>
            </form>
          </div>
        </div>
      )}

      <div className="nexo-stage">
        <div className="nexo-fx-layer" aria-hidden="true">
          {popWord && <span className="nexo-pop-word">{popWord}</span>}
          {fx.map((item) =>
            item.kind === "bubble" ? (
              <button
                key={item.id}
                type="button"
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

        <svg
          ref={svgRef}
          viewBox="0 0 220 250"
          className={`nexo-stage-svg ${activity === "dance" ? "act-dance" : activity === "ride" ? "act-ride" : activity === "sulk" ? "act-sulk" : "idle-bob"} ${squish ? "squish" : ""} ${visorBusy ? "fast-bulb" : ""}`}
          role="img"
          aria-label={`${ai()} Mascot — click to interact`}
        >
          <defs>
            <linearGradient id="nexoHeadGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#6C66F2" />
              <stop offset="0.55" stopColor="#4338CA" />
              <stop offset="1" stopColor="#2A2387" />
            </linearGradient>
            <linearGradient id="nexoTorsoGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#5B54E8" />
              <stop offset="1" stopColor="#2A2387" />
            </linearGradient>
            <radialGradient id="nexoBulbGrad" cx="0.35" cy="0.3" r="0.8">
              <stop offset="0" stopColor="#FFD9C2" />
              <stop offset="0.5" stopColor="#F26B1B" />
              <stop offset="1" stopColor="#9A3412" />
            </radialGradient>
            <linearGradient id="nexoJetGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#FEF08A" />
              <stop offset="0.55" stopColor="#F97316" />
              <stop offset="1" stopColor="#EF4444" stopOpacity="0" />
            </linearGradient>
          </defs>

          <ellipse cx="110" cy="238" rx="44" ry="8" fill="rgb(10 14 26 / 0.55)" />

          <g className="nexo-whole">
            {/* Jetpack exhaust during ride */}
            {activity === "ride" && (
              <g>
                <ellipse cx="90" cy="222" rx="8" ry="18" fill="url(#nexoJetGrad)" />
                <ellipse cx="130" cy="222" rx="8" ry="18" fill="url(#nexoJetGrad)" />
              </g>
            )}

            {/* Feet */}
            <g onClick={() => handleZoneClick("feet")}>
              <rect x="78" y="208" width="24" height="16" rx="8" fill="#1E1B4B" />
              <rect x="118" y="208" width="24" height="16" rx="8" fill="#1E1B4B" />
            </g>

            {/* Left & Right Arms */}
            <g
              onClick={() => handleZoneClick("armL")}
              transform={face === "shy" ? "rotate(-40 60 155)" : activity === "ride" ? "rotate(-26 60 155)" : undefined}
            >
              <rect x="44" y="148" width="18" height="44" rx="9" fill="#3730A3" />
              <circle cx="53" cy="194" r="9" fill="#F26B1B" />
            </g>
            <g
              onClick={() => handleZoneClick("armR")}
              transform={face === "shy" ? "rotate(40 160 155)" : activity === "ride" ? "rotate(26 160 155)" : undefined}
            >
              <rect x="158" y="148" width="18" height="44" rx="9" fill="#3730A3" />
              <circle cx="167" cy="194" r="9" fill="#F26B1B" />
            </g>

            {/* Torso + White N Crest + Status LEDs */}
            <g onClick={() => handleZoneClick("chest")}>
              <rect x="68" y="140" width="84" height="72" rx="32" fill="url(#nexoTorsoGrad)" />
              <circle cx="110" cy="174" r="18" fill="#FFFFFF" opacity="0.96" />
              <path
                d="M102 183V165h4.2l7.6 10.6V165h4.2v18h-4.1l-7.7-10.7V183z"
                fill="#3730A3"
              />
              <circle cx="98" cy="200" r="3" fill="#22C55E" />
              <circle cx="122" cy="200" r="3" fill="#F8BC24" />
            </g>

            {/* Head group with gaze tilt */}
            <g transform={`rotate(${gaze.tilt} 110 90)`}>
              {/* Antenna */}
              <g onClick={() => handleZoneClick("antenna")}>
                <rect x="106" y="18" width="8" height="26" rx="4" fill="#C9CCE0" />
                <circle cx="110" cy="16" r="10" fill="url(#nexoBulbGrad)" className="nexo-bulb-pulse" />
              </g>

              {/* Ear pods */}
              <rect x="34" y="76" width="16" height="38" rx="8" fill="#C9CCE0" />
              <rect x="38" y="85" width="7" height="20" rx="3.5" fill="#F26B1B" />
              <rect x="170" y="76" width="16" height="38" rx="8" fill="#C9CCE0" />
              <rect x="175" y="85" width="7" height="20" rx="3.5" fill="#F26B1B" />

              {/* Head shell */}
              <rect
                x="46"
                y="40"
                width="128"
                height="102"
                rx="40"
                fill="url(#nexoHeadGrad)"
                onClick={() => handleZoneClick("head")}
              />
              <ellipse cx="86" cy="54" rx="28" ry="8" fill="#FFFFFF" opacity="0.18" />

              {/* Glossy Visor */}
              <rect
                x="60"
                y="58"
                width="100"
                height="66"
                rx="24"
                fill="#07080F"
                stroke="rgb(158 197 255 / 0.25)"
                strokeWidth="1.5"
                onClick={() => handleZoneClick("visor")}
              />

              {/* Eyes & Mouth */}
              <g
                transform={`translate(${gaze.ex}, ${gaze.ey})`}
                onClick={() => handleZoneClick("visor")}
              >
                {face === "love" ? (
                  <>
                    <path d="M84 86c0-4 6-6 9-2 3-4 9-2 9 2 0 5-9 10-9 10s-9-5-9-10z" fill="#FB7185" />
                    <path d="M118 86c0-4 6-6 9-2 3-4 9-2 9 2 0 5-9 10-9 10s-9-5-9-10z" fill="#FB7185" />
                  </>
                ) : face === "sleep" || face === "shy" || blinking ? (
                  <>
                    <path d="M82 90h18" stroke="#9EC5FF" strokeWidth="4" strokeLinecap="round" />
                    <path d="M120 90h18" stroke="#9EC5FF" strokeWidth="4" strokeLinecap="round" />
                  </>
                ) : face === "dizzy" ? (
                  <>
                    <text x="85" y="95" fill="#F8BC24" fontSize="16" fontWeight="700">@</text>
                    <text x="121" y="95" fill="#F8BC24" fontSize="16" fontWeight="700">@</text>
                  </>
                ) : (
                  <>
                    <rect
                      x="83"
                      y="78"
                      width="14"
                      height={face === "wink" ? 18 : 18}
                      rx="7"
                      fill={face === "thinking" ? "#A78BFA" : "#00DEC6"}
                    />
                    {face === "wink" ? (
                      <path d="M120 88q8-6 16 0" stroke="#00DEC6" strokeWidth="4" strokeLinecap="round" fill="none" />
                    ) : (
                      <rect
                        x="123"
                        y="78"
                        width="14"
                        height="18"
                        rx="7"
                        fill={face === "thinking" ? "#A78BFA" : "#00DEC6"}
                      />
                    )}
                    <circle cx="88" cy="83" r="2.5" fill="#FFFFFF" />
                    <circle cx="128" cy="83" r="2.5" fill="#FFFFFF" />
                  </>
                )}

                {/* Mouth */}
                {face === "speaking" ? (
                  <ellipse cx="110" cy="108" rx="8" ry="5" fill="#9EC5FF" />
                ) : face === "happy" || face === "love" || face === "wink" ? (
                  <path d="M98 105q12 10 24 0" stroke="#9EC5FF" strokeWidth="3.5" strokeLinecap="round" fill="none" />
                ) : (
                  <path d="M101 108q9 4 18 0" stroke="#9EC5FF" strokeWidth="3" strokeLinecap="round" fill="none" />
                )}
              </g>
            </g>
          </g>
        </svg>

        <div className="nexo-dock" role="toolbar" aria-label={`${ai()} Mascot actions`}>
          <button
            type="button"
            className={`nexo-dock-btn ${drawerOpen ? "on" : ""}`}
            onClick={() => setDrawerOpen((v) => !v)}
          >
            <Icon name="chat" size={12} /> Ask {ai()}
          </button>
          <button type="button" className="nexo-dock-btn" onClick={() => runActivity("cookie")}>
            Cookie
          </button>
          <button type="button" className="nexo-dock-btn" onClick={() => runActivity("bubbles")}>
            Bubbles
          </button>
          <button
            type="button"
            className={`nexo-dock-btn ${activity === "ride" ? "on" : ""}`}
            onClick={() => runActivity(activity === "ride" ? "dance" : "ride")}
          >
            {activity === "ride" ? "Dance" : "Jetpack"}
          </button>
          <button type="button" className="nexo-dock-btn" title="Tip or joke" onClick={() => runActivity("tip")}>
            <Icon name="spark" size={12} />
          </button>
          {!standalone && onClosePreview && (
            <button
              type="button"
              className="nexo-dock-btn"
              title="Close Mascot overlay"
              aria-label="Close Mascot overlay"
              onClick={onClosePreview}
            >
              <Icon name="x" size={12} />
            </button>
          )}
        </div>
      </div>
    </aside>
  );
}
