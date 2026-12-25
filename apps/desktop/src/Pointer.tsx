/** Nexo's own pointer (M112): a see-through window over the screen. It shows where Nexo clicks,
 *  and points, circles and writes short notes when it explains something. It only listens. */

import { useEffect, useRef, useState } from "react";
import { ipc } from "./lib/ipc";
import "./styles/pointer.css";

export type Show =
  | { type: "touch"; x: number; y: number; kind: string }
  | { type: "mark"; shape: string; x: number; y: number; w: number; h: number; text: string; secs: number }
  | { type: "note"; text: string; secs: number }
  | { type: "clear" }
  | { type: "rest" };

type Mark = Extract<Show, { type: "mark" }> & { id: number };

const PAD = 8;

/** Where a mark's words go: under the thing, or above it near the bottom of the screen. */
function labelPlace(m: { x: number; y: number; w: number; h: number }, vw: number, vh: number) {
  const below = m.y + m.h + 76 < vh;
  return {
    left: Math.min(Math.max(16, m.x + m.w / 2), vw - 16),
    top: below ? m.y + m.h + PAD + 10 : m.y - PAD - 10,
    below,
  };
}

export function Pointer() {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const [away, setAway] = useState(true);
  const [taps, setTaps] = useState<{ id: number; x: number; y: number }[]>([]);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [note, setNote] = useState<{ id: number; text: string } | null>(null);
  const id = useRef(1);
  const rest = useRef(0);

  useEffect(() => {
    let gone = false;
    let off: (() => void) | undefined;
    const drop = (n: number) => setMarks((l) => l.filter((m) => m.id !== n));
    const show = (s: Show) => {
      if (gone) return;
      const n = id.current++;
      if (s.type === "touch") {
        window.clearTimeout(rest.current);
        setAt({ x: s.x, y: s.y });
        setAway(false);
        if (s.kind !== "scroll") {
          setTaps((l) => [...l.slice(-3), { id: n, x: s.x, y: s.y }]);
          window.setTimeout(() => setTaps((l) => l.filter((t) => t.id !== n)), 700);
        }
        rest.current = window.setTimeout(() => setAway(true), 8000);
      } else if (s.type === "mark") {
        setMarks((l) => [...l.slice(-5), { ...s, id: n }]);
        if (s.shape === "point") { setAt({ x: s.x + s.w / 2, y: s.y + s.h / 2 }); setAway(false); }
        window.setTimeout(() => { drop(n); if (s.shape === "point") setAway(true); }, s.secs * 1000);
      } else if (s.type === "note") {
        setNote({ id: n, text: s.text });
        window.setTimeout(() => setNote((c) => (c?.id === n ? null : c)), s.secs * 1000);
      } else if (s.type === "clear") {
        setMarks([]);
        setNote(null);
        setAway(true);
      } else {
        rest.current = window.setTimeout(() => setAway(true), 900);
      }
    };
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const u = await listen<Show>("pointer", (e) => show(e.payload), { target: "pointer" });
      if (gone) { u(); return; }
      off = u;
      // What was asked for while this window was still opening.
      (await ipc.pointerReady<Show>().catch(() => null))?.forEach(show);
    }).catch(() => undefined);
    return () => { gone = true; off?.(); };
  }, []);

  return (
    <div className="ptr" aria-hidden="true">
      <svg className="ptr-lines">
        {marks.map((m) => {
          const [x, y, w, h] = [m.x - PAD, m.y - PAD, m.w + PAD * 2, m.h + PAD * 2];
          const cx = x + w / 2, cy = y + h / 2;
          if (m.shape === "circle") return <ellipse key={m.id} pathLength={1} cx={cx} cy={cy} rx={Math.max(24, w * 0.6)} ry={Math.max(20, h * 0.75)} />;
          if (m.shape === "box") return <rect key={m.id} pathLength={1} x={x} y={y} width={w} height={h} rx={9} />;
          if (m.shape !== "arrow") return null;
          // From the emptier side towards the thing.
          const from = cx > 190 ? -1 : 1, tip = from < 0 ? x : x + w;
          return <path key={m.id} pathLength={1} d={`M${tip + from * 120} ${cy - 56} Q${tip + from * 70} ${cy - 4} ${tip + from * 8} ${cy} M${tip + from * 24} ${cy - 14} L${tip + from * 6} ${cy} L${tip + from * 24} ${cy + 13}`} />;
        })}
      </svg>
      {marks.filter((m) => m.text).map((m) => {
        const p = labelPlace(m, window.innerWidth, window.innerHeight);
        return <p key={m.id} dir="auto" className={`ptr-label ${p.below ? "" : "above"}`} style={{ left: p.left, top: p.top }}>{m.text}</p>;
      })}
      {taps.map((t) => <span key={t.id} className="ptr-tap" style={{ left: t.x, top: t.y }} />)}
      {at && (
        <span className={`ptr-me ${away ? "away" : ""}`} style={{ transform: `translate(${at.x}px, ${at.y}px)` }}>
          <svg width="26" height="30" viewBox="0 0 26 30"><path d="M3 2 L3 23 L8.6 18 L12.4 27 L16.6 25.2 L12.8 16.4 L20.6 16 Z" /></svg>
        </span>
      )}
      {note && <p key={note.id} dir="auto" className="ptr-note">{note.text}</p>}
    </div>
  );
}
