/** What Nexo wrote, with its headings, lists, tables and code instead of raw marks. */

import { Fragment, memo, useMemo, useState, type ReactNode } from "react";
import { blocks, type Block, type Inline } from "../lib/markdown";

const words = (c: Inline[]): ReactNode => c.map((x, i) => {
  switch (x.t) {
    case "text": return <Fragment key={i}>{x.v}</Fragment>;
    case "code": return <code key={i} dir="ltr">{x.v}</code>;
    case "strong": return <strong key={i}>{words(x.c)}</strong>;
    case "em": return <em key={i}>{words(x.c)}</em>;
    case "del": return <del key={i}>{words(x.c)}</del>;
    case "link": return <a key={i} href={x.href} title={x.href} target="_blank" rel="noreferrer">{words(x.c)}</a>;
  }
});

export function CopyButton({ text, label = "Copy" }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  return (
    <button type="button" className="reply-copy" onClick={() => void navigator.clipboard.writeText(text).then(() => { setDone(true); window.setTimeout(() => setDone(false), 1500); }).catch(() => undefined)}>
      {done ? "Copied" : label}
    </button>
  );
}

const draw = (b: Block, i: number): ReactNode => {
  switch (b.t) {
    case "p": return <p key={i} dir="auto">{words(b.c)}</p>;
    case "h": return <p key={i} dir="auto" role="heading" aria-level={Math.min(6, b.level + 2)} className={`reply-h h${Math.min(3, b.level)}`}>{words(b.c)}</p>;
    case "hr": return <hr key={i} />;
    case "quote": return <blockquote key={i}>{b.c.map(draw)}</blockquote>;
    case "code": return (
      <div key={i} className="reply-code">
        <div><span>{b.lang}</span><CopyButton text={b.v} /></div>
        <pre dir="ltr"><code>{b.v}</code></pre>
      </div>
    );
    case "table": return (
      <div key={i} className="reply-table">
        <table>
          <thead><tr>{b.head.map((c, k) => <th key={k} dir="auto">{words(c)}</th>)}</tr></thead>
          <tbody>{b.rows.map((r, k) => <tr key={k}>{r.map((c, n) => <td key={n} dir="auto">{words(c)}</td>)}</tr>)}</tbody>
        </table>
      </div>
    );
    case "list": {
      const items = b.items.map((it, k) => (
        <li key={k} dir="auto" className={it.done === undefined ? undefined : "reply-task"}>
          {it.done === undefined ? null : <span aria-label={it.done ? "done" : "open"}>{it.done ? "☑" : "☐"} </span>}
          {words(it.c)}
          {it.sub.map(draw)}
        </li>
      ));
      return b.ordered ? <ol key={i} start={b.start}>{items}</ol> : <ul key={i}>{items}</ul>;
    }
  }
};

export const Reply = memo(function Reply({ text, streaming }: { text: string; streaming?: boolean }) {
  const parts = useMemo(() => blocks(text), [text]);
  return (
    <div className={`reply ${streaming ? "streaming" : ""}`}>
      {parts.map(draw)}
    </div>
  );
});
