import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { historyFor, interjectionHistory, responders, splitAction, type Turn } from "../apps/desktop/src/lib/conversation.ts";
import { check, settled, type Routine } from "../apps/desktop/src/lib/routines.ts";
import { speakable, takeSentences, withDefaults } from "../apps/desktop/src/lib/voice.ts";

const ROOT = resolve(import.meta.dirname, "..");

type EvalRow = {
  pillar: string;
  metric: string;
  measured: string;
  target: string;
  pass: boolean;
};

const results: EvalRow[] = [];

// 1. Golden routing & workflow quality dataset (12 cases)
{
  const routingCases: { input: string; expected: ("Sharee" | "Nexa")[] }[] = [
    { input: "Review the architecture diff", expected: ["Sharee"] },
    { input: "Nexa, write a warmer greeting", expected: ["Nexa"] },
    { input: "Sharee and Nexa debate both options", expected: ["Sharee", "Nexa"] },
    { input: "Dono mil kar plan banao", expected: ["Sharee", "Nexa"] },
    { input: "Ask donon how this should feel", expected: ["Sharee", "Nexa"] },
    { input: "Can you two summarize?", expected: ["Sharee", "Nexa"] },
  ];
  let routingPass = 0;
  for (const c of routingCases) {
    const got = responders(c.input);
    if (JSON.stringify(got) === JSON.stringify(c.expected)) routingPass += 1;
  }
  results.push({
    pillar: "Companion Routing",
    metric: "EN + Roman Urdu target resolution",
    measured: `${routingPass}/${routingCases.length}`,
    target: `${routingCases.length}/${routingCases.length}`,
    pass: routingPass === routingCases.length,
  });

  const turns: Turn[] = [
    { id: 1, who: "You", text: "Help me prepare the keynote" },
    { id: 2, who: "Sharee", text: "Lead with privacy and offline performance." },
  ];
  const interj = interjectionHistory(turns);
  const isolated = historyFor("Nexa", turns);
  const actionWf = splitAction("Steps:\nACTION: open app Terminal\nACTION: wait 1\nACTION: open url https://nexonictechnologies.com", true);
  const workflowOk =
    interj.length === 2 &&
    isolated[1]?.content.startsWith("[Sharee]:") &&
    actionWf.action?.kind === "workflow" &&
    actionWf.action.steps?.length === 3;

  results.push({
    pillar: "Multimodal Workflows",
    metric: "History isolation + multi-step ACTION parsing",
    measured: workflowOk ? "pass" : "fail",
    target: "pass",
    pass: Boolean(workflowOk),
  });
}

// 2. Bilingual Voice Speech Prep & Sentence Streaming (EN + Urdu)
{
  const raw = "First **point** `npm test` [docs](https://example.com). دوسری بات شیری کے لیے؟ ثالث نقطہ شیری کے ساتھ۔ Tail";
  const cleaned = speakable(raw);
  const [sents, rest] = takeSentences(cleaned);
  const expectedSents = ["First point npm test docs.", "دوسری بات شیری کے لیے؟", "ثالث نقطہ شیری کے ساتھ۔"];
  const sanitized = !cleaned.includes("https://") && !cleaned.includes("`") && !cleaned.includes("**") && !cleaned.includes("[docs]");
  const exactSegments = JSON.stringify(sents) === JSON.stringify(expectedSents);
  const ok = exactSegments && sanitized && rest === "Tail" && withDefaults({ engine: "system" as unknown as "local" }).engine === "local";
  results.push({
    pillar: "Voice Streaming",
    metric: "EN/Urdu sentence segmentation + speech sanitization + pref upgrade",
    measured: `${sents.length} segments (sanitized=${sanitized})`,
    target: "3 clean segments",
    pass: ok,
  });
}

// 3. Autonomous Routines Timing Accuracy
{
  const now = new Date("2026-12-01T10:30:00");
  const due: Routine = { id: "d1", kind: "remind", text: "Sync", time: "10:15", repeat: "daily", enabled: true };
  const missed: Routine = { id: "m1", kind: "ask", text: "Brief", time: "08:00", repeat: "daily", enabled: true };
  const once: Routine = { id: "o1", kind: "remind", text: "Ping", time: "10:25", repeat: "once", date: "2026-12-01", enabled: true };
  const out = check([due, missed, once], now);
  const after = settled(once, now);
  const ok = out.run.length === 2 && out.missed.length === 1 && !after.enabled;
  results.push({
    pillar: "Routines",
    metric: "Due vs missed triage & once settlement",
    measured: ok ? "3/3" : "fail",
    target: "3/3",
    pass: ok,
  });
}

// 4. Web Production Bundle Budget Audit
{
  const distAssets = resolve(ROOT, "apps/desktop/dist/assets");
  assert.ok(existsSync(distAssets), "dist/assets missing — run `npm run build:web` first");
  const files = readdirSync(distAssets);
  const mainJs = files.find((f) => /^index-.*\.js$/.test(f))!;
  const screensJs = files.find((f) => /^Screens-.*\.js$/.test(f))!;
  const mainKb = statSync(resolve(distAssets, mainJs)).size / 1024;
  const screensKb = statSync(resolve(distAssets, screensJs)).size / 1024;

  results.push({
    pillar: "Performance",
    metric: "Main JS chunk size",
    measured: `${mainKb.toFixed(1)} kB`,
    target: "<= 200 kB",
    pass: mainKb <= 200,
  });
  results.push({
    pillar: "Performance",
    metric: "Lazy Screens JS chunk size",
    measured: `${screensKb.toFixed(1)} kB`,
    target: "<= 100 kB",
    pass: screensKb <= 100,
  });
}

// 5. Security & Contract Integrity Audit
{
  const ipcSrc = readFileSync(resolve(ROOT, "apps/desktop/src/lib/ipc.ts"), "utf8");
  const libRs = readFileSync(resolve(ROOT, "apps/desktop/src-tauri/src/lib.rs"), "utf8");
  const handler = /invoke_handler\(tauri::generate_handler!\[([\s\S]*?)\]\)/.exec(libRs)!;
  const registered = new Set(handler[1]!.split(",").map((s) => s.trim().split("::").pop()!.trim()).filter(Boolean));
  const invoked = [...ipcSrc.matchAll(/\b(?:call|invoke)(?:<[^>]*>)?\(\s*"([a-z0-9_]+)"/g)].map((m) => m[1]!);
  const unmatched = [...new Set(invoked)].filter((c) => !registered.has(c));

  results.push({
    pillar: "Contract & Security",
    metric: "Frontend IPC calls covered in Rust",
    measured: `${new Set(invoked).size - unmatched.length}/${new Set(invoked).size}`,
    target: `${new Set(invoked).size}/${new Set(invoked).size}`,
    pass: unmatched.length === 0,
  });
}

const outIdx = process.argv.indexOf("--out");
if (outIdx !== -1 && process.argv[outIdx + 1]) {
  writeFileSync(resolve(process.argv[outIdx + 1]!), JSON.stringify({ generatedAt: new Date().toISOString(), results }, null, 2));
}

console.log("\nNexonic AI — M48 Evaluation Scorecard");
console.log("| Pillar | Metric | Measured | Target | Status |");
console.log("|---|---|---|---|---|");
for (const r of results) {
  console.log(`| ${r.pillar} | ${r.metric} | ${r.measured} | ${r.target} | ${r.pass ? "PASS" : "FAIL"} |`);
}

if (results.some((r) => !r.pass)) {
  process.exit(1);
}
