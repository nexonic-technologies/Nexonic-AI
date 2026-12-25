/** The part of Markdown that brains write, read into plain data. Nothing here makes HTML, so a reply
 *  cannot put anything into the page; unknown marks simply stay as they are. */

export type Inline =
  | { t: "text"; v: string }
  | { t: "code"; v: string }
  | { t: "strong" | "em" | "del"; c: Inline[] }
  | { t: "link"; href: string; c: Inline[] };

export interface Item { c: Inline[]; done?: boolean; sub: Block[] }

export type Block =
  | { t: "p"; c: Inline[] }
  | { t: "h"; level: number; c: Inline[] }
  | { t: "code"; lang: string; v: string }
  | { t: "list"; ordered: boolean; start: number; items: Item[] }
  | { t: "quote"; c: Block[] }
  | { t: "table"; head: Inline[][]; rows: Inline[][][] }
  | { t: "hr" };

const MARKS: [RegExp, (m: RegExpExecArray) => Inline][] = [
  [/^(`+)(.+?)\1(?!`)/s, (m) => ({ t: "code", v: m[2]!.replace(/^ (.+) $/s, "$1") })],
  [/^\[([^\]\n]{1,300})\]\((https?:\/\/(?:[^\s()]|\([^\s()]*\))+)(?:\s+"[^"]*")?\)/, (m) => ({ t: "link", href: m[2]!, c: inline(m[1]!) })],
  [/^<(https?:\/\/[^\s>]+)>/, (m) => ({ t: "link", href: m[1]!, c: [{ t: "text", v: m[1]! }] })],
  [/^https?:\/\/[^\s<>"`]+[^\s<>"`.,;:!?)\]}'*_]/, (m) => ({ t: "link", href: m[0], c: [{ t: "text", v: m[0] }] })],
  [/^\*\*(?=\S)(.+?\S|\S)\*\*(?!\*)/s, (m) => ({ t: "strong", c: inline(m[1]!) })],
  [/^__(?=\S)(.+?\S|\S)__(?![\p{L}\p{N}_])/su, (m) => ({ t: "strong", c: inline(m[1]!) })],
  [/^\*(?=[^\s*])(.+?[^\s*]|[^\s*])\*(?!\*)/s, (m) => ({ t: "em", c: inline(m[1]!) })],
  [/^_(?=[^\s_])(.+?[^\s_]|[^\s_])_(?![\p{L}\p{N}_])/su, (m) => ({ t: "em", c: inline(m[1]!) })],
  [/^~~(?=\S)(.+?)~~/s, (m) => ({ t: "del", c: inline(m[1]!) })],
];

export function inline(text: string): Inline[] {
  const out: Inline[] = [];
  let plain = "";
  const flush = () => { if (plain) { out.push({ t: "text", v: plain }); plain = ""; } };
  let i = 0;
  while (i < text.length) {
    const ch = text[i]!;
    if (ch === "\\" && /[\\`*_~[\]()#+\-.!|<>]/.test(text[i + 1] ?? "")) { plain += text[i + 1]; i += 2; continue; }
    // A mark inside a word (snake_case, 2*3) is just a letter.
    const inWord = (ch === "_" || ch === "*" || ch === "h") && !(ch === "*" && text[i + 1] === "*") && /[\p{L}\p{N}_]/u.test(text[i - 1] ?? "");
    if (!inWord && "`[<h*_~".includes(ch)) {
      const rest = text.slice(i, i + 4000);
      const hit = MARKS.map(([re, make]) => { const m = re.exec(rest); return m ? { len: m[0].length, make: () => make(m) } : null; }).find(Boolean);
      if (hit) { flush(); out.push(hit.make()); i += hit.len; continue; }
    }
    plain += ch;
    i += 1;
  }
  flush();
  return out;
}

const ITEM = /^(\s*)([-*+•]|\d{1,9}[.)])\s+(.*)$/;
const RULE = /^\s{0,3}(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$/;
const FENCE = /^\s*(`{3,}|~{3,})\s*([\w+#.-]*)/;
const cells = (l: string) => l.trim().replace(/^\|/, "").replace(/(?<!\\)\|$/, "").split(/(?<!\\)\|/).map((c) => inline(c.trim().replace(/\\\|/g, "|")));
const isRow = (l: string | undefined) => !!l && l.includes("|");
const isLine = (l: string | undefined) => !!l && /^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)+\|?\s*$/.test(l);

export function blocks(text: string, depth = 0): Block[] {
  const lines = text.replace(/\r\n?/g, "\n").replace(/\t/g, "    ").split("\n");
  const out: Block[] = [];
  let i = 0;
  let para: string[] = [];
  const flush = () => { if (para.length) { out.push({ t: "p", c: inline(para.join("\n")) }); para = []; } };
  while (i < lines.length) {
    const l = lines[i]!;
    const fence = FENCE.exec(l);
    if (fence) {
      flush();
      const body: string[] = [];
      const pad = /^\s*/.exec(l)![0].length;
      i += 1;
      while (i < lines.length && !lines[i]!.trim().startsWith(fence[1]!)) { body.push(lines[i]!.replace(new RegExp(`^ {0,${pad}}`), "")); i += 1; }
      i += 1;
      out.push({ t: "code", lang: fence[2] ?? "", v: body.join("\n") });
      continue;
    }
    if (!l.trim()) { flush(); i += 1; continue; }
    const h = /^\s{0,3}(#{1,6})\s+(.+?)\s*#*$/.exec(l);
    if (h) { flush(); out.push({ t: "h", level: h[1]!.length, c: inline(h[2]!) }); i += 1; continue; }
    if (RULE.test(l)) { flush(); out.push({ t: "hr" }); i += 1; continue; }
    if (isRow(l) && isLine(lines[i + 1])) {
      flush();
      const head = cells(l);
      const rows: Inline[][][] = [];
      i += 2;
      while (isRow(lines[i]) && lines[i]!.trim()) { const r = cells(lines[i]!); while (r.length < head.length) r.push([]); rows.push(r.slice(0, head.length)); i += 1; }
      out.push({ t: "table", head, rows });
      continue;
    }
    if (/^\s{0,3}>/.test(l) && depth < 4) {
      flush();
      const body: string[] = [];
      while (i < lines.length && /^\s{0,3}>/.test(lines[i]!)) { body.push(lines[i]!.replace(/^\s{0,3}>\s?/, "")); i += 1; }
      out.push({ t: "quote", c: blocks(body.join("\n"), depth + 1) });
      continue;
    }
    const first = ITEM.exec(l);
    if (first && depth < 6) {
      flush();
      const base = first[1]!.length;
      const ordered = /\d/.test(first[2]!);
      const items: { head: string; body: string[] }[] = [];
      while (i < lines.length) {
        const cur = lines[i]!;
        const m = ITEM.exec(cur);
        if (m && m[1]!.length <= base + 1 && !RULE.test(cur)) {
          if (/\d/.test(m[2]!) !== ordered || m[1]!.length < base) break;
          items.push({ head: m[3]!, body: [] });
        } else if (!cur.trim()) {
          // One empty line inside a list is fine when the list goes on after it.
          const next = lines[i + 1];
          const more = next !== undefined && (/^\s{2,}\S/.test(next) || (ITEM.test(next) && /\d/.test(ITEM.exec(next)![2]!) === ordered));
          if (!more) break;
          items[items.length - 1]!.body.push("");
        } else if (/^\s/.test(cur) || (!FENCE.test(cur) && !/^\s{0,3}(#{1,6}\s|>)/.test(cur) && lines[i - 1]!.trim())) {
          items[items.length - 1]!.body.push(cur);
        } else break;
        i += 1;
      }
      out.push({
        t: "list",
        ordered,
        start: ordered ? Number.parseInt(first[2]!, 10) : 1,
        items: items.map(({ head, body }) => {
          const box = /^\[([ xX✓])\]\s+(.*)$/.exec(head);
          const pads = body.filter((b) => b.trim()).map((b) => /^ */.exec(b)![0].length);
          const pad = pads.length ? Math.min(...pads) : 0;
          // Lines that simply go on with the sentence belong to it.
          const go: string[] = [];
          let k = 0;
          while (k < body.length && body[k]!.trim() && !ITEM.test(body[k]!) && !FENCE.test(body[k]!)) { go.push(body[k]!.trim()); k += 1; }
          const rest = body.slice(k).map((b) => b.slice(Math.min(pad, /^ */.exec(b)![0].length))).join("\n");
          return {
            c: inline([box ? box[2]! : head, ...go].join("\n")),
            ...(box ? { done: box[1] !== " " } : {}),
            sub: rest.trim() ? blocks(rest, depth + 1) : [],
          };
        }),
      });
      continue;
    }
    para.push(l);
    i += 1;
  }
  flush();
  return out;
}
