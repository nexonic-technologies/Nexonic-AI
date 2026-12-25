import test from "node:test";
import assert from "node:assert/strict";
import { blocks, inline, type Block } from "../src/lib/markdown.ts";
import { dayOf, fromSaved, titleOf, toSave } from "../src/lib/chats.ts";
import type { Turn } from "../src/lib/conversation.ts";

const plain = (c: ReturnType<typeof inline>): string => c.map((x) => ("v" in x ? x.v : plain(x.c))).join("");
const kinds = (b: Block[]) => b.map((x) => x.t);

test("marks inside a line", () => {
  const c = inline("**Bold** and *it*, `a*b`, ~~no~~, [site](https://a.b/x_(y)) see https://c.d/e_f. snake_case_name 2*3*4 \\*x\\*");
  assert.deepEqual(c.filter((x) => x.t !== "text").map((x) => x.t), ["strong", "em", "code", "del", "link", "link"]);
  const links = c.filter((x) => x.t === "link").map((x) => (x as { href: string }).href);
  assert.deepEqual(links, ["https://a.b/x_(y)", "https://c.d/e_f"]);
  assert.match(plain(c), /snake_case_name 2\*3\*4 \*x\*$/);
  // Only web links become links.
  assert.deepEqual(inline("[x](javascript:alert(1)) <img src=x>").map((x) => x.t), ["text"]);
  assert.deepEqual(inline("** not bold ** and a * star"), [{ t: "text", v: "** not bold ** and a * star" }]);
});

test("headings, lists, tables, quotes and code", () => {
  const b = blocks("# Plan\nFirst line\nsecond line\n\n- one\n  goes on\n  - inner\n- [x] two\n\n1. a\n2) b\n\n| A | B |\n|---|:-:|\n| 1 | x \\| y |\n| 2 |\n\n> said\n> more\n\n---\n```py\nif a:\n    b()\n```\nend");
  assert.deepEqual(kinds(b), ["h", "p", "list", "list", "table", "quote", "hr", "code", "p"]);
  const list = b[2] as Extract<Block, { t: "list" }>;
  assert.equal(list.items.length, 2);
  assert.equal(plain(list.items[0]!.c), "one\ngoes on");
  assert.deepEqual(kinds(list.items[0]!.sub), ["list"]);
  assert.equal(list.items[1]!.done, true);
  const table = b[4] as Extract<Block, { t: "table" }>;
  assert.deepEqual(table.rows.map((r) => r.map(plain)), [["1", "x | y"], ["2", ""]]);
  assert.equal((b[7] as { v: string }).v, "if a:\n    b()");
});

test("a reply that is still being written, and odd ones, never break", () => {
  const whole = "## Hi\n- a **b\n\n```js\nlet a = `1`;\n```\n| a | b |\n|--|--|\n| 1 | 2 |\n5. five\n\n   text\n> q\n- ";
  for (let n = 0; n <= whole.length; n++) blocks(whole.slice(0, n));
  assert.equal((blocks("5. five\n6. six")[0] as { start: number }).start, 5);
  assert.deepEqual(kinds(blocks("a | b without a table")), ["p"]);
  assert.deepEqual(blocks(""), []);
  const t = performance.now();
  blocks("*_`[<~".repeat(3000));
  blocks("- a\n".repeat(5000));
  blocks(`${">".repeat(500)} deep`);
  assert.ok(performance.now() - t < 1500, `slow: ${performance.now() - t}`);
});

test("a saved conversation comes back, and nothing in it runs again", () => {
  const turns = [
    { id: 1, who: "You", text: "Find my rent contract\nplease", context: { label: "Screen", text: "x".repeat(9000), image: "data:image/png;base64,AA" } },
    { id: 2, who: "Nexo", text: "", reasoning: "long", tools: [{ kind: "read_file", target: "~/a", state: "ask" }], action: { kind: "click", target: "Send", state: "ask" } },
  ] as Turn[];
  assert.equal(titleOf(turns), "Find my rent contract");
  const back = fromSaved(JSON.parse(JSON.stringify(toSave(turns))));
  assert.equal(back[0]!.context!.image, undefined);
  assert.equal(back[0]!.context!.text.length, 6000);
  assert.equal(back[1]!.tools![0]!.state, "declined");
  assert.equal(back[1]!.action!.state, "declined");
  assert.deepEqual(fromSaved({ no: 1 }), []);
  assert.deepEqual(fromSaved([null, { id: "x" }]), []);
  const now = new Date(2026, 11, 25, 0, 30);
  assert.equal(dayOf(new Date(2026, 11, 25, 0, 5).getTime() / 1000, now), "Today");
  assert.equal(dayOf(new Date(2026, 11, 24, 23, 55).getTime() / 1000, now), "Yesterday");
});
