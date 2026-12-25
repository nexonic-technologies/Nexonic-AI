import type { McpServer } from "./ipc";

/** A server read from a pasted config, plus the secret to store for it (if any). */
export interface ImportedServer {
  server: McpServer;
  secret?: string;
}

const blank = (id: string, name: string): McpServer => ({
  id,
  name,
  transport: "stdio",
  command: "",
  args: [],
  url: "",
  secretName: "",
  hasSecret: false,
  auth: "token",
  clientId: "",
  signedIn: false,
  enabled: true,
  tools: [],
  status: "",
  checkedAt: 0,
});

/** "My GitHub" → "my-github" (the short name Nexo uses). */
export function shortId(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 32) || "server";
}

/**
 * Reads the usual MCP config shape many apps and docs use:
 * `{"mcpServers": {"github": {"command": "npx", "args": [...], "env": {"TOKEN": "…"}}}}`
 * or `{"servers": {...}}`, or a single server object. Remote entries use `url`
 * (and optional `headers`). One env var / header with a value becomes the secret
 * (kept in the keychain); more than one is not supported and is reported.
 */
export function parseMcpConfig(text: string): { servers: ImportedServer[]; problems: string[] } {
  const problems: string[] = [];
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return { servers: [], problems: ["That is not valid JSON."] };
  }
  const obj = raw as Record<string, unknown>;
  const map = (obj.mcpServers ?? obj.servers ?? obj.mcp_servers) as Record<string, unknown> | undefined;
  const entries: [string, unknown][] = map && typeof map === "object"
    ? Object.entries(map)
    : typeof obj.command === "string" || typeof obj.url === "string"
      ? [[String(obj.name ?? "server"), obj]]
      : [];
  if (!entries.length) problems.push("No servers found. Paste a config with \"mcpServers\".");
  const servers: ImportedServer[] = [];
  for (const [name, v] of entries) {
    const e = v as { command?: unknown; args?: unknown; env?: unknown; url?: unknown; headers?: unknown; type?: unknown };
    const s = blank(shortId(name), name);
    let secret: string | undefined;
    if (typeof e.url === "string") {
      s.transport = "http";
      s.url = e.url;
      const headers = (e.headers && typeof e.headers === "object" ? e.headers : {}) as Record<string, unknown>;
      const filled = Object.entries(headers).filter(([, val]) => typeof val === "string" && val);
      if (filled.length > 1) problems.push(`${name}: only one header can be kept as the secret.`);
      if (filled[0]) {
        const [h, val] = filled[0] as [string, string];
        s.secretName = h;
        secret = h.toLowerCase() === "authorization" ? val.replace(/^Bearer\s+/i, "") : val;
      }
    } else if (typeof e.command === "string") {
      s.command = e.command;
      s.args = Array.isArray(e.args) ? e.args.map(String) : [];
      const env = (e.env && typeof e.env === "object" ? e.env : {}) as Record<string, unknown>;
      const filled = Object.entries(env).filter(([, val]) => typeof val === "string" && val);
      if (filled.length > 1) problems.push(`${name}: only one environment variable can be kept as the secret (${filled.map(([k]) => k).join(", ")}).`);
      if (filled[0]) {
        s.secretName = filled[0][0];
        secret = filled[0][1] as string;
      }
    } else {
      problems.push(`${name}: needs a "command" or a "url".`);
      continue;
    }
    servers.push({ server: s, secret });
  }
  return { servers, problems };
}

const signIn = (id: string, name: string, url: string): McpServer => ({ ...blank(id, name), transport: "http", url, auth: "oauth" });

/** Apps that connect with one click: you sign in with your own account in the browser. The
 *  addresses are the ones each company publishes for its app. */
export const MCP_APPS: { note: string; server: McpServer }[] = [
  { note: "Pages and databases", server: signIn("notion", "Notion", "https://mcp.notion.com/mcp") },
  { note: "Issues and projects", server: signIn("linear", "Linear", "https://mcp.linear.app/mcp") },
  { note: "Jira and Confluence", server: signIn("atlassian", "Atlassian", "https://mcp.atlassian.com/v2/mcp") },
  { note: "Tasks and projects", server: signIn("asana", "Asana", "https://mcp.asana.com/v2/mcp") },
  { note: "Errors in your apps", server: signIn("sentry", "Sentry", "https://mcp.sentry.dev/mcp") },
  { note: "Payments and customers", server: signIn("stripe", "Stripe", "https://mcp.stripe.com") },
  { note: "Sites, DNS and Workers", server: signIn("cloudflare", "Cloudflare", "https://mcp.cloudflare.com/mcp") },
  { note: "Databases", server: signIn("supabase", "Supabase", "https://mcp.supabase.com/mcp") },
  { note: "Models and datasets", server: signIn("huggingface", "Hugging Face", "https://huggingface.co/mcp") },
];

/** Starting points that need a token or your own details. */
export const MCP_TEMPLATES: { label: string; note: string; server: McpServer }[] = [
  {
    label: "GitHub",
    note: "Issues, pull requests, code search. Needs a GitHub personal access token.",
    server: { ...blank("github", "GitHub"), transport: "http", url: "https://api.githubcopilot.com/mcp/", secretName: "Authorization" },
  },
  {
    label: "Notion (token)",
    note: "Search and read pages and databases. Needs Node.js and a Notion integration token.",
    server: { ...blank("notion", "Notion"), command: "npx", args: ["-y", "@notionhq/notion-mcp-server"], secretName: "NOTION_TOKEN" },
  },
  {
    label: "Command on this computer",
    note: "Any MCP server you run on this computer, e.g. npx -y <package>.",
    server: { ...blank("", ""), command: "npx", args: ["-y", ""] },
  },
  {
    label: "Web address with a token",
    note: "Any MCP server at an https address that takes a token.",
    server: { ...blank("", ""), transport: "http", url: "https://", secretName: "Authorization" },
  },
  {
    label: "Web address with sign-in",
    note: "Any MCP server at an https address where you sign in with your account. Slack and Google need your own client ID.",
    server: { ...blank("", ""), transport: "http", url: "https://", auth: "oauth" },
  },
];
