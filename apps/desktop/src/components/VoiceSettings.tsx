import { useEffect, useMemo, useState } from "react";
import { Icon } from "./Icon";
import { canSpeak, engineVoiceFor, resolveVoice, voiceQuality, type Agent, type VoiceEngine, type VoicePrefs } from "../lib/voice";
import { pickLocale } from "../lib/listen";
import { ipc, type ListenStatus, type VoiceOption, type VoiceStatus } from "../lib/ipc";

const ENGINES: { id: VoiceEngine; title: string; note: string }[] = [
  { id: "kokoro", title: "Natural voices on this Mac", note: "Human-sounding neural voices (Kokoro) that run on your Mac. Nothing is sent anywhere." },
  { id: "elevenlabs", title: "ElevenLabs · your key", note: "The most lifelike voices, including your own voice library. Replies' text goes to ElevenLabs." },
  { id: "openai", title: "OpenAI · your key", note: "Natural, expressive voices (gpt-4o-mini-tts). Replies' text goes to OpenAI." },
  { id: "system", title: "Mac voices", note: "The voices built into macOS." },
];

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
  status,
  onStatus,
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
  onPreview: (agent: Agent, engine: VoiceEngine, voice: SpeechSynthesisVoice | string | null) => void;
  status: VoiceStatus | null;
  onStatus: (s: VoiceStatus) => void;
  onClose: () => void;
}) {
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [elevenVoices, setElevenVoices] = useState<VoiceOption[]>([]);
  useEffect(() => {
    if (prefs.engine !== "elevenlabs" || !status?.elevenlabs.available) return;
    void ipc.voiceElevenlabsVoices().then((v) => {
      if (!v) return;
      setElevenVoices(v);
      // Voices designed for them ("Sharee (Nexonic AI)", "Nexa (Nexonic AI)") are picked automatically.
      const chosen = { ...prefs.engineVoice.elevenlabs };
      let changed = false;
      for (const agent of ["Sharee", "Nexa"] as const) {
        if (chosen[agent]) continue;
        const own = v.find((o) => o.label.toLowerCase().startsWith(agent.toLowerCase()));
        if (own) { chosen[agent] = own.id; changed = true; }
      }
      if (changed) set({ engineVoice: { ...prefs.engineVoice, elevenlabs: chosen } });
    }).catch((e) => setError(String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prefs.engine, status?.elevenlabs.available]);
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
        <label className="brain-card fallback">
          <input type="checkbox" checked={prefs.speak} onChange={(e) => set({ speak: e.target.checked })} />
          <div>
            <b>Read replies aloud</b>
            <small>Sentence by sentence as the reply is written.</small>
          </div>
        </label>
        <div className="engine-list" role="radiogroup" aria-label="Voices">
          {ENGINES.map(({ id, title, note }) => {
            const st = id === "system" ? null : status?.[id];
            const off = id !== "system" && !!status && !st?.available;
            return (
              <label key={id} className={`brain-card ${prefs.engine === id ? "on" : ""}`}>
                <input type="radio" name="voice-engine" checked={prefs.engine === id} onChange={() => set({ engine: id })} />
                <div>
                  <b>{title}{id === "kokoro" && <span className="free-tag">Free · offline</span>}{(id === "elevenlabs" || id === "openai") && st?.available && <span className="key-tag">Key saved</span>}</b>
                  <small>{note}</small>
                  {id === "kokoro" && off && <small className="warn">{st?.reason} Until then the Mac's voices speak.</small>}
                  {(id === "elevenlabs" || id === "openai") && prefs.engine === id && (
                    <div className="brain-row">
                      <input type="password" autoComplete="off" spellCheck={false} aria-label={`${title} API key`}
                        placeholder={st?.available ? "Replace key…" : id === "openai" ? "Paste OpenAI key (or add it in Intelligence)" : "Paste ElevenLabs key"}
                        value={keys[id] ?? ""} onChange={(e) => setKeys((k) => ({ ...k, [id]: e.target.value }))} />
                      <button className="secondary" disabled={!(keys[id] ?? "").trim()}
                        onClick={() => { const k = keys[id] ?? ""; setKeys((x) => ({ ...x, [id]: "" })); void ipc.voiceSaveKey(id, k).then((s) => s && onStatus(s)).catch((e) => setError(String(e))); }}>Save</button>
                      {id === "elevenlabs" && st?.available && <button className="ghost" onClick={() => void ipc.voiceClearKey("elevenlabs").then((s) => s && onStatus(s))}>Remove</button>}
                    </div>
                  )}
                  {(id === "elevenlabs" || id === "openai") && prefs.engine === id && !st?.available && <small className="warn">Until a key is saved, the {status?.kokoro.available ? "natural voices on this Mac" : "Mac's voices"} speak.</small>}
                </div>
              </label>
            );
          })}
        </div>
        {error && <p className="chat-error" role="alert">{error}</p>}
        {(["Sharee", "Nexa"] as Agent[]).map((agent) => {
          if (prefs.engine === "system") {
            const current = resolveVoice(agent, prefs, voices, lang);
            return (
              <div key={agent} className={`voice-row ${agent.toLowerCase()}`}>
                <b>{agent}</b>
                <select aria-label={`${agent}'s voice`} value={prefs.voice[agent] ?? ""}
                  onChange={(e) => set({ voice: { ...prefs.voice, [agent]: e.target.value || undefined } })}>
                  <option value="">Automatic{current ? ` · ${current.name}` : ""}</option>
                  {groups.map(([l, vs]) => (
                    <optgroup key={l} label={l}>
                      {vs.map((v) => <option key={v.voiceURI} value={v.voiceURI}>{v.name}</option>)}
                    </optgroup>
                  ))}
                </select>
                <button className="secondary" onClick={() => onPreview(agent, "system", current)} disabled={!current || !canSpeak()}>
                  <Icon name="play" size={12} />Listen
                </button>
              </div>
            );
          }
          const engine = prefs.engine;
          const list = engine === "elevenlabs" ? elevenVoices : (status?.[engine].voices ?? []);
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
              <button className="secondary" onClick={() => onPreview(agent, engine, value)} disabled={!ready || !value}>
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
        <small className="muted">
          {prefs.engine === "kokoro"
            ? "Natural voices run on this Mac and read English; Urdu and Hindi sentences use a Mac voice for that language if one is installed."
            : prefs.engine === "system"
              ? "The voices built into macOS. Premium or Enhanced voices (System Settings → Accessibility → Spoken Content → Manage Voices) sound best."
              : `Only the text of each reply is sent to ${prefs.engine === "openai" ? "OpenAI" : "ElevenLabs"}, which charges for it on your account. The key stays in your Keychain.`}
        </small>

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
