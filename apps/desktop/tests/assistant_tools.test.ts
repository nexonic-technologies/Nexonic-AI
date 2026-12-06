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
