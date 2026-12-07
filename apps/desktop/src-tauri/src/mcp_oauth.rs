//! Sign in with the browser for connected apps (M103).
//!
//! Remote MCP servers such as Notion, Linear, Atlassian, Asana or Slack ask you
//! to sign in instead of pasting a token. This follows the MCP authorization
//! spec: OAuth 2.1 with PKCE, Protected Resource Metadata (RFC 9728) and
//! Authorization Server Metadata (RFC 8414) discovery, Dynamic Client
//! Registration (RFC 7591) when the server offers it (otherwise your own client
//! ID, e.g. for Google), resource indicators (RFC 8707), and a one-time
//! loopback redirect on 127.0.0.1. Tokens are kept in the OS keychain and
//! refreshed automatically; signing out deletes them.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Unix seconds; 0 when the server did not say.
    #[serde(default)]
    pub expires_at: u64,
    pub token_endpoint: String,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    pub resource: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuthServer {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub scopes: Vec<String>,
}

fn slot(id: &str) -> String {
    format!("mcp-oauth-{id}")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn b64url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        }
        if c.len() > 2 {
            out.push(T[n as usize & 63] as char);
        }
    }
    out
}

fn random_token() -> Result<String, String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 32];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| "No secure random source.".to_string())?;
    Ok(b64url(&b))
}

/// PKCE S256 challenge for a verifier.
pub fn challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

fn is_loopback_url(u: &reqwest::Url) -> bool {
    matches!(
        u.host_str(),
        Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
    ) && matches!(u.scheme(), "http" | "https")
}

fn server_allows_loopback(raw: &str) -> bool {
    reqwest::Url::parse(raw.trim())
        .ok()
        .is_some_and(|u| is_loopback_url(&u))
}

fn validate_oauth_url(raw: &str, allow_loopback: bool) -> Result<(), String> {
    let u = reqwest::Url::parse(raw.trim())
        .map_err(|_| "The sign-in server address is not valid.".to_string())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err("Sign-in addresses cannot include credentials.".into());
    }
    if is_loopback_url(&u) {
        return if allow_loopback {
            Ok(())
        } else {
            Err("Remote sign-in servers cannot point to this computer.".into())
        };
    }
    if u.scheme() != "https" {
        return Err("The sign-in server must use https.".into());
    }
    let host = u.host_str().unwrap_or("");
    if !crate::context::is_public_host(host) {
        return Err("Private or internal network addresses cannot be used for sign-in.".into());
    }
    crate::context::resolve_public_host(&u)
}

fn get_json(url: &str, allow_loopback: bool) -> Option<Value> {
    validate_oauth_url(url, allow_loopback).ok()?;
    let r = client()
        .ok()?
        .get(url)
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !r.status().is_success() {
        return None;
    }
    r.json::<Value>().ok()
}

/// `resource_metadata="…"` from a `WWW-Authenticate: Bearer …` header.
pub fn resource_metadata_hint(www_authenticate: &str) -> Option<String> {
    let i = www_authenticate.find("resource_metadata=")?;
    let rest = &www_authenticate[i + "resource_metadata=".len()..];
    let v = rest.strip_prefix('"').map_or_else(
        || rest.split([',', ' ']).next().unwrap_or(""),
        |r| r.split('"').next().unwrap_or(""),
    );
    (!v.is_empty()).then(|| v.to_string())
}

/// Well-known metadata addresses to try, most specific first.
pub fn well_known(base: &str, name: &str) -> Vec<String> {
    let Ok(u) = reqwest::Url::parse(base) else {
        return vec![];
    };
    let origin = u.origin().ascii_serialization();
    let path = u.path().trim_end_matches('/');
    let mut out = Vec::new();
    if !path.is_empty() {
        out.push(format!("{origin}/.well-known/{name}{path}"));
    }
    out.push(format!("{origin}/.well-known/{name}"));
    out
}

/// Finds the authorization server for an MCP server address.
pub fn discover(server_url: &str) -> Result<(AuthServer, String), String> {
    let allow_loopback = server_allows_loopback(server_url);
    validate_oauth_url(server_url, allow_loopback)?;
    // 1. Ask the server: an unauthenticated request should answer 401 with a hint.
    let hint = client()
        .ok()
        .and_then(|c| {
            c.post(server_url)
                .header("Content-Type", "application/json")
                .header("Accept", "application/json, text/event-stream")
                .body(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Nexonic AI","version":"0"}}}"#)
                .send()
                .ok()
        })
        .and_then(|r| r.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).map(String::from))
        .and_then(|h| resource_metadata_hint(&h));
    // 2. Protected Resource Metadata (RFC 9728).
    let mut prm_urls: Vec<String> = hint.into_iter().collect();
    prm_urls.extend(well_known(server_url, "oauth-protected-resource"));
    let prm = prm_urls.iter().find_map(|u| get_json(u, allow_loopback));
    let resource = prm
        .as_ref()
        .and_then(|p| p.get("resource").and_then(Value::as_str))
        .unwrap_or(server_url)
        .to_string();
    let issuer = prm
        .as_ref()
        .and_then(|p| p.get("authorization_servers").and_then(Value::as_array))
        .and_then(|a| a.first().and_then(Value::as_str).map(String::from))
        .unwrap_or_else(|| {
            reqwest::Url::parse(server_url)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_default()
        });
    validate_oauth_url(&issuer, allow_loopback)?;
    let scopes: Vec<String> = prm
        .as_ref()
        .and_then(|p| p.get("scopes_supported").and_then(Value::as_array))
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    // 3. Authorization Server Metadata (RFC 8414 / OpenID).
    let mut as_urls = well_known(&issuer, "oauth-authorization-server");
    as_urls.extend(well_known(&issuer, "openid-configuration"));
    as_urls.push(format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    ));
    let meta = as_urls.iter().find_map(|u| get_json(u, allow_loopback));
    let s = |k: &str| {
        meta.as_ref()
            .and_then(|m| m.get(k).and_then(Value::as_str))
            .map(String::from)
    };
    let base = issuer.trim_end_matches('/').to_string();
    let auth = AuthServer {
        authorization_endpoint: s("authorization_endpoint")
            .unwrap_or_else(|| format!("{base}/authorize")),
        token_endpoint: s("token_endpoint").unwrap_or_else(|| format!("{base}/token")),
        registration_endpoint: s("registration_endpoint")
            .or_else(|| meta.is_none().then(|| format!("{base}/register"))),
        scopes,
    };
    validate_oauth_url(&auth.authorization_endpoint, allow_loopback)?;
    validate_oauth_url(&auth.token_endpoint, allow_loopback)?;
    if let Some(reg) = &auth.registration_endpoint {
        validate_oauth_url(reg, allow_loopback)?;
    }
    Ok((auth, resource))
}

/// Dynamic Client Registration (RFC 7591) as a public client.
fn register(
    endpoint: &str,
    redirect: &str,
    allow_loopback: bool,
) -> Result<(String, Option<String>), String> {
    validate_oauth_url(endpoint, allow_loopback)?;
    let body = serde_json::json!({
        "client_name": "Nexonic AI",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let r = client()?
        .post(endpoint)
        .json(&body)
        .send()
        .map_err(|e| format!("Could not register with the sign-in server: {e}"))?;
    if !r.status().is_success() {
        return Err("This server does not let apps register themselves. Add your own client ID for it (from the service's developer console).".into());
    }
    let v: Value = r.json().map_err(|e| e.to_string())?;
    let id = v
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or("The sign-in server sent no client ID.")?;
    Ok((
        id.to_string(),
        v.get("client_secret")
            .and_then(Value::as_str)
            .map(String::from),
    ))
}

/// Pulls `code` and `state` from the redirect request line (`GET /callback?code=…&state=… HTTP/1.1`).
pub fn parse_callback(
    request_line: &str,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let path = request_line.split_whitespace().nth(1)?;
    if !path.starts_with("/callback") {
        return None;
    }
    let u = reqwest::Url::parse(&format!("http://127.0.0.1{path}")).ok()?;
    let get = |k: &str| {
        u.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
    };
    Some((get("code"), get("state"), get("error")))
}

fn respond(stream: &mut std::net::TcpStream, ok: bool) {
    let msg = if ok {
        "Signed in. You can close this window and go back to Nexonic AI."
    } else {
        "Sign-in did not finish. You can close this window and try again in Nexonic AI."
    };
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Nexonic AI</title><body style=\"font:16px system-ui;background:#0a0e24;color:#eef2ff;display:grid;place-items:center;height:100vh;margin:0\"><p>{msg}</p></body>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn token_request(
    endpoint: &str,
    form: &[(&str, &str)],
    allow_loopback: bool,
) -> Result<Value, String> {
    validate_oauth_url(endpoint, allow_loopback)?;
    let body: String = form
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&");
    let r = client()?
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .map_err(|e| format!("Could not reach the sign-in server: {e}"))?;
    let ok = r.status().is_success();
    let v: Value = r
        .json()
        .map_err(|_| "The sign-in server's answer could not be read.".to_string())?;
    if !ok || v.get("access_token").is_none() {
        let why = v
            .get("error_description")
            .or_else(|| v.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("refused");
        return Err(format!("Sign-in failed: {why}"));
    }
    Ok(v)
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn tokens_from(v: &Value, base: &TokenSet) -> TokenSet {
    TokenSet {
        access_token: v
            .get("access_token")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        refresh_token: v
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| base.refresh_token.clone()),
        expires_at: v
            .get("expires_in")
            .and_then(Value::as_u64)
            .map_or(0, |s| now() + s),
        ..base.clone()
    }
}

/// The whole browser sign-in. `own_client`: (id, secret) when the user brought one.
pub fn sign_in(
    id: &str,
    server_url: &str,
    own_client: Option<(String, Option<String>)>,
) -> Result<(), String> {
    let t = authorize(server_url, own_client, crate::computer::open_in_browser)?;
    save(id, &t)
}

/// Discovery, registration, the browser step (`open`), the loopback redirect and the
/// code exchange. Returns the tokens without storing them.
pub fn authorize(
    server_url: &str,
    own_client: Option<(String, Option<String>)>,
    open: impl Fn(&str) -> Result<(), String>,
) -> Result<TokenSet, String> {
    let allow_loopback = server_allows_loopback(server_url);
    let (auth, resource) = discover(server_url)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Could not open the sign-in return address: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let (client_id, client_secret) =
        match own_client {
            Some(c) => c,
            None => match &auth.registration_endpoint {
                Some(r) => register(r, &redirect, allow_loopback)?,
                None => return Err(
                    "This server needs your own client ID (from the service's developer console)."
                        .into(),
                ),
            },
        };
    let verifier = random_token()?;
    let state = random_token()?;
    let mut url = reqwest::Url::parse(&auth.authorization_endpoint).map_err(|e| e.to_string())?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("code_challenge", &challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("resource", &resource);
        if !auth.scopes.is_empty() {
            q.append_pair("scope", &auth.scopes.join(" "));
        }
    }
    open(url.as_str())?;

    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    let code = loop {
        if Instant::now() > deadline {
            return Err("Sign-in timed out. Try again.".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut line = String::new();
                let _ = BufReader::new((&stream).take(8192)).read_line(&mut line);
                match parse_callback(&line) {
                    Some((Some(code), Some(st), None)) if st == state => {
                        respond(&mut stream, true);
                        break code;
                    }
                    Some((_, _, Some(err))) => {
                        respond(&mut stream, false);
                        return Err(format!("Sign-in was cancelled ({err})."));
                    }
                    Some(_) => {
                        respond(&mut stream, false);
                        return Err("The sign-in reply did not match. Try again.".into());
                    }
                    None => {
                        let _ = write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150))
            }
            Err(e) => return Err(e.to_string()),
        }
    };

    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", client_id.as_str()),
        ("code_verifier", verifier.as_str()),
        ("resource", resource.as_str()),
    ];
    if let Some(sec) = client_secret.as_deref() {
        form.push(("client_secret", sec));
    }
    let v = token_request(&auth.token_endpoint, &form, allow_loopback)?;
    let base = TokenSet {
        access_token: String::new(),
        refresh_token: None,
        expires_at: 0,
        token_endpoint: auth.token_endpoint,
        client_id,
        client_secret,
        resource,
    };
    Ok(tokens_from(&v, &base))
}

fn save(id: &str, t: &TokenSet) -> Result<(), String> {
    save_provider_key(
        &slot(id),
        &serde_json::to_string(t).map_err(|e| e.to_string())?,
    )
}

pub fn signed_in(id: &str) -> bool {
    load_provider_key(&slot(id)).ok().flatten().is_some()
}

pub fn sign_out(id: &str) -> Result<(), String> {
    delete_provider_key(&slot(id))
}

/// A valid access token, refreshed when it is about to expire (or when `force`).
pub fn access_token(id: &str, force_refresh: bool) -> Result<String, String> {
    let raw =
        load_provider_key(&slot(id))?.ok_or("Not signed in. Press Sign in for this connection.")?;
    let t: TokenSet =
        serde_json::from_str(&raw).map_err(|_| "Sign in again for this connection.".to_string())?;
    let fresh = t.expires_at == 0 || t.expires_at > now() + 60;
    if fresh && !force_refresh {
        return Ok(t.access_token);
    }
    let Some(rt) = t.refresh_token.clone() else {
        if force_refresh {
            return Err("The sign-in expired. Press Sign in again.".into());
        }
        return Ok(t.access_token);
    };
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", rt.as_str()),
        ("client_id", t.client_id.as_str()),
        ("resource", t.resource.as_str()),
    ];
    if let Some(sec) = t.client_secret.as_deref() {
        form.push(("client_secret", sec));
    }
    let v = token_request(
        &t.token_endpoint,
        &form,
        server_allows_loopback(&t.resource),
    )
    .map_err(|_| "The sign-in expired. Press Sign in again.".to_string())?;
    let next = tokens_from(&v, &t);
    save(id, &next)?;
    Ok(next.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_example() {
        // RFC 7636 appendix B
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(b64url(b"hi?"), "aGk_");
        assert_eq!(b64url(b"f"), "Zg");
    }

    #[test]
    fn reads_the_resource_metadata_hint() {
        assert_eq!(
            resource_metadata_hint(
                r#"Bearer error="invalid_token", resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource""#
            ),
            Some("https://mcp.example.com/.well-known/oauth-protected-resource".into())
        );
        assert_eq!(resource_metadata_hint("Bearer realm=x"), None);
    }

    #[test]
    fn builds_well_known_addresses() {
        assert_eq!(
            well_known("https://mcp.example.com/v1/mcp", "oauth-protected-resource"),
            vec![
                "https://mcp.example.com/.well-known/oauth-protected-resource/v1/mcp".to_string(),
                "https://mcp.example.com/.well-known/oauth-protected-resource".to_string()
            ]
        );
        assert_eq!(
            well_known("https://auth.example.com", "oauth-authorization-server").len(),
            1
        );
    }

    #[test]
    fn parses_the_redirect() {
        let (code, state, err) =
            parse_callback("GET /callback?code=abc%2F1&state=xyz HTTP/1.1").unwrap();
        assert_eq!(
            (code.as_deref(), state.as_deref(), err),
            (Some("abc/1"), Some("xyz"), None)
        );
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1"), None);
        let (_, _, err) =
            parse_callback("GET /callback?error=access_denied&state=x HTTP/1.1").unwrap();
        assert_eq!(err.as_deref(), Some("access_denied"));
    }

    /// End to end against a fake OAuth + MCP server (Python): metadata discovery,
    /// dynamic registration, PKCE, the loopback redirect and the code exchange.
    #[cfg(unix)]
    #[test]
    fn signs_in_against_a_fake_server() {
        use std::process::{Command, Stdio};
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let script = r#"
import json, base64, hashlib, urllib.parse
from http.server import BaseHTTPRequestHandler, HTTPServer
codes = {}
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def j(self, code, obj, extra=None):
        b = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        for k, v in (extra or {}).items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(b)))
        self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        base = "http://127.0.0.1:%d" % self.server.server_port
        u = urllib.parse.urlparse(self.path); q = dict(urllib.parse.parse_qsl(u.query))
        if u.path == "/.well-known/oauth-protected-resource/mcp":
            return self.j(200, {"resource": base + "/mcp", "authorization_servers": [base], "scopes_supported": ["read"]})
        if u.path == "/.well-known/oauth-authorization-server":
            return self.j(200, {"issuer": base, "authorization_endpoint": base + "/authorize", "token_endpoint": base + "/token", "registration_endpoint": base + "/register"})
        if u.path == "/authorize":
            ok = q.get("client_id") == "cid-1" and q.get("code_challenge_method") == "S256" and q.get("resource") == base + "/mcp" and q.get("scope") == "read"
            if not ok: return self.j(400, {"error": "bad request"})
            codes["c1"] = q["code_challenge"]
            self.send_response(302)
            self.send_header("Location", q["redirect_uri"] + "?code=c1&state=" + urllib.parse.quote(q["state"]))
            self.send_header("Content-Length", "0")
            self.end_headers(); return
        self.j(404, {})
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0)); body = self.rfile.read(n).decode()
        if self.path == "/mcp":
            return self.j(401, {}, {"WWW-Authenticate": 'Bearer resource_metadata="http://127.0.0.1:%d/.well-known/oauth-protected-resource/mcp"' % self.server.server_port})
        if self.path == "/register":
            if json.loads(body).get("token_endpoint_auth_method") != "none": return self.j(400, {})
            return self.j(201, {"client_id": "cid-1"})
        if self.path == "/token":
            f = dict(urllib.parse.parse_qsl(body))
            ch = base64.urlsafe_b64encode(hashlib.sha256(f["code_verifier"].encode()).digest()).rstrip(b"=").decode()
            ok = f.get("grant_type") == "authorization_code" and codes.get(f.get("code")) == ch
            return self.j(200 if ok else 400, {"access_token": "at-1", "refresh_token": "rt-1", "expires_in": 3600} if ok else {"error": "invalid_grant"})
        self.j(404, {})
s = HTTPServer(("127.0.0.1", 0), H)
print(s.server_port, flush=True)
s.serve_forever()
"#;
        let mut child = Command::new("python3")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port: u16 = line.trim().parse().unwrap();
        let server = format!("http://127.0.0.1:{port}/mcp");
        let t = authorize(&server, None, |url| {
            // Stands in for the browser: follow the authorize redirect to the loopback.
            let u = url.to_string();
            std::thread::spawn(move || {
                let _ = reqwest::blocking::get(u);
            });
            Ok(())
        });
        let _ = child.kill();
        let _ = child.wait();
        let t = t.unwrap();
        assert_eq!(t.access_token, "at-1");
        assert_eq!(t.refresh_token.as_deref(), Some("rt-1"));
        assert_eq!(t.client_id, "cid-1");
        assert_eq!(t.resource, server);
        assert!(t.expires_at > now());
    }

    #[test]
    fn form_encodes() {
        assert_eq!(enc("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn rejects_ssrf_and_non_https_endpoints() {
        assert!(validate_oauth_url("https://auth.example.com/token", false).is_ok());
        assert!(validate_oauth_url("http://127.0.0.1:8080/token", false).is_err());
        assert!(validate_oauth_url("http://localhost:8080/token", false).is_err());
        assert!(validate_oauth_url("http://127.0.0.1:8080/token", true).is_ok());
        assert!(validate_oauth_url("https://169.254.169.254/latest", false).is_err());
        assert!(validate_oauth_url("https://10.0.0.1/token", false).is_err());
        assert!(validate_oauth_url("http://auth.example.com/token", false).is_err());
    }
}
