import { useRef, useState } from "react";
import { Icon } from "./Icon";
import { inDesktop, ipc, type AvatarKind, type AvatarStatus } from "../lib/ipc";
import type { AgentKey } from "../lib/avatars";

const NAMES: Record<AgentKey, string> = { sharee: "Sharee", nexa: "Nexa" };
const PARTNER: Record<AgentKey, string> = { sharee: "to their left", nexa: "to their right" };

const KINDS: { kind: AvatarKind; title: string; what: string }[] = [
  { kind: "idle", title: "Resting", what: "Plays all the time: breathing, blinks, a faint smile." },
  { kind: "chat", title: "Turning to each other", what: "Plays now and then when you are not talking to them. Needs one for both." },
  { kind: "talk", title: "Talking", what: "Loops while they speak a reply aloud (not lip-synced to the words yet)." },
];

/** Google Flow prompt per clip. The character description goes where the brackets are. */
function prompt(kind: AvatarKind, agent: AgentKey): string {
  const base = "Front-facing portrait video of [describe the character], head and shoulders in frame, plain dark background, soft studio light on the face, no hands, no text, no sound.";
  if (kind === "idle") return `${base} Looking straight at the camera, calm and natural: slow breathing, a few natural blinks, a faint smile, tiny head movements. The last frame matches the first frame.`;
  if (kind === "chat") return `${base} Starts looking at the camera, then turns the head ${PARTNER[agent]} as if talking warmly to a colleague beside them, smiles, and turns back to look at the camera. The last frame matches the first frame.`;
  return `${base} Looking at the camera and talking naturally and calmly, with natural mouth movement and small nods, as if explaining something. The last frame matches the first frame.`;
}

/** Settings → Avatars: replace Sharee's or Nexa's videos with your own clips. */
export function AvatarsModal({
  status,
  onChanged,
  onClose,
}: {
  status: AvatarStatus | null;
  onChanged: () => void;
  onClose: () => void;
}) {
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState(0);
  const [message, setMessage] = useState<Record<string, { text: string; error?: boolean }>>({});
  const [copied, setCopied] = useState<string | null>(null);
  const [guide, setGuide] = useState<{ agent: AgentKey; kind: AvatarKind }>({ agent: "sharee", kind: "idle" });
  const pick = useRef<Record<string, HTMLInputElement | null>>({});

  const say = (key: string, text: string, error = false) => setMessage((m) => ({ ...m, [key]: { text, error } }));

  const upload = async (agent: AgentKey, kind: AvatarKind, file: File) => {
    const key = `${agent}-${kind}`;
    setBusy(key);
    setProgress(0);
    say(key, "Sending the video to this Mac's app data…");
    try {
      await ipc.avatarUpload(agent, file);
      say(key, "Checking the clip and cutting out the character on this Mac…");
      const meta = await ipc.avatarPrepare(agent, kind, (e) => {
        if (e.type === "progress") setProgress(e.value);
      });
      if (meta) {
        say(key, meta.warnings.length ? `Ready, with a note: ${meta.warnings.join(" ")}` : "Ready. It now plays on the stage.");
        onChanged();
      }
    } catch (err) {
      say(key, String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const remove = async (agent: AgentKey, kind?: AvatarKind) => {
    await ipc.avatarRestore(agent, kind);
    say(kind ? `${agent}-${kind}` : `${agent}-idle`, kind ? "Removed." : "Back to the original videos.");
    onChanged();
  };

  const available = !!status?.available;
  const text = prompt(guide.kind, guide.agent);
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog avatars-dialog" role="dialog" aria-label="Avatars" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="user" size={22} />
          <div>
            <h3>Avatars</h3>
            <small>Use your own videos for Sharee or Nexa</small>
          </div>
          <button className="ghost" onClick={onClose} aria-label="Close"><Icon name="x" /></button>
        </header>

        {!inDesktop() ? (
          <p className="muted">Avatars can be changed in the desktop app.</p>
        ) : !available ? (
          <p className="muted">Custom avatars are not included in this build (development build). Release builds ship them inside the app.</p>
        ) : null}

        <label className="brain-card fallback">
          <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
          <div>
            <b>This is my own likeness, or I have the rights to use it</b>
            <small>Use only a face you made, own, or have permission to use. The videos stay on this Mac.</small>
          </div>
        </label>

        {(["sharee", "nexa"] as AgentKey[]).map((agent) => {
          const clips = status?.[agent];
          const any = !!(clips?.idle || clips?.chat || clips?.talk);
          return (
            <section key={agent} className={`avatar-card ${agent}`}>
              <header>
                <b>{NAMES[agent]}</b>
                {any && <button className="ghost" disabled={busy !== null} onClick={() => void remove(agent)}>Restore all originals</button>}
              </header>
              {KINDS.map(({ kind, title, what }) => {
                const key = `${agent}-${kind}`;
                const meta = clips?.[kind] ?? null;
                const msg = message[key];
                const original = kind === "idle" ? "Original video" : kind === "chat" ? (clips?.idle ? "None (your resting clip is a different face)" : "Original video") : "None yet";
                return (
                  <div key={kind} className="avatar-row">
                    <div className="avatar-who">
                      <b>{title}</b>
                      <small>{meta ? `Your clip · ${meta.seconds.toFixed(1)} s · ${new Date(meta.createdAt * 1000).toLocaleDateString()}` : original} — {what}</small>
                    </div>
                    <input ref={(el) => { pick.current[key] = el; }} type="file" accept="video/mp4,video/quicktime,.mp4,.mov,.m4v" hidden
                      onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void upload(agent, kind, f); }} />
                    <button className="secondary" disabled={!available || !consent || busy !== null}
                      title={consent ? undefined : "Tick the rights box first"} onClick={() => pick.current[key]?.click()}>
                      <Icon name="plus" size={12} />{meta ? "Replace…" : "Choose…"}
                    </button>
                    {meta ? <button className="ghost" disabled={busy !== null} onClick={() => void remove(agent, kind)}>Remove</button> : <span />}
                    {busy === key && (
                      <div className="avatar-progress" role="progressbar" aria-valuenow={Math.round(progress * 100)} aria-valuemin={0} aria-valuemax={100}>
                        <i style={{ width: `${Math.max(4, progress * 100)}%` }} />
                      </div>
                    )}
                    {msg && <p className={msg.error ? "chat-error avatar-msg" : "avatar-msg"} role="status">{msg.text}</p>}
                  </div>
                );
              })}
            </section>
          );
        })}

        <h4 className="intel-h">Make the clips in Google Flow</h4>
        <ol className="avatar-guide">
          <li>Start a new video from an image: use a front-facing portrait of the character as both the <b>start</b> and the <b>end</b> frame, so every clip loops without a jump and they match each other.</li>
          <li>Choose 9:16 (portrait), 8 seconds, 1080p, and no sound.</li>
          <li>Use the prompt below for each clip, with your description of the character.</li>
          <li>Download the MP4, tick the rights box above, and choose it in the right row. The app checks it (3–15 seconds, one face looking at the camera at the start), cuts the person out on this Mac and lines up the face.</li>
        </ol>
        <div className="avatar-tabs" role="tablist" aria-label="Prompt for">
          {(["sharee", "nexa"] as AgentKey[]).flatMap((agent) => KINDS.map(({ kind, title }) => (
            <button key={`${agent}-${kind}`} role="tab" aria-selected={guide.agent === agent && guide.kind === kind}
              className={guide.agent === agent && guide.kind === kind ? "on" : ""} onClick={() => setGuide({ agent, kind })}>
              {NAMES[agent]} · {title}
            </button>
          )))}
        </div>
        <div className="avatar-prompt">
          <p>{text}</p>
          <button className="secondary" onClick={() => { void navigator.clipboard?.writeText(text).then(() => setCopied(text)); }}>
            {copied === text ? "Copied" : "Copy prompt"}
          </button>
        </div>
      </div>
    </div>
  );
}
