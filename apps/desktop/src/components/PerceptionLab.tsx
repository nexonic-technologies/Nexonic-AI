import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import {
  analyzeFacialExpression,
  analyzeMotionGrid,
  classifyDeviceAcceleration,
  DEFAULT_SENSOR_PREFS,
  detectCameraSnapshotWeb,
  drawPerceptionHud,
  listWebMediaCameras,
  mergeCameraDevices,
  trackHandClusters,
  type Box2D,
  type DeviceMotionReading,
  type FacialExpressionState,
  type MotionAnalysis,
  type TrackedHand,
} from "../lib/sensors";
import {
  inDesktop,
  ipc,
  type CameraDetection,
  type CameraDevice,
  type MotionEvent,
  type MotionSensitivity,
  type MotionSource,
  type ScreenUiSnapshot,
  type SensorPrefs,
} from "../lib/ipc";
import { ai } from "../lib/assistant";

function speakCue(text: string) {
  const clean = text.trim();
  if (!clean || typeof window === "undefined" || !("speechSynthesis" in window)) return;
  try {
    window.speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(clean.slice(0, 1200));
    u.rate = 1.02;
    window.speechSynthesis.speak(u);
  } catch {
    /* ignore speech synthesis restrictions */
  }
}

export function PerceptionLab({
  cameraGranted,
  screenGranted,
  stopped,
  onEnablePermission,
  onLookScreen,
}: {
  cameraGranted: boolean;
  screenGranted: boolean;
  stopped: boolean;
  onEnablePermission: (cap: "Camera" | "Screen") => void;
  onLookScreen: () => void;
}) {
  const canCamera = !inDesktop() || cameraGranted;
  const canScreen = !inDesktop() || screenGranted;

  const [prefs, setPrefs] = useState<SensorPrefs>(DEFAULT_SENSOR_PREFS);
  const [events, setEvents] = useState<MotionEvent[]>([]);
  const [cameras, setCameras] = useState<CameraDevice[]>([]);
  const [cameraPlatform, setCameraPlatform] = useState("Camera probe");
  const [selectedCam, setSelectedCam] = useState<string>("");
  const [motionLive, setMotionLive] = useState(false);
  const [announceMotion, setAnnounceMotion] = useState(false);
  const [analysis, setAnalysis] = useState<MotionAnalysis | null>(null);
  const [faceExpr, setFaceExpr] = useState<FacialExpressionState | null>(null);
  const [hands, setHands] = useState<TrackedHand[]>([]);
  const [liveBarcode, setLiveBarcode] = useState<string | null>(null);
  const [camDetect, setCamDetect] = useState<CameraDetection | null>(null);
  const [camBusy, setCamBusy] = useState(false);
  const [screenUi, setScreenUi] = useState<ScreenUiSnapshot | null>(null);
  const [uiBusy, setUiBusy] = useState(false);
  const [readingAloud, setReadingAloud] = useState(false);
  const [deviceMotionOn, setDeviceMotionOn] = useState(false);
  const [deviceReading, setDeviceReading] = useState<DeviceMotionReading | null>(null);
  const [imuSupported, setImuSupported] = useState<boolean>(
    () => typeof window !== "undefined" && "DeviceMotionEvent" in window,
  );
  const [error, setError] = useState<string | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const hudRef = useRef<HTMLCanvasElement | null>(null);
  const bgRef = useRef<Float32Array | null>(null);
  const prevLumaRef = useRef<Float32Array | null>(null);
  const prevHandsRef = useRef<TrackedHand[]>([]);
  const prevFaceBoxRef = useRef<Box2D | null>(null);
  const cachedFaceBoxRef = useRef<Box2D | null>(null);
  const waveHistRef = useRef<Map<number, number[]>>(new Map());
  const lastLogBySourceRef = useRef<Record<string, number>>({});
  const lastAnnounceRef = useRef(0);
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const announceRef = useRef(announceMotion);
  announceRef.current = announceMotion;

  const pushSensorEvent = useCallback(
    (source: MotionSource, level: number, zone: string, summary: string, speakText?: string) => {
      const nowMs = Date.now();
      const cooldownMs = Math.max(2, prefsRef.current.motionCooldownSecs) * 1000;
      const last = lastLogBySourceRef.current[source] ?? 0;
      if (nowMs - last < cooldownMs) return;
      lastLogBySourceRef.current[source] = nowMs;

      if (inDesktop()) {
        void ipc
          .sensorsRecordMotion(source, level, zone, summary)
          .then((st) => {
            if (st) setEvents(st.events);
          })
          .catch(() => undefined);
      } else {
        setEvents((cur) => [
          ...cur.slice(-19),
          {
            id: `mot-${source}-${nowMs}`,
            at: Math.floor(nowMs / 1000),
            source,
            level,
            zone,
            summary,
          },
        ]);
      }

      if (speakText && announceRef.current && nowMs - lastAnnounceRef.current >= cooldownMs) {
        lastAnnounceRef.current = nowMs;
        speakCue(speakText);
      }
    },
    [],
  );

  const refreshDevices = useCallback(async () => {
    const web = await listWebMediaCameras();
    if (!inDesktop()) {
      setCameras(web);
      setCameraPlatform("Browser WebRTC MediaDevices + Vision HUD");
      if (!selectedCam && web[0]) setSelectedCam(web[0].id);
      return;
    }
    const nativeInv = await ipc.cameraDevicesList().catch(() => null);
    const merged = mergeCameraDevices(nativeInv?.devices ?? [], web);
    setCameras(merged);
    if (nativeInv?.platformSupport) setCameraPlatform(nativeInv.platformSupport);
    if (!selectedCam && merged[0]) setSelectedCam(merged[0].id);
  }, [selectedCam]);

  useEffect(() => {
    void refreshDevices();
    if (!inDesktop()) return;
    let gone = false;
    let unlisten: (() => void) | undefined;
    void ipc.sensorsState().then((st) => {
      if (!gone && st) {
        setPrefs(st.prefs);
        setEvents(st.events);
        setDeviceMotionOn(st.prefs.deviceMotionEnabled && !st.stopped);
      }
    }).catch(() => undefined);
    void import("@tauri-apps/api/event").then(({ listen }) =>
      listen<{ prefs: SensorPrefs; events: MotionEvent[]; stopped: boolean }>("sensors-changed", (ev) => {
        if (!gone && ev.payload) {
          setPrefs(ev.payload.prefs);
          setEvents(ev.payload.events);
          if (ev.payload.stopped) {
            setMotionLive(false);
            setDeviceMotionOn(false);
          }
        }
      }).then((u) => {
        if (gone) u();
        else unlisten = u;
      }),
    );
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [refreshDevices]);

  useEffect(() => {
    if (stopped || (inDesktop() && !cameraGranted)) {
      setMotionLive(false);
    }
    if (stopped) {
      setDeviceMotionOn(false);
    }
  }, [stopped, cameraGranted]);

  const updatePrefs = useCallback(async (patch: Partial<SensorPrefs>) => {
    const next: SensorPrefs = { ...prefsRef.current, ...patch };
    setPrefs(next);
    if (!inDesktop()) return;
    try {
      const saved = await ipc.sensorsPrefsSet(next);
      if (saved) {
        setPrefs(saved.prefs);
        setEvents(saved.events);
      }
    } catch (err) {
      setError(String(err));
    }
  }, []);

  // Full Live Perception Loop: Camera Movement + Hand Tracking/Gestures + Facial Expressions + Barcodes
  useEffect(() => {
    if (!motionLive || stopped || !canCamera) return;
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
      setError("Live camera stream is unavailable in this runtime.");
      setMotionLive(false);
      return;
    }

    let cancelled = false;
    let stream: MediaStream | null = null;
    let timer = 0;
    let visionBusy = false;
    bgRef.current = null;
    prevLumaRef.current = null;
    prevHandsRef.current = [];
    prevFaceBoxRef.current = null;
    cachedFaceBoxRef.current = null;
    waveHistRef.current.clear();

    const gridW = 64;
    const gridH = 48;
    const sampleCanvas = document.createElement("canvas");
    sampleCanvas.width = gridW;
    sampleCanvas.height = gridH;
    const sctx = sampleCanvas.getContext("2d", { willReadFrequently: true });

    const visionCanvas = document.createElement("canvas");
    visionCanvas.width = 320;
    visionCanvas.height = 180;
    const vctx = visionCanvas.getContext("2d");

    const FaceDet = (window as unknown as {
      FaceDetector?: new (opts?: object) => {
        detect: (img: HTMLCanvasElement) => Promise<{ boundingBox?: DOMRectReadOnly }[]>;
      };
    }).FaceDetector;
    const BarcodeDet = (window as unknown as {
      BarcodeDetector?: new () => { detect: (img: HTMLCanvasElement) => Promise<{ format?: string; rawValue?: string }[]> };
    }).BarcodeDetector;
    const faceDet = FaceDet ? new FaceDet({ fastMode: true, maxDetectedFaces: 3 }) : null;
    const barcodeDet = BarcodeDet ? new BarcodeDet() : null;

    const constraints: MediaStreamConstraints = {
      video: selectedCam
        ? { deviceId: { ideal: selectedCam }, width: { ideal: 320 }, height: { ideal: 180 } }
        : { width: { ideal: 320 }, height: { ideal: 180 }, facingMode: "user" },
      audio: false,
    };

    navigator.mediaDevices
      .getUserMedia(constraints)
      .then((s) => {
        if (cancelled) {
          s.getTracks().forEach((t) => t.stop());
          return;
        }
        stream = s;
        void refreshDevices();
        const vid = videoRef.current;
        if (vid) {
          vid.srcObject = s;
          void vid.play();
        }
        let ticks = 0;
        timer = window.setInterval(() => {
          const v = videoRef.current;
          if (!v || v.readyState < 2 || !sctx) return;
          sctx.drawImage(v, 0, 0, gridW, gridH);
          const rgba = sctx.getImageData(0, 0, gridW, gridH).data;

          // 1. Camera global movement vs subject motion + 3x3 sector heatmap
          const res = analyzeMotionGrid(
            bgRef.current,
            rgba,
            gridW,
            gridH,
            prefsRef.current.motionSensitivity,
            0.14,
            prevLumaRef.current,
          );
          bgRef.current = res.nextBackground;
          prevLumaRef.current = res.nextFrameLuma;
          setAnalysis(res);

          // 2. Facial expression + eye state + head movement
          const expr = analyzeFacialExpression(
            rgba,
            gridW,
            gridH,
            cachedFaceBoxRef.current,
            prevFaceBoxRef.current,
          );
          prevFaceBoxRef.current = expr.box;
          setFaceExpr(expr);

          // 3. Multi-hand movement, trajectory velocity, & gesture recognition
          const trackedHands = trackHandClusters(
            rgba,
            gridW,
            gridH,
            expr.box,
            prevHandsRef.current,
            waveHistRef.current,
          );
          prevHandsRef.current = trackedHands;
          setHands(trackedHands);

          // 4. Draw live computer-vision overlay HUD
          if (hudRef.current) {
            drawPerceptionHud(hudRef.current, res, expr, trackedHands);
          }

          // 5. Optional periodic native FaceDetector / BarcodeDetector pass
          ticks += 1;
          if (ticks % 4 === 0 && !visionBusy && vctx) {
            visionBusy = true;
            vctx.drawImage(v, 0, 0, 320, 180);
            void (async () => {
              try {
                if (faceDet) {
                  const found = await faceDet.detect(visionCanvas);
                  const bb = found[0]?.boundingBox;
                  cachedFaceBoxRef.current = bb
                    ? { x: bb.x / 320, y: bb.y / 180, w: bb.width / 320, h: bb.height / 180 }
                    : null;
                }
                if (barcodeDet) {
                  const codes = await barcodeDet.detect(visionCanvas);
                  if (!cancelled) setLiveBarcode(codes[0]?.rawValue ?? null);
                }
              } catch {
                /* ignore platform detector restrictions */
              } finally {
                visionBusy = false;
              }
            })();
          }

          // 6. Log meaningful real events (respecting cooldown)
          if (res.cameraMovement !== "steady") {
            pushSensorEvent(
              "camera_move",
              res.motionPercent,
              "frame",
              `Camera movement: ${res.cameraMovement} (shift ${res.globalShift.dx},${res.globalShift.dy})`,
              `Camera ${res.cameraMovement.replace("-", " ")} detected.`,
            );
          } else if (res.triggered) {
            pushSensorEvent(
              "camera",
              res.motionPercent,
              res.zone,
              `Subject motion ${res.motionPercent}% in ${res.zone} (${res.lightCondition} light)`,
              `Motion detected in ${res.zone}.`,
            );
          }

          const activeHand = trackedHands.find((h) => h.waving || h.gesture !== "Hand Present");
          if (activeHand && (activeHand.waving || Math.hypot(activeHand.vx, activeHand.vy) > 0.045)) {
            pushSensorEvent(
              "hand",
              Math.min(100, activeHand.confidence),
              activeHand.side,
              `Hand (${activeHand.side}): ${activeHand.gesture}`,
              activeHand.waving ? "Wave detected." : undefined,
            );
          }

          if (
            expr.detected &&
            (expr.expression === "Happy / Smiling" ||
              expr.expression === "Surprised" ||
              expr.expression === "Speaking / Open")
          ) {
            pushSensorEvent(
              "expression",
              Math.round(Math.max(expr.smileScore, expr.mouthOpenScore) * 100),
              "face",
              `Expression: ${expr.expression} (eyes ${expr.eyes})`,
            );
          }
        }, 160);
      })
      .catch((err) => {
        if (!cancelled) {
          setError(`Camera stream unavailable: ${String(err)}`);
          setMotionLive(false);
        }
      });

    return () => {
      cancelled = true;
      window.clearInterval(timer);
      stream?.getTracks().forEach((t) => t.stop());
      if (videoRef.current) videoRef.current.srcObject = null;
    };
  }, [motionLive, stopped, canCamera, selectedCam, refreshDevices, pushSensorEvent]);

  // Opt-in Physical Device Motion / Accelerometer Listener
  useEffect(() => {
    if (!deviceMotionOn || stopped || typeof window === "undefined") return;
    if (!("DeviceMotionEvent" in window)) {
      setImuSupported(false);
      return;
    }
    const onMove = (ev: DeviceMotionEvent) => {
      const a = ev.acceleration ?? ev.accelerationIncludingGravity;
      if (!a) return;
      const reading = classifyDeviceAcceleration(
        a.x ?? 0,
        a.y ?? 0,
        ev.acceleration ? (a.z ?? 0) : Math.max(0, Math.abs(a.z ?? 0) - 9.81),
      );
      setDeviceReading(reading);
      if (reading.shake) {
        pushSensorEvent(
          "device",
          Math.min(100, reading.acceleration * 5),
          "device",
          `Device shake/pickup detected (${reading.acceleration} m/s²)`,
        );
      }
    };
    window.addEventListener("devicemotion", onMove);
    return () => window.removeEventListener("devicemotion", onMove);
  }, [deviceMotionOn, stopped, pushSensorEvent]);

  const runCameraScan = async () => {
    if (!canCamera || stopped || camBusy) return;
    setError(null);
    setCamBusy(true);
    try {
      if (inDesktop()) {
        try {
          const nativeDet = await ipc.cameraDetect(selectedCam || undefined);
          if (nativeDet) {
            setCamDetect(nativeDet);
            return;
          }
        } catch {
          /* fall through to WebView camera detector */
        }
      }
      const webDet = await detectCameraSnapshotWeb(selectedCam || undefined);
      setCamDetect(webDet);
    } catch (err) {
      setError(String(err));
    } finally {
      setCamBusy(false);
    }
  };

  const runUiRead = async () => {
    if (!canScreen || stopped || uiBusy) return;
    setError(null);
    setUiBusy(true);
    try {
      if (!inDesktop()) {
        const heading = document.title || "Nexonic AI";
        const controls = Array.from(document.querySelectorAll("button, h1, h2, h3, input, select"));
        const lines = controls
          .map((el) => {
            const label =
              el.getAttribute("aria-label") ||
              el.textContent?.trim() ||
              el.getAttribute("placeholder") ||
              "";
            return label ? `${el.tagName.toLowerCase()}: ${label.slice(0, 90)}` : "";
          })
          .filter(Boolean)
          .slice(0, 45);
        setScreenUi({
          app: "Web Preview",
          title: heading,
          elementCount: controls.length,
          elements: [],
          summary: lines.join("\n"),
          truncated: controls.length > 45,
        });
        return;
      }
      const ui = await ipc.seeScreenUi();
      if (ui) setScreenUi(ui);
    } catch (err) {
      setError(String(err));
    } finally {
      setUiBusy(false);
    }
  };

  const readScreenAloud = async () => {
    if (!canScreen || stopped || readingAloud) return;
    setError(null);
    setReadingAloud(true);
    try {
      if (inDesktop()) {
        const seen = await ipc.seeScreen().catch(() => null);
        const txt = seen?.text?.trim() || screenUi?.summary?.trim();
        if (!txt) {
          setError("No readable text was found on screen to speak.");
        } else {
          speakCue(`${seen?.app ? `${seen.app}. ` : ""}${txt}`);
        }
      } else {
        speakCue((document.body.innerText || "Nexonic AI").slice(0, 900));
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setReadingAloud(false);
    }
  };

  const clearEvents = () => {
    setEvents([]);
    if (inDesktop()) void ipc.sensorsClearEvents().catch(() => undefined);
  };

  const toggleMotionLive = () => {
    setError(null);
    if (inDesktop() && !cameraGranted) {
      onEnablePermission("Camera");
      return;
    }
    const next = !motionLive;
    setMotionLive(next);
    void updatePrefs({ cameraMotionEnabled: next });
  };

  const toggleDeviceMotion = async () => {
    setError(null);
    const Dme = (typeof window !== "undefined" ? window.DeviceMotionEvent : undefined) as
      | (typeof DeviceMotionEvent & { requestPermission?: () => Promise<string> })
      | undefined;
    if (Dme && typeof Dme.requestPermission === "function") {
      try {
        const state = await Dme.requestPermission();
        if (state !== "granted") {
          setError("Device motion permission was denied.");
          return;
        }
      } catch {
        setError("Could not request device motion permission.");
        return;
      }
    }
    const next = !deviceMotionOn;
    setDeviceMotionOn(next);
    void updatePrefs({ deviceMotionEnabled: next });
  };

  return (
    <div className="perception-grid">
      <section className="card wide perception-card">
        <div className="card-head">
          <Icon name="camera" size={16} />
          <h3>Camera Movement, Hands &amp; Expression Detection</h3>
          <span className={`tag ${motionLive ? "live" : "off"}`}>
            {motionLive ? `Live · ${analysis?.activity ?? "watching"}` : "Off"}
          </span>
        </div>

        <div className="perception-controls">
          <div className="perception-select-row">
            <label className="small muted" htmlFor="camera-select">Detected cameras ({cameras.length})</label>
            <div className="perception-row">
              <select
                id="camera-select"
                className="field"
                value={selectedCam}
                onChange={(e) => setSelectedCam(e.target.value)}
                aria-label="Select camera"
              >
                {cameras.length === 0 && <option value="">Default system camera</option>}
                {cameras.map((c) => (
                  <option key={c.id} value={c.id}>{c.name} ({c.position})</option>
                ))}
              </select>
              <button type="button" className="secondary" onClick={() => void refreshDevices()}>
                <Icon name="refresh" size={13} />Refresh
              </button>
            </div>
            <small className="muted">Driver: {cameraPlatform} · Live HUD runs locally in memory.</small>
          </div>

          <div className="perception-btn-row">
            <button
              type="button"
              className={motionLive ? "danger-btn" : "primary-btn"}
              disabled={stopped}
              onClick={toggleMotionLive}
            >
              <Icon name={motionLive ? "stop" : "radar"} size={14} />
              {motionLive ? "Stop live vision" : canCamera ? "Start live vision & motion" : "Allow & start live vision"}
            </button>
            <button
              type="button"
              className="secondary"
              disabled={stopped || !canCamera || camBusy}
              onClick={() => void runCameraScan()}
            >
              <Icon name="camera" size={14} />
              {camBusy ? "Scanning…" : "Deep Vision Scan (Face, Hands & QR)"}
            </button>
            <button
              type="button"
              className={`secondary ${deviceMotionOn ? "on" : ""}`}
              disabled={stopped || !imuSupported}
              onClick={() => void toggleDeviceMotion()}
              title={imuSupported ? "Monitor device accelerometer" : "Accelerometer unavailable on this device"}
            >
              <Icon name="activity" size={14} />
              {deviceMotionOn ? `IMU ${deviceReading?.acceleration ?? 0} m/s²` : imuSupported ? "Device IMU" : "IMU N/A"}
            </button>
          </div>
        </div>

        <div className="perception-tuning">
          <label className="small muted">
            Sensitivity
            <select
              className="field"
              aria-label="Motion sensitivity"
              value={prefs.motionSensitivity}
              onChange={(e) => void updatePrefs({ motionSensitivity: e.target.value as MotionSensitivity })}
            >
              <option value="low">Low (large movement)</option>
              <option value="medium">Medium (balanced)</option>
              <option value="high">High (subtle motion)</option>
            </select>
          </label>
          <label className="small muted">
            Event cooldown
            <select
              className="field"
              aria-label="Motion cooldown"
              value={prefs.motionCooldownSecs}
              onChange={(e) => void updatePrefs({ motionCooldownSecs: Number(e.target.value) })}
            >
              <option value={5}>5 seconds</option>
              <option value={10}>10 seconds</option>
              <option value={30}>30 seconds</option>
            </select>
          </label>
          <label className="picture-choice">
            <input
              type="checkbox"
              checked={announceMotion}
              onChange={(e) => setAnnounceMotion(e.target.checked)}
            />
            Speak motion &amp; gesture alerts
          </label>
        </div>

        {motionLive && (
          <div className="perception-live">
            <div className="perception-stage">
              <video ref={videoRef} playsInline muted className="perception-video" />
              <canvas ref={hudRef} width={320} height={180} className="perception-hud" />
            </div>
            <div className="perception-metrics">
              <div className="metric-bar-head">
                <b>Optical &amp; camera movement</b>
                <span className="mono">{analysis?.motionPercent ?? 0}% · cam: {analysis?.cameraMovement ?? "steady"}</span>
              </div>
              <div className="meter">
                <i style={{ width: `${Math.min(100, (analysis?.motionPercent ?? 0) * 4)}%` }} />
              </div>
              <dl className="facts perception-facts">
                <dt>Camera Motion</dt><dd>{analysis?.cameraMovement ?? "steady"} ({analysis?.zone ?? "idle"})</dd>
                <dt>Facial Expression</dt><dd>{faceExpr?.detected ? `${faceExpr.expression} · eyes ${faceExpr.eyes}` : "No face detected"}</dd>
                <dt>Head Motion</dt><dd>{faceExpr?.headMovement ?? "Steady"} (smile {faceExpr?.smileScore ?? 0})</dd>
                <dt>Hands &amp; Gestures</dt><dd>{hands.length ? hands.map((h) => `${h.side}: ${h.gesture}`).join(" · ") : "None detected"}</dd>
                <dt>Light &amp; QR</dt><dd>{analysis?.lightCondition ?? "balanced"} ({analysis?.avgLuma ?? 0}/255){liveBarcode ? ` · QR: ${liveBarcode}` : ""}</dd>
              </dl>
              {analysis?.sectorActivity && (
                <div className="perception-sectors" aria-label="3x3 spatial motion heatmap">
                  {analysis.sectorActivity.map((pct, i) => (
                    <span key={i} className={`sector-cell ${pct >= 5 ? "hot" : ""}`} title={`Sector ${i + 1}: ${pct}%`}>
                      {Math.round(pct)}%
                    </span>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}

        {camDetect && (
          <div className="perception-scan-result">
            {camDetect.preview && (
              <img src={camDetect.preview} alt="Deep camera vision frame" className="perception-thumb" />
            )}
            <div className="perception-scan-meta">
              <div className="perception-badges">
                <span className="tag live">Faces: {camDetect.faces}</span>
                {camDetect.expression && <span className="tag live">Expression: {camDetect.expression}</span>}
                {camDetect.eyes && camDetect.eyes !== "unknown" && <span className="tag off">Eyes: {camDetect.eyes}</span>}
                {camDetect.headPose && (
                  <span className="tag off">
                    Pose: yaw {camDetect.headPose.yaw}° · pitch {camDetect.headPose.pitch}°
                  </span>
                )}
                <span className="tag live">Hands: {camDetect.hands?.length ?? 0}</span>
                <span className="tag live">Barcodes: {camDetect.barcodes.length}</span>
                <span className="tag off">Luma: {camDetect.luma}/255</span>
              </div>
              {camDetect.hands && camDetect.hands.length > 0 && (
                <p className="small">
                  <b>Hand detections:</b>{" "}
                  {camDetect.hands.map((h) => `${h.side} ${h.gesture} (${h.fingers}f, ${h.confidence}%)`).join(" · ")}
                </p>
              )}
              {camDetect.barcodes.length > 0 && (
                <p className="small"><b>Decoded codes:</b> {camDetect.barcodes.map((b) => `${b.symbology}: ${b.payload}`).join(" · ")}</p>
              )}
              {camDetect.text && <pre className="trace-box">{camDetect.text}</pre>}
            </div>
          </div>
        )}

        {error && <p className="chat-error" role="alert">{error}</p>}
      </section>

      <section className="card wide perception-card">
        <div className="card-head">
          <Icon name="screen" size={16} />
          <h3>Screen Reading &amp; Accessibility UI Tree</h3>
          <span className={`tag ${canScreen ? "live" : "off"}`}>
            {canScreen ? (inDesktop() ? "Ready" : "Web DOM Ready") : "Screen off"}
          </span>
        </div>
        <p className="muted small">
          Reads your active window via native OCR, structured Accessibility / UI Automation elements, or reads the screen aloud with {ai()}&rsquo;s voice.
        </p>
        <div className="perception-btn-row">
          <button type="button" className="secondary" disabled={!inDesktop() || !screenGranted || stopped} onClick={onLookScreen}>
            <Icon name="crosshair" size={14} />Capture &amp; OCR window
          </button>
          <button type="button" className="secondary" disabled={!canScreen || stopped || uiBusy} onClick={() => void runUiRead()}>
            <Icon name="layers" size={14} />{uiBusy ? "Reading UI…" : "Read UI elements"}
          </button>
          <button type="button" className="primary-btn" disabled={!canScreen || stopped || readingAloud} onClick={() => void readScreenAloud()}>
            <Icon name="wave" size={14} />{readingAloud ? "Reading…" : "Read screen aloud"}
          </button>
        </div>

        {screenUi && (
          <div className="perception-ui-dump">
            <div className="perception-badges">
              <span className="tag live">{screenUi.app}</span>
              {screenUi.title && <span className="tag off">{screenUi.title}</span>}
              <span className="tag off">{screenUi.elementCount} UI nodes</span>
            </div>
            {screenUi.summary && <pre className="trace-box">{screenUi.summary.slice(0, 2200)}</pre>}
          </div>
        )}
      </section>

      <section className="card wide perception-card">
        <div className="card-head">
          <Icon name="activity" size={16} />
          <h3>Recent Motion, Hand &amp; Expression Events</h3>
          <span className={`tag ${events.length > 0 ? "live" : "off"}`}>{events.length}</span>
          {events.length > 0 && (
            <button type="button" className="link" style={{ marginLeft: "auto" }} onClick={clearEvents}>
              Clear
            </button>
          )}
        </div>
        {events.length === 0 ? (
          <p className="muted small">No motion or gesture events recorded yet. Camera movement, hand waves/gestures, facial expressions, and IMU shocks appear here.</p>
        ) : (
          <ul className="list">
            {[...events].reverse().slice(0, 12).map((ev) => (
              <li key={ev.id} className="trace-item">
                <div className="trace-top">
                  <span className="tag live">{ev.source}</span>
                  <b>{ev.summary}</b>
                  <small>{new Date(ev.at * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</small>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
