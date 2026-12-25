//! Nexo on your phone (M108): ask from your phone, your computer does the task.
//!
//! **On the computer** (Settings › Phone, off by default) a small server listens
//! on the local network (port 47800). Pairing: the computer shows a one-time code
//! (12 letters/digits, valid 2 minutes, 5 tries). The phone sends a greeting
//! sealed with a key derived from the code (PBKDF2-HMAC-SHA256, 100,000 rounds);
//! the computer answers with a fresh random 256-bit device key, sealed the same
//! way. From then on every message both ways is sealed with AES-256-GCM under
//! that device key (random nonce, device id as associated data), so nothing on
//! the network can read or forge tasks. Device keys live in the OS keychain;
//! removing a phone deletes its key.
//!
//! A task from the phone appears in the orb ("From your phone: …") and runs like
//! any request — Agent mode, Auto-review, approvals for anything high-impact
//! (those wait for you at the computer). The phone shows live steps and the
//! final report. Away from home it works over any VPN that reaches the computer
//! (e.g. Tailscale).
//!
//! **On the phone** (the Android app, Settings › Send tasks to my computer): enter
//! the computer's address and the code once, then ask.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};
use crate::AppState;

pub const PORT: u16 = 47800;
const PREFS_KEY: &str = "remote.prefs";
const DEVICES_KEY: &str = "remote.devices";
const CLIENT_SLOT: &str = "remote-client";
const PAIR_WINDOW: Duration = Duration::from_secs(120);
const PBKDF2_ROUNDS: u32 = 100_000;
const MAX_BODY: usize = 64 * 1024;
const MAX_HEADER_LINE: usize = 8 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_CONNS: usize = 32;
const MAX_SEEN_NONCES: usize = 4096;
/// How long a task's report can still be asked for.
const TASK_KEEP_SECS: u64 = 24 * 60 * 60;
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

// ---------- crypto ----------

pub fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| "No secure random source.".to_string())?;
    Ok(b)
}

/// 12 characters from an unambiguous alphabet, shown as XXXX-XXXX-XXXX.
pub fn new_code() -> Result<String, String> {
    let r = random_bytes::<12>()?;
    let s: String = r
        .iter()
        .map(|b| CODE_ALPHABET[(*b as usize) % CODE_ALPHABET.len()] as char)
        .collect();
    Ok(format!("{}-{}-{}", &s[0..4], &s[4..8], &s[8..12]))
}

pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The pairing key for a code (slow on purpose, so a recorded pairing can't be guessed).
pub fn code_key(code: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(PBKDF2_ROUNDS).unwrap_or(std::num::NonZeroU32::MIN),
        b"nexonic-ai/pair/v1",
        normalize_code(code).as_bytes(),
        &mut out,
    );
    out
}

/// `{"n": nonce, "c": ciphertext}` sealed with AES-256-GCM; `aad` binds it to a device.
pub fn seal(key: &[u8; 32], aad: &str, plain: &Value) -> Result<Value, String> {
    let k = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| "bad key")?);
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let mut buf = serde_json::to_vec(plain).map_err(|e| e.to_string())?;
    k.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::from(aad.as_bytes()),
        &mut buf,
    )
    .map_err(|_| "Could not seal the message.".to_string())?;
    Ok(json!({"n": B64.encode(nonce_bytes), "c": B64.encode(buf)}))
}

pub fn open(key: &[u8; 32], aad: &str, sealed: &Value) -> Result<Value, String> {
    let bad = || "The message could not be opened (wrong key or changed on the way).".to_string();
    let n = B64
        .decode(sealed.get("n").and_then(Value::as_str).ok_or_else(bad)?)
        .map_err(|_| bad())?;
    let mut c = B64
        .decode(sealed.get("c").and_then(Value::as_str).ok_or_else(bad)?)
        .map_err(|_| bad())?;
    let nonce: [u8; NONCE_LEN] = n.try_into().map_err(|_| bad())?;
    let k = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| bad())?);
    let plain = k
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad.as_bytes()),
            &mut c,
        )
        .map_err(|_| bad())?;
    serde_json::from_slice(plain).map_err(|_| bad())
}

fn key_from_b64(s: &str) -> Result<[u8; 32], String> {
    B64.decode(s.trim())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| "Bad device key.".to_string())
}

// ---------- the computer side ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemotePrefs {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired_at: u64,
    pub last_seen: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTask {
    pub id: String,
    pub text: String,
    pub device: String,
    /// "running" | "waiting" | "done" | "failed"
    pub state: String,
    pub steps: Vec<String>,
    pub outcome: String,
    pub at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub addresses: Vec<String>,
    pub port: u16,
    pub devices: Vec<Device>,
    /// The pairing code while pairing is open.
    pub code: Option<String>,
    pub code_seconds_left: u64,
    pub note: String,
}

struct Pairing {
    code: String,
    key: [u8; 32],
    until: Instant,
    tries: u32,
}

static PAIRING: Mutex<Option<Pairing>> = Mutex::new(None);
static TASKS: Mutex<Option<HashMap<String, RemoteTask>>> = Mutex::new(None);
static RUNNING: Mutex<bool> = Mutex::new(false);
static ENABLED: AtomicBool = AtomicBool::new(false);
static ACTIVE_CONNS: AtomicUsize = AtomicUsize::new(0);
static NOTE: Mutex<String> = Mutex::new(String::new());
/// Nonces of recent tasks, so a recorded task can't be sent again.
static SEEN: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// A task is fresh: sent within 2 minutes and not seen before.
pub fn fresh_task(nonce: &str, ts: u64, now: u64) -> bool {
    if now.abs_diff(ts) > 120 {
        return false;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.retain(|(_, at)| now.saturating_sub(*at) < 300);
    if seen.iter().any(|(n, _)| n == nonce) {
        return false;
    }
    if seen.len() >= MAX_SEEN_NONCES {
        seen.remove(0);
    }
    seen.push((nonce.to_string(), now));
    true
}

fn prefs(state: &AppState) -> RemotePrefs {
    state
        .memory
        .lock()
        .ok()
        .map(|m| crate::learn::load_kv(&m, PREFS_KEY))
        .unwrap_or_default()
}

fn devices(state: &AppState) -> Vec<Device> {
    state
        .memory
        .lock()
        .ok()
        .map(|m| crate::learn::load_kv(&m, DEVICES_KEY))
        .unwrap_or_default()
}

fn store_devices(state: &AppState, list: &[Device]) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    crate::learn::store_kv(&mut m, DEVICES_KEY, &list.to_vec())
}

fn device_slot(id: &str) -> String {
    format!("remote-device-{id}")
}

/// This computer's address on the local network (no packet is sent).
pub fn local_addresses() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if s.connect("192.0.2.1:80").is_ok() {
            if let Ok(a) = s.local_addr() {
                if !a.ip().is_loopback() && !a.ip().is_unspecified() {
                    out.push(a.ip().to_string());
                }
            }
        }
    }
    out
}

fn now() -> u64 {
    crate::now_secs()
}

fn reply(stream: &mut TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let reason = if status == 200 { "OK" } else { "Error" };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn read_bounded_line(r: &mut impl BufRead, max: usize) -> Result<String, String> {
    let mut line = String::new();
    let n = r
        .take((max + 1) as u64)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if n > max || line.len() > max {
        return Err("header too large".into());
    }
    Ok(line)
}

/// Reads one HTTP request: (method, path, body).
fn read_request(stream: &TcpStream) -> Result<(String, String, Vec<u8>), String> {
    let mut r = BufReader::new(stream);
    let line = read_bounded_line(&mut r, MAX_HEADER_LINE)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut len = 0usize;
    let mut count = 0usize;
    loop {
        count += 1;
        if count > MAX_HEADERS {
            return Err("too many headers".into());
        }
        let h = read_bounded_line(&mut r, MAX_HEADER_LINE)?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if len > MAX_BODY {
        return Err("too large".into());
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok((method, path, body))
}

fn handle(app: &AppHandle, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok((method, path, body)) = read_request(&stream) else {
        return;
    };
    let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let state = app.state::<AppState>();
    if method == "GET" && path == "/" {
        return reply(&mut stream, 200, &json!({"app": "Nexonic AI", "v": 1}));
    }
    if method != "POST" {
        return reply(&mut stream, 404, &json!({"error": "not found"}));
    }
    match path.as_str() {
        "/pair" => {
            let mut guard = PAIRING.lock().unwrap_or_else(|e| e.into_inner());
            let Some(p) = guard.as_mut() else {
                return reply(
                    &mut stream,
                    403,
                    &json!({"error": "Pairing is not open on the computer."}),
                );
            };
            if Instant::now() > p.until || p.tries >= 5 {
                *guard = None;
                return reply(
                    &mut stream,
                    403,
                    &json!({"error": "The code expired. Start pairing again on the computer."}),
                );
            }
            p.tries += 1;
            let Ok(hello) = open(&p.key, "pair", &req) else {
                return reply(
                    &mut stream,
                    403,
                    &json!({"error": "That code is not right."}),
                );
            };
            let name: String = hello
                .get("device")
                .and_then(Value::as_str)
                .unwrap_or("Phone")
                .chars()
                .take(40)
                .collect();
            let (Ok(id_bytes), Ok(key)) = (random_bytes::<9>(), random_bytes::<32>()) else {
                return reply(&mut stream, 500, &json!({"error": "no randomness"}));
            };
            let id = B64.encode(id_bytes).replace(['+', '/'], "x");
            if save_provider_key(&device_slot(&id), &B64.encode(key)).is_err() {
                return reply(
                    &mut stream,
                    500,
                    &json!({"error": "Could not save the device key."}),
                );
            }
            let mut list = devices(&state);
            list.push(Device {
                id: id.clone(),
                name,
                paired_at: now(),
                last_seen: now(),
            });
            let _ = store_devices(&state, &list);
            let computer = crate::personalize::assistant_name(&state);
            let answer = seal(
                &p.key,
                "pair",
                &json!({"device": id, "key": B64.encode(key), "computer": computer}),
            );
            *guard = None;
            let _ = app.emit("remote-changed", ());
            match answer {
                Ok(a) => reply(&mut stream, 200, &a),
                Err(e) => reply(&mut stream, 500, &json!({"error": e})),
            }
        }
        "/task" | "/status" => {
            let dev = req
                .get("d")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(key) = load_provider_key(&device_slot(&dev))
                .ok()
                .flatten()
                .and_then(|k| key_from_b64(&k).ok())
            else {
                return reply(
                    &mut stream,
                    403,
                    &json!({"error": "This phone is not paired."}),
                );
            };
            let Ok(msg) = open(&key, &dev, &req) else {
                return reply(
                    &mut stream,
                    403,
                    &json!({"error": "The message could not be opened."}),
                );
            };
            // The phone asks every few seconds while a task runs: once a minute is
            // enough for "last seen", without saving the memory file each time.
            let mut list = devices(&state);
            if let Some(d) = list
                .iter_mut()
                .find(|d| d.id == dev && now().saturating_sub(d.last_seen) >= 60)
            {
                d.last_seen = now();
                let _ = store_devices(&state, &list);
            }
            let out = if path == "/task" {
                let nonce = req.get("n").and_then(Value::as_str).unwrap_or("");
                let ts = msg.get("ts").and_then(Value::as_u64).unwrap_or(0);
                if !fresh_task(nonce, ts, now()) {
                    return reply(
                        &mut stream,
                        403,
                        &json!({"error": "That task is old or was already sent. Check the clocks match."}),
                    );
                }
                let text: String = msg
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(2000)
                    .collect();
                if text.is_empty() {
                    return reply(&mut stream, 400, &json!({"error": "empty task"}));
                }
                let id = format!(
                    "t{}",
                    B64.encode(random_bytes::<6>().unwrap_or_default())
                        .replace(['+', '/'], "x")
                );
                let task = RemoteTask {
                    id: id.clone(),
                    text: text.clone(),
                    device: dev.clone(),
                    state: "running".into(),
                    at: now(),
                    ..Default::default()
                };
                {
                    let mut g = TASKS.lock().unwrap_or_else(|e| e.into_inner());
                    let all = g.get_or_insert_with(HashMap::new);
                    all.retain(|_, t| now().saturating_sub(t.at) < TASK_KEEP_SECS);
                    all.insert(id.clone(), task);
                }
                crate::mascot::emit_to_orb(app, "remote-task", json!({"id": id, "text": text}));
                json!({"id": id})
            } else {
                let id = msg.get("id").and_then(Value::as_str).unwrap_or("");
                let t = TASKS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|m| m.get(id).cloned());
                match t {
                    Some(t) if t.device == dev => serde_json::to_value(&t).unwrap_or(Value::Null),
                    _ => json!({"state": "unknown"}),
                }
            };
            match seal(&key, &dev, &out) {
                Ok(s) => reply(&mut stream, 200, &s),
                Err(e) => reply(&mut stream, 500, &json!({"error": e})),
            }
        }
        _ => reply(&mut stream, 404, &json!({"error": "not found"})),
    }
}

struct ConnGuard;
impl Drop for ConnGuard {
    fn drop(&mut self) {
        ACTIVE_CONNS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_conn() -> Option<ConnGuard> {
    let mut cur = ACTIVE_CONNS.load(Ordering::Acquire);
    while cur < MAX_CONNS {
        match ACTIVE_CONNS.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => return Some(ConnGuard),
            Err(next) => cur = next,
        }
    }
    None
}

/// Starts the server once, if turned on (at launch and when switched on).
pub fn ensure_running(app: &AppHandle) {
    let on = prefs(&app.state::<AppState>()).enabled;
    ENABLED.store(on, Ordering::Release);
    if !on {
        return;
    }
    {
        let mut r = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if *r {
            return;
        }
        *r = true;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => l,
            Err(e) => {
                *NOTE.lock().unwrap_or_else(|e| e.into_inner()) =
                    format!("Could not listen on port {PORT}: {e}");
                *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = false;
                return;
            }
        };
        *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = String::new();
        let _ = listener.set_nonblocking(true);
        loop {
            if !ENABLED.load(Ordering::Acquire) {
                break;
            }
            match listener.accept() {
                Ok((mut s, _)) => {
                    let Some(_guard) = try_acquire_conn() else {
                        reply(&mut s, 503, &json!({"error": "busy"}));
                        continue;
                    };
                    let _ = s.set_nonblocking(false);
                    let app2 = app.clone();
                    std::thread::spawn(move || {
                        let _conn = _guard;
                        handle(&app2, s);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(200))
                }
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = false;
    });
}

fn status_now(state: &AppState) -> RemoteStatus {
    let p = PAIRING.lock().unwrap_or_else(|e| e.into_inner());
    let (code, left) = match p.as_ref() {
        Some(p) if Instant::now() < p.until && p.tries < 5 => (
            Some(p.code.clone()),
            p.until.saturating_duration_since(Instant::now()).as_secs(),
        ),
        _ => (None, 0),
    };
    RemoteStatus {
        enabled: prefs(state).enabled,
        running: *RUNNING.lock().unwrap_or_else(|e| e.into_inner()),
        addresses: local_addresses(),
        port: PORT,
        devices: devices(state),
        code,
        code_seconds_left: left,
        note: NOTE.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

#[tauri::command]
pub fn remote_status(state: State<'_, AppState>) -> RemoteStatus {
    status_now(&state)
}

#[tauri::command]
pub fn remote_set(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<RemoteStatus, String> {
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        crate::learn::store_kv(&mut m, PREFS_KEY, &RemotePrefs { enabled })?;
    }
    ENABLED.store(enabled, Ordering::Release);
    if enabled {
        ensure_running(&app);
        std::thread::sleep(Duration::from_millis(250));
    } else {
        *PAIRING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(status_now(&state))
}

/// Opens pairing for 2 minutes and returns the code to type on the phone.
#[tauri::command]
pub async fn remote_pair_start(app: AppHandle) -> Result<RemoteStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !prefs(&state).enabled {
            return Err("Turn on “Let my phone send tasks” first.".to_string());
        }
        let code = new_code()?;
        let key = code_key(&code);
        *PAIRING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pairing {
            code,
            key,
            until: Instant::now() + PAIR_WINDOW,
            tries: 0,
        });
        Ok(status_now(&state))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn remote_forget(state: State<'_, AppState>, id: String) -> Result<RemoteStatus, String> {
    let _ = delete_provider_key(&device_slot(&id));
    let mut list = devices(&state);
    list.retain(|d| d.id != id);
    store_devices(&state, &list)?;
    Ok(status_now(&state))
}

/// The orb reports how a phone's task is going (steps, waiting, done) and its outcome.
#[tauri::command]
pub fn remote_report(id: String, state: String, steps: Vec<String>, outcome: String) {
    let mut g = TASKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = g.get_or_insert_with(HashMap::new).get_mut(&id) {
        if matches!(state.as_str(), "running" | "waiting" | "done" | "failed") {
            t.state = state;
        }
        t.steps = steps
            .into_iter()
            .take(40)
            .map(|s| s.chars().take(160).collect())
            .collect();
        t.outcome = outcome.chars().take(4000).collect();
    }
}

// ---------- the phone side ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientPairing {
    pub host: String,
    pub device: String,
    pub key: String,
    pub computer: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub paired: bool,
    pub host: String,
    pub computer: String,
}

fn client_load() -> Option<ClientPairing> {
    load_provider_key(CLIENT_SLOT)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// "192.168.1.5" or "192.168.1.5:47800" or "mac.tailnet.ts.net".
pub fn base_url(host: &str) -> Result<String, String> {
    let h = host
        .trim()
        .trim_start_matches("http://")
        .trim_end_matches('/');
    if h.is_empty() || h.contains(['/', ' ', '@']) {
        return Err("Type the computer's address, like 192.168.1.5".into());
    }
    Ok(if h.contains(':') {
        format!("http://{h}")
    } else {
        format!("http://{h}:{PORT}")
    })
}

fn post(url: &str, body: &Value) -> Result<Value, String> {
    let c = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let r = c
        .post(url)
        .json(body)
        .send()
        .map_err(|e| format!("Could not reach your computer: {e}"))?;
    let ok = r.status().is_success();
    let v: Value = r
        .json()
        .map_err(|_| "Your computer gave no answer.".to_string())?;
    if !ok {
        return Err(v
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Your computer said no.")
            .to_string());
    }
    Ok(v)
}

#[tauri::command]
pub async fn remote_client_pair(
    host: String,
    code: String,
    device_name: Option<String>,
) -> Result<ClientInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let base = base_url(&host)?;
        let key = code_key(&code);
        let hello = seal(
            &key,
            "pair",
            &json!({"device": device_name.unwrap_or_else(|| "Phone".into())}),
        )?;
        let answer = post(&format!("{base}/pair"), &hello)?;
        let v = open(&key, "pair", &answer)?;
        let p = ClientPairing {
            host: base,
            device: v["device"].as_str().unwrap_or("").to_string(),
            key: v["key"].as_str().unwrap_or("").to_string(),
            computer: v["computer"].as_str().unwrap_or("Nexo").to_string(),
        };
        key_from_b64(&p.key)?;
        save_provider_key(
            CLIENT_SLOT,
            &serde_json::to_string(&p).map_err(|e| e.to_string())?,
        )?;
        Ok(ClientInfo {
            paired: true,
            host: p.host,
            computer: p.computer,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn remote_client_info() -> ClientInfo {
    match client_load() {
        Some(p) => ClientInfo {
            paired: true,
            host: p.host,
            computer: p.computer,
        },
        None => ClientInfo {
            paired: false,
            host: String::new(),
            computer: String::new(),
        },
    }
}

#[tauri::command]
pub fn remote_client_forget() -> Result<(), String> {
    delete_provider_key(CLIENT_SLOT)
}

fn client_call(path: &str, msg: Value) -> Result<Value, String> {
    let p = client_load().ok_or("Pair with your computer first.")?;
    let key = key_from_b64(&p.key)?;
    let mut sealed = seal(&key, &p.device, &msg)?;
    sealed["d"] = Value::String(p.device.clone());
    let answer = post(&format!("{}{path}", p.host), &sealed)?;
    open(&key, &p.device, &answer)
}

#[tauri::command]
pub async fn remote_client_send(text: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let v = client_call("/task", json!({"text": text, "ts": crate::now_secs()}))?;
        v["id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| "Your computer did not accept the task.".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn remote_client_status(id: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || client_call("/status", json!({"id": id})))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_long_and_unambiguous() {
        let c = new_code().unwrap();
        assert_eq!(c.len(), 14);
        assert!(normalize_code(&c)
            .chars()
            .all(|ch| CODE_ALPHABET.contains(&(ch as u8))));
        assert_eq!(normalize_code("abcd-efgh 2345"), "ABCDEFGH2345");
    }

    #[test]
    fn sealed_messages_round_trip_and_resist_tampering() {
        let key = random_bytes::<32>().unwrap();
        let s = seal(&key, "dev1", &json!({"text": "turn on dark mode"})).unwrap();
        assert_eq!(open(&key, "dev1", &s).unwrap()["text"], "turn on dark mode");
        // another device id (associated data) or key can't open it
        assert!(open(&key, "dev2", &s).is_err());
        assert!(open(&random_bytes::<32>().unwrap(), "dev1", &s).is_err());
        // a changed byte is rejected
        let mut c = B64.decode(s["c"].as_str().unwrap()).unwrap();
        c[0] ^= 1;
        let bad = json!({"n": s["n"], "c": B64.encode(c)});
        assert!(open(&key, "dev1", &bad).is_err());
        // the same code gives the same pairing key, regardless of dashes or case
        assert_eq!(code_key("ABCD-EFGH-2345"), code_key("abcdefgh2345"));
        assert_ne!(code_key("ABCD-EFGH-2345"), code_key("ABCD-EFGH-2346"));
    }

    #[test]
    fn old_or_repeated_tasks_are_refused() {
        assert!(fresh_task("n-a", 1_000, 1_010));
        assert!(!fresh_task("n-a", 1_000, 1_011), "replayed");
        assert!(!fresh_task("n-b", 1_000, 1_200), "too old");
        assert!(!fresh_task("n-c", 2_000, 1_000), "from the future");
        assert!(
            !fresh_task("n-overflow", u64::MAX, 1_000),
            "extreme timestamp"
        );
    }

    #[test]
    fn builds_the_computer_address() {
        assert_eq!(base_url("192.168.1.5").unwrap(), "http://192.168.1.5:47800");
        assert_eq!(
            base_url("mac.tail.ts.net:5000").unwrap(),
            "http://mac.tail.ts.net:5000"
        );
        assert!(base_url("a b").is_err());
        assert!(base_url("evil.com/x").is_err());
    }
}
