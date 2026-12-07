import test from "node:test";
import assert from "node:assert/strict";
import { parseMcpConfig, shortId } from "../src/lib/mcpImport.ts";

test("reads the usual mcpServers config and keeps one secret per server", () => {
  const { servers, problems } = parseMcpConfig(JSON.stringify({
    mcpServers: {
      "My GitHub": { command: "npx", args: ["-y", "@example/github"], env: { GITHUB_TOKEN: "ghp_x" } },
      linear: { url: "https://mcp.linear.example/mcp", headers: { Authorization: "Bearer lin_y" } },
      local: { command: "uvx", args: ["mcp-server-time"] },
    },
  }));
  assert.deepEqual(problems, []);
  assert.equal(servers.length, 3);
  assert.equal(servers[0]!.server.id, "my-github");
  assert.equal(servers[0]!.server.secretName, "GITHUB_TOKEN");
  assert.equal(servers[0]!.secret, "ghp_x");
  assert.equal(servers[1]!.server.transport, "http");
  assert.equal(servers[1]!.secret, "lin_y");
  assert.equal(servers[2]!.secret, undefined);
});

test("reports bad or unsupported configs", () => {
  assert.deepEqual(parseMcpConfig("not json").problems, ["That is not valid JSON."]);
  const two = parseMcpConfig(JSON.stringify({ mcpServers: { x: { command: "a", env: { A: "1", B: "2" } } } }));
  assert.match(two.problems[0]!, /only one environment variable/);
  assert.match(parseMcpConfig(JSON.stringify({ mcpServers: { x: {} } })).problems[0]!, /needs a "command" or a "url"/);
});

test("short ids are safe", () => {
  assert.equal(shortId("Google Drive (work)"), "google-drive-work");
  assert.equal(shortId("!!!"), "server");
});
