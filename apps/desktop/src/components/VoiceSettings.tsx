import { useEffect, useMemo } from "react";
import { Icon } from "./Icon";
import { canSpeak, resolveVoice, voiceQuality, type Agent, type VoicePrefs } from "../lib/voice";
import { pickLocale } from "../lib/listen";
import type { ListenStatus } from "../lib/ipc";

const PERMISSION: Record<string, string> = {
  authorized: "allowed",
  denied: "denied in System Settings",
  restricted: "restricted on this Mac",
  notDetermined: "macOS asks the first time you talk",
};

/** Voice: how Sharee and Nexa sound, and how they hear you. */
export function VoiceSettings({
  prefs,
  onPrefs,
  voices,
  lang,
  listen,
  onRefreshListen,
  micGranted,
  banter,
  banterLocked,
  onBanter,
  onPreview,
  onClose,
}: {
  prefs: VoicePrefs;
  onPrefs: (p: VoicePrefs) => void;
  voices: SpeechSynthesisVoice[];
  lang: string;
  listen: ListenStatus | null;
  onRefreshListen: () => void;
  micGranted: boolean;
  /** Agent-to-agent talk is granted: Sharee may react to Nexa once per message. */
  banter: boolean;
  banterLocked: boolean;
  onBanter: (on: boolean) => void;
  onPreview: (agent: Agent, voice: SpeechSynthesisVoice | null) => void;
  onClose: () => void;
}) {
  useEffect(() => { onRefreshListen(); }, [onRefreshListen]);
  const sorted = useMemo(
    () => [...voices].sort((a, b) => a.lang.localeCompare(b.lang) || voiceQuality(b) - voiceQuality(a) || a.name.localeCompare(b.name)),
    [voices],
  );
  const groups = useMemo(() => {
    const g = new Map<string, SpeechSynthesisVoice[]>();
    for (const v of sorted) g.set(v.lang, [...(g.get(v.lang) ?? []), v]);
    return [...g.entries()];
  }, [sorted]);
  const set = (p: Partial<VoicePrefs>) => onPrefs({ ...prefs, ...p });
  const locale = pickLocale(listen, prefs.listenLocale);
  const onDevice = (listen?.locales ?? []).filter((l) => l.onDevice);
  const elsewhere = (listen?.locales ?? []).filter((l) => !l.onDevice);

  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog voice-dialog" role="dialog" aria-label="Voice" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="wave" size={22} />
          <div>
            <h3>Voice</h3>
            <small>How Sharee and Nexa sound, and how they hear you</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>

        <h4 className="intel-h">Speaking</h4>
        {!canSpeak() ? (
          <p className="muted">Speech is not available in this view. It works in the desktop app.</p>
        ) : (
          <>
            <label className="brain-card fallback">
              <input type="checkbox" checked={prefs.speak} onChange={(e) => set({ speak: e.target.checked })} />
              <div>
                <b>Read replies aloud</b>
                <small>Spoken on this Mac with its own voices, sentence by sentence as the reply is written. Nothing is sent anywhere.</small>
              </div>
            </label>
            {(["Sharee", "Nexa"] as Agent[]).map((agent) => {
              const current = resolveVoice(agent, prefs, voices, lang);
              return (
                <div key={agent} className={`voice-row ${agent.toLowerCase()}`}>
                  <b>{agent}</b>
                  <select
                    aria-label={`${agent}'s voice`}
                    value={prefs.voice[agent] ?? ""}
                    onChange={(e) => set({ voice: { ...prefs.voice, [agent]: e.target.value || undefined } })}
                  >
                    <option value="">Automatic{current ? ` · ${current.name}` : ""}</option>
                    {groups.map(([l, vs]) => (
                      <optgroup key={l} label={l}>
                        {vs.map((v) => <option key={v.voiceURI} value={v.voiceURI}>{v.name}</option>)}
                      </optgroup>
                    ))}
                  </select>
                  <button className="secondary" onClick={() => onPreview(agent, current)} disabled={!current}>
                    <Icon name="play" size={12} />Listen
                  </button>
                </div>
              );
            })}
            <div className="voice-row">
              <b>Speed</b>
              <input type="range" min={0.8} max={1.3} step={0.05} value={prefs.rate} aria-label="Speaking speed"
                onChange={(e) => set({ rate: Number(e.target.value) })} />
              <small>{prefs.rate.toFixed(2)}×</small>
            </div>
            {voices.length === 0 && <p className="muted">No voices found yet. macOS loads them a moment after the app starts.</p>}
            <small className="muted">
              For the most natural sound, download a Premium or Enhanced voice in System Settings → Accessibility → Spoken Content →
              System voice → Manage Voices. Urdu and Hindi are read only if a voice for that language is installed.
            </small>
          </>
        )}

        <h4 className="intel-h">Conversation</h4>
        <label className="brain-card fallback">
          <input type="checkbox" checked={banter} disabled={banterLocked} onChange={(e) => onBanter(e.target.checked)} />
          <div>
            <b>Let Sharee and Nexa answer each other</b>
            <small>When you talk to both, Sharee may add one short reaction to Nexa's answer. This is the Agent-to-agent talk permission; the emergency stop turns it off.</small>
          </div>
        </label>

        <h4 className="intel-h">Listening</h4>
        {!listen ? (
          <p className="muted">Checking speech recognition on this Mac…</p>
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
              <dt>macOS microphone</dt><dd>{PERMISSION[listen.microphone] ?? listen.microphone}</dd>
              <dt>macOS speech recognition</dt><dd>{PERMISSION[listen.speech] ?? listen.speech}</dd>
              <dt>Languages on this Mac</dt><dd>{onDevice.length ? onDevice.length : "none yet · turn on Dictation once to download one"}</dd>
            </dl>
            <small className="muted">
              Speech is recognised on this Mac only; audio is never saved or sent. Languages that macOS can only recognise
              on Apple's servers are not used.
            </small>
          </>
        )}
        <p className="muted intel-foot">Lip sync on the video faces comes with the real-time presence engine; while they talk, the waveform follows their words.</p>
      </div>
    </div>
  );
}
