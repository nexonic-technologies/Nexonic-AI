//! Connections (M102): Nexo uses your apps and accounts through MCP servers.
//!
//! MCP (Model Context Protocol) is the open standard AI assistants use to talk
//! to tools: GitHub, Slack, Notion, databases, and many more publish an MCP
//! server. Nexonic AI is an MCP *client*: the user adds a server (a local
//! command, or an https address), Nexonic AI lists its tools, and Nexo can call
//! them with `TOOL: mcp <server>.<tool> | <JSON arguments>`.
//!
//! - Only the user adds, edits or removes servers (from Settings); Nexo cannot.
//! - Secrets (API tokens) live in the OS keychain, never in the memory store.
//! - Every call goes through Auto-review: read-like tools (list, get, search…)
//!   can run on their own; anything that sends, creates, changes or deletes asks.
//! - Remote servers must use https (http only for this computer).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};
use crate::AppState;

const KEY: &str = "mcp.servers";
const PROTOCOL: &str = "2025-06-18";
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_TOOLS_IN_PROMPT: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    /// Short name Nexo uses: letters, digits, dashes (e.g. "github").
    pub id: String,
    pub name: String,
    /// "stdio" (a command on this computer) or "http" (an https address).
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: String,
    /// stdio: the environment variable that receives the secret (e.g. GITHUB_TOKEN).
    /// http: the header that carries it ("Authorization" sends `Bearer <secret>`).
    #[serde(default)]
    pub secret_name: String,
    #[serde(default)]
    pub has_secret: bool,
    /// "token" (paste a token) or "oauth" (sign in with the browser, M103).
    #[serde(default)]
    pub auth: String,
    /// OAuth: your own client ID, for services that don't let apps register
    /// themselves (e.g. Google). The client secret, if any, goes in the secret field.
    #[serde(default)]
    pub client_id: String,
    /// OAuth: tokens are in the keychain (filled in for the interface, not stored).
    #[serde(default)]
    pub signed_in: bool,
    pub enabled: bool,
    #[serde(default)]
    pub tools: Vec<McpTool>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub checked_at: u64,
}

fn secret_slot(id: &str) -> String {
    format!("mcp-{id}")
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// https anywhere, or http only on this computer.
pub fn valid_url(url: &str) -> Result<(), String> {
    let u =
        reqwest::Url::parse(url.trim()).map_err(|_| "That is not a web address.".to_string())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err("Put the token in the secret field, not in the address.".into());
    }
    let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    match u.scheme() {
        "https" => Ok(()),
        "http" if local => Ok(()),
        _ => Err("Remote servers must use https.".into()),
    }
}

fn load(state: &AppState) -> Vec<McpServer> {
    state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn store(state: &AppState, list: &[McpServer]) -> Result<(), String> {
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(KEY, &json).map_err(|e| e.to_string())
}

// ---------- sessions ----------

struct Stdio_ {
    child: Child,
    input: ChildStdin,
    rx: Receiver<Value>,
}

/// The program goes away with its connection, also when the first hello failed.
impl Drop for Stdio_ {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Why a request failed, which decides whether it may be sent again: a tool that
/// sends, creates or pays must never run twice.
#[derive(Debug)]
struct Fail {
    msg: String,
    /// The server never acted on it (not connected, sign-in or session refused).
    undelivered: bool,
}

impl Fail {
    fn undelivered(msg: impl Into<String>) -> Self {
        Self {
            msg: msg.into(),
            undelivered: true,
        }
    }
}

/// Anything else may have reached the server.
impl From<String> for Fail {
    fn from(msg: String) -> Self {
        Self {
            msg,
            undelivered: false,
        }
    }
}

enum Session {
    Stdio(Stdio_),
    Http { session_id: Option<String> },
}

/// Open connections, one per server.
#[derive(Default)]
pub struct McpState {
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    next_id: Mutex<u64>,
}

impl McpState {
    fn id(&self) -> u64 {
        let mut n = self.next_id.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        *n
    }

    /// Forgets the connection; a call that is still running keeps it until it ends.
    fn drop_session(&self, id: &str) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }
}

/// GUI apps on macOS start with a minimal PATH; add the usual places for node/npx/uvx/docker.
fn with_common_path() -> String {
    let base = std::env::var("PATH").unwrap_or_default();
    let mut extra = vec!["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"];
    let home = std::env::var("HOME").unwrap_or_default();
    let local_bin = format!("{home}/.local/bin");
    let cargo_bin = format!("{home}/.cargo/bin");
    extra.push(&local_bin);
    extra.push(&cargo_bin);
    let mut parts: Vec<String> = base
        .split(':')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    for e in extra {
        if !parts.iter().any(|p| p == e) {
            parts.push(e.to_string());
        }
    }
    parts.join(":")
}

fn spawn_stdio(server: &McpServer, secret: Option<&str>) -> Result<Stdio_, String> {
    if server.command.trim().is_empty() {
        return Err("Add the command that starts this server (e.g. npx).".into());
    }
    let mut cmd = Command::new(server.command.trim());
    cmd.args(&server.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if !cfg!(target_os = "windows") {
        cmd.env("PATH", with_common_path());
    }
    if let (Some(s), false) = (secret, server.secret_name.trim().is_empty()) {
        cmd.env(server.secret_name.trim(), s);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", server.command.trim()))?;
    let out = child.stdout.take().ok_or("no server output")?;
    let input = child.stdin.take().ok_or("no server input")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    Ok(Stdio_ { child, input, rx })
}

fn rpc_error(v: &Value) -> Option<String> {
    v.get("error").map(|e| {
        e.get("message")
            .and_then(Value::as_str)
            .unwrap_or("The server returned an error.")
            .to_string()
    })
}

fn stdio_request(p: &mut Stdio_, id: u64, method: &str, params: Value) -> Result<Value, Fail> {
    if let Ok(Some(code)) = p.child.try_wait() {
        return Err(Fail::undelivered(format!("The server stopped ({code}).")));
    }
    let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    writeln!(p.input, "{msg}")
        .and_then(|_| p.input.flush())
        .map_err(|e| Fail::undelivered(format!("The server stopped: {e}")))?;
    let deadline = std::time::Instant::now() + CALL_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let v = p.rx.recv_timeout(left).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => "The server did not answer in time.".to_string(),
            mpsc::RecvTimeoutError::Disconnected => {
                "The server stopped before it answered.".to_string()
            }
        })?;
        if v.get("id").and_then(Value::as_u64) == Some(id) {
            if let Some(e) = rpc_error(&v) {
                return Err(e.into());
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

fn stdio_notify(p: &mut Stdio_, method: &str) {
    let _ = writeln!(p.input, "{}", json!({"jsonrpc": "2.0", "method": method}));
    let _ = p.input.flush();
}

/// Finds the JSON-RPC reply with `id` in a JSON or server-sent-events body.
pub fn parse_http_reply(content_type: &str, body: &str, id: u64) -> Result<Value, String> {
    let candidates: Vec<Value> = if content_type.contains("text/event-stream") {
        body.lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
            .collect()
    } else {
        match serde_json::from_str::<Value>(body) {
            Ok(Value::Array(a)) => a,
            Ok(v) => vec![v],
            Err(_) => vec![],
        }
    };
    let v = candidates
        .into_iter()
        .find(|v| v.get("id").and_then(Value::as_u64) == Some(id))
        .ok_or("The server's reply could not be read.")?;
    if let Some(e) = rpc_error(&v) {
        return Err(e);
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn http_post(
    server: &McpServer,
    secret: Option<&str>,
    session_id: &mut Option<String>,
    body: Value,
    expect_id: Option<u64>,
) -> Result<Value, Fail> {
    let raw_url = server.url.trim();
    valid_url(raw_url)?;
    let parsed =
        reqwest::Url::parse(raw_url).map_err(|_| "That is not a web address.".to_string())?;
    let local = matches!(
        parsed.host_str(),
        Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
    );
    if !local {
        let host = parsed.host_str().unwrap_or("");
        if !crate::context::is_public_host(host) {
            return Err("Private or internal network addresses cannot be used."
                .to_string()
                .into());
        }
        crate::context::resolve_public_host(&parsed)?;
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(CALL_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client
        .post(raw_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", PROTOCOL)
        .body(body.to_string());
    if let Some(sid) = session_id.as_deref() {
        req = req.header("Mcp-Session-Id", sid);
    }
    if let Some(s) = secret {
        let header = server.secret_name.trim();
        if server.auth == "oauth"
            || header.is_empty()
            || header.eq_ignore_ascii_case("authorization")
        {
            req = req.header("Authorization", format!("Bearer {s}"));
        } else {
            req = req.header(header, s);
        }
    }
    let had_session = session_id.is_some();
    let resp = req.send().map_err(|e| Fail {
        undelivered: e.is_connect(),
        msg: format!("Could not reach the server: {e}"),
    })?;
    if let Some(sid) = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
    {
        *session_id = Some(sid.to_string());
    }
    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(Fail::undelivered("The server refused the token. Check the secret, or this server may need a sign-in Nexonic AI does not support yet."));
    }
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(Fail {
            // 400/404 to a known session means it expired there: nothing was run.
            undelivered: had_session && matches!(status.as_u16(), 400 | 404),
            msg: format!("The server answered {status}."),
        });
    }
    match expect_id {
        Some(id) => Ok(parse_http_reply(&ct, &text, id)?),
        None => Ok(Value::Null),
    }
}

fn request(
    mcp: &McpState,
    sess: &mut Session,
    server: &McpServer,
    secret: Option<&str>,
    method: &str,
    params: Value,
) -> Result<Value, Fail> {
    let id = mcp.id();
    match sess {
        Session::Stdio(p) => stdio_request(p, id, method, params),
        Session::Http { session_id } => http_post(
            server,
            secret,
            session_id,
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
            Some(id),
        ),
    }
}

/// Opens (or reuses) the connection to a server, initialising it once.
fn session(
    app: &AppHandle,
    server: &McpServer,
) -> Result<(Arc<Mutex<Session>>, Option<String>), String> {
    let mcp = app.state::<McpState>();
    let secret = if server.transport == "http" && server.auth == "oauth" {
        Some(crate::mcp_oauth::access_token(&server.id, false)?)
    } else if server.has_secret {
        load_provider_key(&secret_slot(&server.id))?.map(|z| z.to_string())
    } else {
        None
    };
    if let Some(s) = mcp
        .sessions
        .lock()
        .map_err(|e| e.to_string())?
        .get(&server.id)
    {
        return Ok((Arc::clone(s), secret));
    }
    let mut sess = match server.transport.as_str() {
        "stdio" => Session::Stdio(spawn_stdio(server, secret.as_deref())?),
        "http" => {
            valid_url(&server.url)?;
            Session::Http { session_id: None }
        }
        other => return Err(format!("Unknown connection type: {other}")),
    };
    request(
        &mcp,
        &mut sess,
        server,
        secret.as_deref(),
        "initialize",
        json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": {"name": "Nexonic AI", "version": env!("CARGO_PKG_VERSION")}
        }),
    )
    .map_err(|f| f.msg)?;
    match &mut sess {
        Session::Stdio(p) => stdio_notify(p, "notifications/initialized"),
        Session::Http { session_id } => {
            let _ = http_post(
                server,
                secret.as_deref(),
                session_id,
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                None,
            );
        }
    }
    let arc = Arc::new(Mutex::new(sess));
    mcp.sessions
        .lock()
        .map_err(|e| e.to_string())?
        .insert(server.id.clone(), Arc::clone(&arc));
    Ok((arc, secret))
}

fn list_tools(app: &AppHandle, server: &McpServer) -> Result<Vec<McpTool>, String> {
    let (sess, secret) = session(app, server)?;
    let mcp = app.state::<McpState>();
    let mut s = sess.lock().map_err(|e| e.to_string())?;
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..5 {
        let params = match &cursor {
            Some(c) => json!({"cursor": c}),
            None => json!({}),
        };
        let r = request(
            &mcp,
            &mut s,
            server,
            secret.as_deref(),
            "tools/list",
            params,
        )
        .map_err(|f| f.msg)?;
        if let Some(arr) = r.get("tools").and_then(Value::as_array) {
            tools.extend(
                arr.iter()
                    .filter_map(|t| serde_json::from_value::<McpTool>(t.clone()).ok()),
            );
        }
        cursor = r
            .get("nextCursor")
            .and_then(Value::as_str)
            .map(String::from);
        if cursor.is_none() {
            break;
        }
    }
    Ok(tools)
}

/// Text of a `tools/call` result (text parts joined; other parts named).
pub fn result_text(r: &Value) -> (String, bool) {
    let is_error = r.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let mut out = Vec::new();
    if let Some(parts) = r.get("content").and_then(Value::as_array) {
        for p in parts {
            match p.get("type").and_then(Value::as_str) {
                Some("text") => out.push(
                    p.get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                ),
                Some("resource") => {
                    let res = p.get("resource").cloned().unwrap_or(Value::Null);
                    out.push(
                        res.get("text")
                            .and_then(Value::as_str)
                            .map(String::from)
                            .unwrap_or_else(|| {
                                format!(
                                    "[resource {}]",
                                    res.get("uri").and_then(Value::as_str).unwrap_or("")
                                )
                            }),
                    );
                }
                Some(other) => out.push(format!("[{other}]")),
                None => {}
            }
        }
    }
    if out.is_empty() {
        if let Some(sc) = r.get("structuredContent") {
            out.push(sc.to_string());
        }
    }
    (out.join("\n"), is_error)
}

/// `TOOL: mcp github.search_issues | {"q":"bug"}` → ("github", "search_issues", args).
pub fn parse_target(target: &str) -> Result<(String, String, Value), String> {
    let (head, args) = match target.split_once('|') {
        Some((h, a)) => (h.trim(), a.trim()),
        None => (target.trim(), ""),
    };
    let (server, tool) = head
        .split_once('.')
        .ok_or("Write the tool as <server>.<tool>, e.g. github.search_issues.")?;
    let args = if args.is_empty() {
        json!({})
    } else {
        serde_json::from_str::<Value>(args).map_err(|_| {
            "The tool's arguments must be JSON, e.g. {\"query\": \"…\"}.".to_string()
        })?
    };
    if !args.is_object() {
        return Err("The tool's arguments must be a JSON object.".into());
    }
    Ok((server.trim().to_lowercase(), tool.trim().to_string(), args))
}

/// Runs `TOOL: mcp …` (called from tool_run after Auto-review).
pub fn call(app: &AppHandle, target: &str) -> Result<(String, String), String> {
    let (sid, tool, args) = parse_target(target)?;
    let state = app.state::<AppState>();
    let server = load(&state)
        .into_iter()
        .find(|s| s.id == sid && s.enabled)
        .ok_or_else(|| {
            format!("No connection called \"{sid}\" is on. Add it in Settings › Connections.")
        })?;
    if !server.tools.is_empty() && !server.tools.iter().any(|t| t.name == tool) {
        return Err(format!("{} has no tool called \"{tool}\".", server.name));
    }
    let attempt = |app: &AppHandle| -> Result<Value, Fail> {
        let (sess, secret) = session(app, &server).map_err(Fail::undelivered)?;
        let mcp = app.state::<McpState>();
        let mut s = sess.lock().map_err(|e| e.to_string())?;
        request(
            &mcp,
            &mut s,
            &server,
            secret.as_deref(),
            "tools/call",
            json!({"name": tool, "arguments": args}),
        )
    };
    let r = match attempt(app) {
        Ok(r) => r,
        Err(f) if f.undelivered => {
            // A dead process, an expired session or an expired sign-in: reconnect once.
            app.state::<McpState>().drop_session(&server.id);
            if server.auth == "oauth" {
                crate::mcp_oauth::access_token(&server.id, true)?;
            }
            attempt(app).map_err(|f| f.msg)?
        }
        // The server may have done it already (it was only slow, or said no): never again.
        Err(f) => return Err(f.msg),
    };
    let (text, is_error) = result_text(&r);
    if is_error {
        return Err(if text.is_empty() {
            "The tool reported an error.".into()
        } else {
            text
        });
    }
    Ok((format!("{} · {}", server.name, tool), text))
}

/// Tools of the connected servers, for Nexo's instructions.
pub fn prompt_section(state: &AppState) -> Option<String> {
    let servers: Vec<McpServer> = load(state)
        .into_iter()
        .filter(|s| s.enabled && !s.tools.is_empty())
        .collect();
    if servers.is_empty() {
        return None;
    }
    let mut out = String::from(
        "\n\nConnected apps (MCP). To use one, end your reply with a line: TOOL: mcp <server>.<tool> | <JSON arguments>. Available:",
    );
    let mut n = 0;
    for s in &servers {
        for t in &s.tools {
            if n >= MAX_TOOLS_IN_PROMPT {
                break;
            }
            n += 1;
            let desc: String = t
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(140)
                .collect();
            let args = schema_brief(&t.input_schema);
            out.push_str(&format!("\n- {}.{}({}): {}", s.id, t.name, args, desc));
        }
    }
    Some(out)
}

/// "query*, limit" from a JSON schema (required fields marked with *).
pub fn schema_brief(schema: &Value) -> String {
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|props| {
            props
                .keys()
                .take(8)
                .map(|k| {
                    if required.contains(&k.as_str()) {
                        format!("{k}*")
                    } else {
                        k.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ---------- commands (Settings › Connections) ----------

fn for_ui(mut list: Vec<McpServer>) -> Vec<McpServer> {
    for s in &mut list {
        s.signed_in = s.auth == "oauth" && crate::mcp_oauth::signed_in(&s.id);
    }
    list
}

#[tauri::command]
pub fn mcp_servers(state: State<'_, AppState>) -> Vec<McpServer> {
    for_ui(load(&state))
}

/// Opens the browser to sign in to a connection, then lists its tools.
#[tauri::command]
pub async fn mcp_sign_in(app: AppHandle, id: String) -> Result<Vec<McpServer>, String> {
    let state = app.state::<AppState>();
    let server = load(&state)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or("That connection was removed.")?;
    if server.transport != "http" {
        return Err("Sign-in is for web-address connections.".into());
    }
    let own = (!server.client_id.trim().is_empty()).then(|| {
        let secret = if server.has_secret {
            load_provider_key(&secret_slot(&server.id))
                .ok()
                .flatten()
                .map(|z| z.to_string())
        } else {
            None
        };
        (server.client_id.trim().to_string(), secret)
    });
    let url = server.url.clone();
    let sid = server.id.clone();
    tauri::async_runtime::spawn_blocking(move || crate::mcp_oauth::sign_in(&sid, &url, own))
        .await
        .map_err(|e| e.to_string())??;
    mcp_refresh(app, id).await
}

#[tauri::command]
pub fn mcp_sign_out(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<McpServer>, String> {
    app.state::<McpState>().drop_session(&id);
    crate::mcp_oauth::sign_out(&id)?;
    let mut list = load(&state);
    if let Some(s) = list.iter_mut().find(|s| s.id == id) {
        s.tools.clear();
        s.status = "Signed out".into();
    }
    store(&state, &list)?;
    Ok(for_ui(list))
}

/// Adds or updates a server. `secret`: Some("") removes it, None keeps it.
#[tauri::command]
pub fn mcp_save(
    app: AppHandle,
    state: State<'_, AppState>,
    mut server: McpServer,
    secret: Option<String>,
) -> Result<Vec<McpServer>, String> {
    server.id = server.id.trim().to_lowercase();
    if !valid_id(&server.id) {
        return Err("The short name can use a–z, 0–9 and dashes (e.g. github).".into());
    }
    match server.transport.as_str() {
        "stdio" if server.command.trim().is_empty() => {
            return Err("Add the command that starts the server.".into())
        }
        "http" => valid_url(&server.url)?,
        "stdio" => {}
        _ => return Err("Choose a local command or an https address.".into()),
    }
    match secret.as_deref().map(str::trim) {
        Some("") => {
            delete_provider_key(&secret_slot(&server.id))?;
            server.has_secret = false;
        }
        Some(s) => {
            save_provider_key(&secret_slot(&server.id), s)?;
            server.has_secret = true;
        }
        None => {}
    }
    let mut list = load(&state);
    if let Some(old) = list.iter().find(|s| s.id == server.id) {
        if secret.is_none() {
            server.has_secret = old.has_secret;
        }
    }
    list.retain(|s| s.id != server.id);
    server.tools.clear();
    server.status = "Not checked yet".into();
    server.signed_in = false;
    list.push(server.clone());
    store(&state, &list)?;
    app.state::<McpState>().drop_session(&server.id);
    Ok(for_ui(list))
}

#[tauri::command]
pub fn mcp_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<McpServer>, String> {
    app.state::<McpState>().drop_session(&id);
    let _ = delete_provider_key(&secret_slot(&id));
    let _ = crate::mcp_oauth::sign_out(&id);
    let mut list = load(&state);
    list.retain(|s| s.id != id);
    store(&state, &list)?;
    Ok(for_ui(list))
}

/// Connects, lists the server's tools and remembers them.
#[tauri::command]
pub async fn mcp_refresh(app: AppHandle, id: String) -> Result<Vec<McpServer>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let Some(server) = load(&state).into_iter().find(|s| s.id == id) else {
            return Err("That connection was removed.".to_string());
        };
        app.state::<McpState>().drop_session(&id);
        let result = if server.auth == "oauth"
            && server.transport == "http"
            && !crate::mcp_oauth::signed_in(&id)
        {
            Err("Needs sign-in: press Sign in.".to_string())
        } else {
            list_tools(&app, &server)
        };
        // Read again: the list may have changed while the server was answering.
        let mut list = load(&state);
        if let Some(s) = list.iter_mut().find(|s| s.id == id) {
            s.checked_at = now();
            match result {
                Ok(tools) => {
                    s.status = format!("Connected · {} tools", tools.len());
                    s.tools = tools;
                }
                Err(e) => {
                    s.status = e;
                    s.tools.clear();
                }
            }
        }
        store(&state, &list)?;
        Ok(for_ui(list))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_targets() {
        let (s, t, a) = parse_target("GitHub.search_issues | {\"q\": \"bug\"}").unwrap();
        assert_eq!((s.as_str(), t.as_str()), ("github", "search_issues"));
        assert_eq!(a["q"], "bug");
        assert_eq!(parse_target("notion.list_pages").unwrap().2, json!({}));
        assert!(parse_target("no-dot | {}").is_err());
        assert!(parse_target("a.b | not json").is_err());
        assert!(parse_target("a.b | [1,2]").is_err());
    }

    #[test]
    fn reads_json_and_sse_replies() {
        let j = r#"{"jsonrpc":"2.0","id":7,"result":{"tools":[]}}"#;
        assert_eq!(
            parse_http_reply("application/json", j, 7).unwrap(),
            json!({"tools": []})
        );
        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"ok\":true}}\n\n";
        assert_eq!(
            parse_http_reply("text/event-stream", sse, 3).unwrap(),
            json!({"ok": true})
        );
        let err =
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"Method not found"}}"#;
        assert_eq!(
            parse_http_reply("application/json", err, 1).unwrap_err(),
            "Method not found"
        );
    }

    #[test]
    fn joins_result_text() {
        let r = json!({"content": [{"type": "text", "text": "a"}, {"type": "image", "data": "x"}, {"type": "text", "text": "b"}]});
        assert_eq!(result_text(&r), ("a\n[image]\nb".to_string(), false));
        let e = json!({"isError": true, "content": [{"type": "text", "text": "nope"}]});
        assert_eq!(result_text(&e), ("nope".to_string(), true));
    }

    #[test]
    fn checks_ids_and_urls() {
        assert!(valid_id("github"));
        assert!(valid_id("my-crm-2"));
        assert!(!valid_id("GitHub"));
        assert!(!valid_id("a b"));
        assert!(valid_url("https://api.example.com/mcp").is_ok());
        assert!(valid_url("http://localhost:3000/mcp").is_ok());
        assert!(valid_url("http://example.com/mcp").is_err());
        assert!(valid_url("https://user:pw@example.com/mcp").is_err());
    }

    /// A real stdio round-trip against a tiny MCP server written in Python.
    #[cfg(unix)]
    #[test]
    fn talks_to_a_stdio_server() {
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let script = r#"
import json, sys, os
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    meth = m["method"]
    if meth == "initialize":
        r = {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}
    elif meth == "tools/list":
        r = {"tools": [{"name": "echo", "description": "Echo text", "inputSchema": {"type": "object", "properties": {"text": {}}, "required": ["text"]}}]}
    elif meth == "tools/call":
        r = {"content": [{"type": "text", "text": "echo: " + m["params"]["arguments"]["text"] + " token=" + os.environ.get("FAKE_TOKEN", "")}]}
    else:
        print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": "nope"}}), flush=True)
        continue
    print(json.dumps({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}), flush=True)
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#;
        let server = McpServer {
            id: "fake".into(),
            name: "Fake".into(),
            transport: "stdio".into(),
            command: "python3".into(),
            args: vec!["-c".into(), script.into()],
            url: String::new(),
            secret_name: "FAKE_TOKEN".into(),
            has_secret: true,
            auth: String::new(),
            client_id: String::new(),
            signed_in: false,
            enabled: true,
            tools: vec![],
            status: String::new(),
            checked_at: 0,
        };
        let mut p = spawn_stdio(&server, Some("s3cret")).unwrap();
        let init = stdio_request(
            &mut p,
            1,
            "initialize",
            json!({"protocolVersion": PROTOCOL}),
        )
        .unwrap();
        assert_eq!(init["serverInfo"]["name"], "fake");
        stdio_notify(&mut p, "notifications/initialized");
        let tools = stdio_request(&mut p, 2, "tools/list", json!({})).unwrap();
        assert_eq!(tools["tools"][0]["name"], "echo");
        let r = stdio_request(
            &mut p,
            3,
            "tools/call",
            json!({"name": "echo", "arguments": {"text": "hi"}}),
        )
        .unwrap();
        assert_eq!(result_text(&r).0, "echo: hi token=s3cret");
        // The server said no: it was asked, so the same call is never sent again.
        let no = stdio_request(&mut p, 4, "bogus", json!({})).unwrap_err();
        assert_eq!(no.msg, "nope");
        assert!(!no.undelivered);
        // The program is gone: nothing was asked, starting it again is fine.
        let _ = p.child.kill();
        let _ = p.child.wait();
        assert!(
            stdio_request(&mut p, 5, "tools/call", json!({}))
                .unwrap_err()
                .undelivered
        );
    }

    #[test]
    fn summarises_schemas() {
        let s = json!({"type": "object", "properties": {"query": {}, "limit": {}}, "required": ["query"]});
        let b = schema_brief(&s);
        assert!(b.contains("query*") && b.contains("limit"));
    }
}
