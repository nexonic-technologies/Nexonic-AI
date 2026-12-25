import { useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { engineVoiceFor, type Agent, type VoiceEngine, type VoicePrefs } from "../lib/voice";
import { pickLocale } from "../lib/listen";
import { ipc, type ListenStatus, type LocalVoiceProgress, type VoiceOption, type VoiceStatus } from "../lib/ipc";
import { ai } from "../lib/assistant";
import { trapDialogTabKey, useDialogFocusTrap } from "../lib/a11y";

const LOCAL_FALLBACK_VOICES: VoiceOption[] = [
  { id: "M4", label: "Default · young, calm & gentle (M4)" },
  { id: "M3", label: "Warm & poised (M3)" },
  { id: "M1", label: "Clear & balanced (M1)" },
  { id: "M5", label: "Relaxed & soft (M5)" },
  { id: "M2", label: "Steady baritone (M2)" },
  { id: "F1", label: "Soft & gentle (F1)" },
  { id: "F3", label: "Warm & graceful (F3)" },
  { id: "F4", label: "Bright & warm (F4)" },
  { id: "F2", label: "Light & calm (F2)" },
  { id: "F5", label: "Poised & gentle (F5)" },
];

const ENGINES: { id: VoiceEngine; title: string; note: string }[] = [
  {
    id: "local",
    title: "On-device human voice · Offline (Windows & Mac)",
    note: "Young, soft, natural voices in English and Urdu running locally on your CPU (~404 MB one-time pack, ~560 MB RAM, no API key required).",
  },
  { id: "elevenlabs", title: "ElevenLabs · your key", note: "Young, lifelike voices in English and Urdu (Eleven v4 Turbo), including the ones in your voice library. Replies' text goes to ElevenLabs." },
  { id: "openai", title: "OpenAI · your key", note: "Natural, expressive voices (gpt-4o-mini-tts). Replies' text goes to OpenAI." },
];

const PERMISSION: Record<string, string> = {
  authorized: "allowed",
  denied: "denied in System Settings",
  restricted: "restricted on this device",
  notDetermined: "macOS asks the first time you talk",
};

/** Voice: how Nexo sounds, and how it hears you. */
export function VoiceSettings({
  prefs,
  onPrefs,
  listen,
  onRefreshListen,
  micGranted,
  onPreview,
  status,
  onStatus,
  onClose,
  embedded = false,
}: {
  prefs: VoicePrefs;
  onPrefs: (p: VoicePrefs) => void;
  listen: ListenStatus | null;
  onRefreshListen: () => void;
  micGranted: boolean;
  onPreview: (agent: Agent, engine: VoiceEngine, voice: string) => void;
  status: VoiceStatus | null;
  onStatus: (s: VoiceStatus) => void;
  onClose: () => void;
  embedded?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocusTrap(!embedded, dialogRef);
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [elevenVoices, setElevenVoices] = useState<VoiceOption[]>([]);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState<LocalVoiceProgress | null>(null);
  useEffect(() => {
    if (prefs.engine !== "elevenlabs" || !status?.elevenlabs.available) return;
    void ipc.voiceElevenlabsVoices().then((v) => {
      if (!v) return;
      setElevenVoices(v);
      const chosen = { ...prefs.engineVoice.elevenlabs };
      if (!chosen.Nexo) {
        const own = v.find((o) => o.label.toLowerCase().startsWith("nexo")) ?? v[0];
        if (own) {
          chosen.Nexo = own.id;
          set({ engineVoice: { ...prefs.engineVoice, elevenlabs: chosen } });
        }
      }
    }).catch((e) => setError(String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prefs.engine, status?.elevenlabs.available]);
  useEffect(() => { onRefreshListen(); }, [onRefreshListen]);
  const set = (p: Partial<VoicePrefs>) => onPrefs({ ...prefs, ...p });
  const locale = pickLocale(listen, prefs.listenLocale);
  const onDevice = (listen?.locales ?? []).filter((l) => l.onDevice);
  const elsewhere = (listen?.locales ?? []).filter((l) => !l.onDevice);

  const body = (
    <>
      {!embedded && (
        <header>
          <Icon name="wave" size={22} />
          <div>
            <h3>Voice</h3>
            <small>How {ai()} sounds, and how it hears you</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>
      )}

        <h4 className="intel-h">Speaking</h4>
        <label className="brain-card fallback">
          <input type="checkbox" checked={prefs.speak} onChange={(e) => set({ speak: e.target.checked })} />
          <div>
            <b>Read replies aloud</b>
            <small>Sentence by sentence as the reply is written.</small>
          </div>
        </label>
        <div className="engine-list" role="radiogroup" aria-label="Voices">
          {ENGINES.map(({ id, title, note }) => {
            const st = status?.[id];
            const isLocal = id === "local";
            const localPct = progress && progress.totalBytes > 0
              ? Math.min(100, Math.round((progress.doneBytes / progress.totalBytes) * 100))
              : 0;
            return (
              <div key={id} className={`brain-card ${prefs.engine === id ? "on" : ""}`}>
                <input type="radio" name="voice-engine" checked={prefs.engine === id} onChange={() => set({ engine: id })} />
                <div>
                  <b>
                    {title}
                    {st?.available && <span className="key-tag">{isLocal ? "Ready offline" : "Key saved"}</span>}
                  </b>
                  <small>{note}</small>
                  {isLocal && prefs.engine === "local" && (
                    <div className="brain-row">
                      {!st?.available ? (
                        <button
                          type="button"
                          className="secondary"
                          disabled={downloading}
                          onClick={() => {
                            setError(null);
                            setDownloading(true);
                            void ipc.voiceSetupLocal((p) => setProgress(p))
                              .then((s) => { if (s) onStatus(s); })
                              .catch((e) => setError(String(e)))
                              .finally(() => { setDownloading(false); setProgress(null); });
                          }}
                        >
                          {downloading ? `Downloading… ${localPct}%` : "Download Offline Voice (~404 MB)"}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="ghost"
                          onClick={() => {
                            setError(null);
                            void ipc.voiceRemoveLocal()
                              .then((s) => { if (s) onStatus(s); })
                              .catch((e) => setError(String(e)));
                          }}
                        >
                          Remove pack
                        </button>
                      )}
                    </div>
                  )}
                  {!isLocal && prefs.engine === id && (
                    <div className="brain-row">
                      <input type="password" autoComplete="off" spellCheck={false} aria-label={`${title} API key`}
                        placeholder={st?.available ? "Replace key…" : id === "openai" ? "Paste OpenAI key (or add it in Intelligence)" : "Paste ElevenLabs key"}
                        value={keys[id] ?? ""} onChange={(e) => setKeys((k) => ({ ...k, [id]: e.target.value }))} />
                      <button type="button" className="secondary" disabled={!(keys[id] ?? "").trim()}
                        onClick={() => { const k = keys[id] ?? ""; setKeys((x) => ({ ...x, [id]: "" })); void ipc.voiceSaveKey(id, k).then((s) => s && onStatus(s)).catch((e) => setError(String(e))); }}>Save</button>
                      {id === "elevenlabs" && st?.available && <button type="button" className="ghost" onClick={() => void ipc.voiceClearKey("elevenlabs").then((s) => s && onStatus(s)).catch((e) => setError(String(e)))}>Remove</button>}
                    </div>
                  )}
                  {prefs.engine === id && !st?.available && !downloading && (
                    <small className="warn">
                      {isLocal
                        ? `Download the compact voice pack once (~404 MB) to hear ${ai()} offline.`
                        : `Until a key is saved, ${ai()} answers in text only.`}
                    </small>
                  )}
                </div>
              </div>
            );
          })}
        </div>
        {error && <p className="chat-error" role="alert">{error}</p>}
        {(["Nexo"] as Agent[]).map((agent) => {
          const engine = prefs.engine;
          const list =
            engine === "elevenlabs"
              ? elevenVoices
              : engine === "local"
                ? (status?.local.voices?.length ? status.local.voices : LOCAL_FALLBACK_VOICES)
                : (status?.[engine].voices ?? []);
          const value = engineVoiceFor(prefs, engine, agent);
          const ready = !!status?.[engine].available;
          return (
            <div key={agent} className={`voice-row ${agent.toLowerCase()}`}>
              <b>{agent}</b>
              <select aria-label={`${agent}'s voice`} value={value}
                onChange={(e) => set({ engineVoice: { ...prefs.engineVoice, [engine]: { ...prefs.engineVoice[engine], [agent]: e.target.value } } })}>
                {engine === "elevenlabs" && !value && <option value="">Choose a voice from your ElevenLabs library</option>}
                {list.map((v) => <option key={v.id} value={v.id}>{v.label}</option>)}
                {value && !list.some((v) => v.id === value) && <option value={value}>{value}</option>}
              </select>
              <button type="button" className="secondary" onClick={() => onPreview(agent, engine, value)} disabled={!ready || !value}>
                <Icon name="play" size={12} />Listen
              </button>
            </div>
          );
        })}
        <div className="voice-row">
          <b>Speed</b>
          <input type="range" min={0.8} max={1.2} step={0.05} value={prefs.rate} aria-label="Speaking speed"
            onChange={(e) => set({ rate: Number(e.target.value) })} />
          <small>{prefs.rate.toFixed(2)}×</small>
        </div>
        <small className="muted">
          {prefs.engine === "local"
            ? "Everything runs offline on your CPU across Windows and macOS (~560 MB peak RAM). Zero reply text leaves your device."
            : `Only the text of each reply is sent to ${prefs.engine === "openai" ? "OpenAI" : "ElevenLabs"}, which charges for it on your account. The key stays in your OS credential vault. Without internet, a key or credits, ${ai()} answers in text only.`}
        </small>

        <h4 className="intel-h">Listening</h4>
        {!listen ? (
          <p className="muted">Checking on-device speech recognition…</p>
        ) : !listen.available ? (
          <p className="muted">{listen.reason}</p>
        ) : (
          <>
            <div className="voice-row wide">
              <b>Language</b>
              <select aria-label="Listening language" value={prefs.listenLocale ?? ""}
                onChange={(e) => set({ listenLocale: e.target.value || null })}>
                <option value="">Automatic{locale ? ` · ${onDevice.find((l) => l.id === locale)?.name ?? locale}` : ""}</option>
                {onDevice.map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
                {elsewhere.length > 0 && (
                  <optgroup label="Needs Apple's servers (not used)">
                    {elsewhere.map((l) => <option key={l.id} value={l.id} disabled>{l.name}</option>)}
                  </optgroup>
                )}
              </select>
            </div>
            <label className="brain-card fallback">
              <input type="checkbox" checked={prefs.autoSend} onChange={(e) => set({ autoSend: e.target.checked })} />
              <div>
                <b>Send when I stop talking</b>
                <small>Off: what you said waits in the message box until you press Enter.</small>
              </div>
            </label>
            <dl className="about-meta voice-meta">
              <dt>Microphone in Nexonic AI</dt><dd>{micGranted ? "on" : "off · turn it on in Awareness & System"}</dd>
              <dt>OS microphone</dt><dd>{PERMISSION[listen.microphone] ?? listen.microphone}</dd>
              <dt>OS speech recognition</dt><dd>{PERMISSION[listen.speech] ?? (listen.speech === "windows" ? "Windows" : listen.speech)}</dd>
              <dt>Languages</dt><dd>{onDevice.length ? onDevice.length : "none yet · enable system dictation to download one"}</dd>
            </dl>
            <small className="muted">
              {listen.note ?? "Speech is recognised on this device only; audio is never saved or sent. Cloud-only dictation languages are not used."}
            </small>
          </>
        )}
        <p className="muted intel-foot">While {ai()} speaks, the orb and stage waveform pulse in real time with each word.</p>
    </>
  );

  if (embedded) {
    return (
      <section className="about-dialog intel-dialog voice-dialog" aria-label="Voice">
        {body}
      </section>
    );
  }

  return (
    <div className="scrim" onClick={onClose}>
      <div
        ref={dialogRef}
        className="about-dialog intel-dialog voice-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Voice"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { trapDialogTabKey(e.nativeEvent, e.currentTarget); if (e.key === "Escape") onClose(); }}
      >
        {body}
      </div>
    </div>
  );
}
