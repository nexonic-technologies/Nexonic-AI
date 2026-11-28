import { useRef, useState } from "react";
import { Icon } from "./Icon";
import { inDesktop, ipc, type AvatarStatus } from "../lib/ipc";
import type { AgentKey } from "../lib/avatars";

const FLOW_PROMPT =
  "Front-facing portrait video of [describe the character], looking straight at the camera, calm and natural: slow breathing, " +
  "a few natural blinks, a faint smile, tiny head movements. Plain dark background, soft studio light on the face, " +
  "head and shoulders in frame. No talking, no hands, no text. The last frame matches the first frame.";

const NAMES: Record<AgentKey, string> = { sharee: "Sharee", nexa: "Nexa" };

/** Settings → Avatars: replace Sharee's or Nexa's idle video with your own clip. */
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
  const [busy, setBusy] = useState<AgentKey | null>(null);
  const [progress, setProgress] = useState(0);
  const [message, setMessage] = useState<Partial<Record<AgentKey, { text: string; error?: boolean }>>>({});
  const [copied, setCopied] = useState(false);
  const pick = useRef<Partial<Record<AgentKey, HTMLInputElement | null>>>({});

  const upload = async (agent: AgentKey, file: File) => {
    setBusy(agent);
    setProgress(0);
    setMessage((m) => ({ ...m, [agent]: { text: "Sending the video to this Mac's app data…" } }));
    try {
      await ipc.avatarUpload(agent, file);
      setMessage((m) => ({ ...m, [agent]: { text: "Checking the clip and cutting out the character on this Mac…" } }));
      const meta = await ipc.avatarPrepare(agent, (e) => {
        if (e.type === "progress") setProgress(e.value);
      });
      if (meta) {
        setMessage((m) => ({ ...m, [agent]: { text: meta.warnings.length ? `Ready, with a note: ${meta.warnings.join(" ")}` : "Ready. Your clip now plays on the stage." } }));
        onChanged();
      }
    } catch (err) {
      setMessage((m) => ({ ...m, [agent]: { text: String(err), error: true } }));
    } finally {
      setBusy(null);
    }
  };

  const restore = async (agent: AgentKey) => {
    await ipc.avatarRestore(agent);
    setMessage((m) => ({ ...m, [agent]: { text: "Back to the original video." } }));
    onChanged();
  };

  const available = !!status?.available;
  return (
    <div className="scrim" onClick={onClose}>
      <div className="about-dialog intel-dialog avatars-dialog" role="dialog" aria-label="Avatars" onClick={(e) => e.stopPropagation()}>
        <header>
          <Icon name="user" size={22} />
          <div>
            <h3>Avatars</h3>
            <small>Use your own video for Sharee or Nexa</small>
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
            <small>Use only a face you made, own, or have permission to use. The video stays on this Mac.</small>
          </div>
        </label>

        {(["sharee", "nexa"] as AgentKey[]).map((agent) => {
          const meta = status?.[agent] ?? null;
          const msg = message[agent];
          return (
            <div key={agent} className={`avatar-row ${agent}`}>
              <div className="avatar-who">
                <b>{NAMES[agent]}</b>
                <small>{meta ? `Your clip · ${meta.seconds.toFixed(1)} s · ${new Date(meta.createdAt * 1000).toLocaleDateString()}` : "Original video"}</small>
              </div>
              <input ref={(el) => { pick.current[agent] = el; }} type="file" accept="video/mp4,video/quicktime,.mp4,.mov,.m4v" hidden
                onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void upload(agent, f); }} />
              <button className="secondary" disabled={!available || !consent || busy !== null}
                title={consent ? undefined : "Tick the rights box first"} onClick={() => pick.current[agent]?.click()}>
                <Icon name="plus" size={12} />{meta ? "Replace clip…" : "Choose clip…"}
              </button>
              {meta && <button className="ghost" disabled={busy !== null} onClick={() => void restore(agent)}>Restore default</button>}
              {busy === agent && (
                <div className="avatar-progress" role="progressbar" aria-valuenow={Math.round(progress * 100)} aria-valuemin={0} aria-valuemax={100}>
                  <i style={{ width: `${Math.max(4, progress * 100)}%` }} />
                </div>
              )}
              {msg && <p className={msg.error ? "chat-error avatar-msg" : "avatar-msg"} role="status">{msg.text}</p>}
            </div>
          );
        })}

        <h4 className="intel-h">Make the clip in Google Flow</h4>
        <ol className="avatar-guide">
          <li>In Google Flow, start a new video from an image: use a front-facing portrait as both the <b>start</b> and the <b>end</b> frame, so the clip loops without a jump.</li>
          <li>Choose 9:16 (portrait), 8 seconds, 1080p, and no sound.</li>
          <li>Use the prompt below, with your description of the character.</li>
          <li>Download the MP4, tick the rights box above, and choose it here. The app checks it (3–15 seconds, one face looking at the camera), cuts the person out on this Mac and lines up the face.</li>
        </ol>
        <div className="avatar-prompt">
          <p>{FLOW_PROMPT}</p>
          <button className="secondary" onClick={() => { void navigator.clipboard?.writeText(FLOW_PROMPT).then(() => setCopied(true)); }}>
            {copied ? "Copied" : "Copy prompt"}
          </button>
        </div>
        <p className="muted intel-foot">Only the idle video is replaced for now; the turning-to-each-other moment plays only when both use their original videos.</p>
      </div>
    </div>
  );
}
