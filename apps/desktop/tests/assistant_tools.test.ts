import test from "node:test";
import assert from "node:assert/strict";
import { splitReply } from "../src/lib/conversation.ts";

test("splitReply parses find file, web search, web find, send email, setting, and camera detect tools", () => {
  const findFile = splitReply("Searching your home files now.\nTOOL: find file budget 2026", true);
  assert.equal(findFile.tool?.kind, "find_file");
  assert.equal(findFile.tool?.target, "budget 2026");

  const webSearch = splitReply("Checking online results.\nTOOL: web search latest Rust release", true);
  assert.equal(webSearch.tool?.kind, "web_search");
  assert.equal(webSearch.tool?.target, "latest Rust release");

  const webFind = splitReply("Opening the site.\nTOOL: web find https://nexonictechnologies.com | products", true);
  assert.equal(webFind.tool?.kind, "web_find");
  assert.equal(webFind.tool?.target, "https://nexonictechnologies.com | products");

  const sendEmail = splitReply("Prepared the draft for your confirmation.\nTOOL: send email ali@example.com | Hello | Quick check-in", true);
  assert.equal(sendEmail.tool?.kind, "send_email");
  assert.equal(sendEmail.tool?.target, "ali@example.com | Hello | Quick check-in");

  const setting = splitReply("Switching theme now.\nTOOL: setting theme | light", true);
  assert.equal(setting.tool?.kind, "system_setting");
  assert.equal(setting.tool?.target, "theme | light");

  const cam = splitReply("Inspecting your camera frame.\nTOOL: camera detect", true);
  assert.equal(cam.tool?.kind, "camera_detect");
});

test("tool targets copied with <placeholder> brackets stay valid per part", () => {
  const email = splitReply("Draft ready.\nTOOL: send email <ali@example.com> | <Hello> | <See you at 5.>", true);
  assert.equal(email.tool?.target, "ali@example.com | Hello | See you at 5.");

  const quoted = splitReply('Checking.\nTOOL: web find "https://example.com" | "opening hours"', true);
  assert.equal(quoted.tool?.target, "https://example.com | opening hours");

  const sys = splitReply("Okay.\nTOOL: system setting dark_mode | on", true);
  assert.equal(sys.tool?.kind, "system_setting");
  assert.equal(sys.tool?.target, "dark_mode | on");

  const file = splitReply("Reading it.\nTOOL: read file <~/Documents/notes.txt>.", true);
  assert.equal(file.tool?.target, "~/Documents/notes.txt");
});

test("browse tool parses with or without 'web' and keeps the question", () => {
  const a = splitReply("Opening it in the browser.\nTOOL: browse https://example.com/pricing | monthly price", true);
  assert.equal(a.tool?.kind, "browse_web");
  assert.equal(a.tool?.target, "https://example.com/pricing | monthly price");
  const b = splitReply("One moment.\nTOOL: browse web <https://shop.example.com>", true);
  assert.equal(b.tool?.kind, "browse_web");
  assert.equal(b.tool?.target, "https://shop.example.com");
});

test("file and clipboard tools parse their piped targets", () => {
  const mv = splitReply("Tidying up.\nTOOL: file move | ~/Downloads/a.pdf | ~/Documents", true);
  assert.equal(mv.tool?.kind, "file_op");
  assert.equal(mv.tool?.target, "move | ~/Downloads/a.pdf | ~/Documents");
  const wr = splitReply('Saving it.\nTOOL: file write_file | <~/Documents/plan.md> | "# Plan\\nShip it"', true);
  assert.equal(wr.tool?.target, "write_file | ~/Documents/plan.md | # Plan\\nShip it");
  const rd = splitReply("Let me look.\nTOOL: clipboard", true);
  assert.equal(rd.tool?.kind, "clipboard");
  assert.equal(rd.tool?.target, "read");
  const cp = splitReply("Copied.\nTOOL: clipboard write | Hello Ali", true);
  assert.equal(cp.tool?.target, "write | Hello Ali");
});
