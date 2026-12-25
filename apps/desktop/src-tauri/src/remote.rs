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
//! final report, and can say yes or no to a step that waits, there and for long goals.
//!
//! Away from home it works over any VPN that reaches the computer (e.g. Tailscale), or through a
//! relay (M115, crates/relay): the computer keeps one request open there and the phone's messages
//! come in through it. They stay sealed end to end; the relay cannot read or change them.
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
    /// Address of the relay, "" without one.
    pub relay: String,
    /// The relay's own password, if it has one.
    pub relay_key: String,
    /// This computer's room there, and the secret that makes it ours.
    pub room: String,
    pub secret: String,
}

impl RemotePrefs {
    /// Where the phone finds this computer through the relay.
    fn link(&self) -> String {
        if self.relay.is_empty() {
            String::new()
        } else {
            format!("{}/r/{}", self.relay, self.room)
        }
    }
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
    /// The step that waits for a yes or no.
    pub ask: Option<String>,
    pub outcome: String,
    pub at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub relay: String,
    /// What the phone enters instead of the address when it is not on this network.
    pub relay_link: String,
    pub relay_on: bool,
    pub relay_note: String,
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
static RELAY_ON: AtomicBool = AtomicBool::new(false);
static RELAY_NOTE: Mutex<String> = Mutex::new(String::new());
/// Counts up when the relay settings change, so the old listener ends.
static RELAY_TURN: AtomicUsize = AtomicUsize::new(0);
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

fn store_prefs(state: &AppState, p: &RemotePrefs) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    crate::learn::store_kv(&mut m, PREFS_KEY, p)
}

/// Changes a task of the phone; false when it is not known any more.
pub fn update_task(id: &str, f: impl FnOnce(&mut RemoteTask)) -> bool {
    let mut g = TASKS.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut().and_then(|all| all.get_mut(id)) {
        Some(t) => {
            f(t);
            true
        }
        None => false,
    }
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
    let (status, out) = match (method.as_str(), path.as_str()) {
        ("GET", "/") => (200, json!({"app": "Nexonic AI", "v": 1})),
        ("POST", _) => answer(app, &path, &body),
        _ => (404, json!({"error": "not found"})),
    };
    reply(&mut stream, status, &out);
}

/// Answers one message from a phone, whether it came over the network here or through the relay.
fn answer(app: &AppHandle, path: &str, body: &[u8]) -> (u16, Value) {
    let req: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let done = match path {
        "/pair" => pair(app, &req),
        "/task" | "/status" | "/answer" | "/goals" | "/goal" | "/decide" => {
            from_device(app, path, &req)
        }
        _ => Err((404, "not found".into())),
    };
    done.map_or_else(|(s, e)| (s, json!({"error": e})), |v| (200, v))
}

type Said = Result<Value, (u16, String)>;

fn no(status: u16, why: &str) -> (u16, String) {
    (status, why.to_string())
}

/// Where this computer can be reached, sent along so the phone finds it after a change.
fn ways(state: &AppState) -> Value {
    let lan = local_addresses()
        .first()
        .map(|a| format!("http://{a}:{PORT}"))
        .unwrap_or_default();
    json!({"lan": lan, "relay": prefs(state).link()})
}

fn pair(app: &AppHandle, req: &Value) -> Said {
    let state = app.state::<AppState>();
    let mut guard = PAIRING.lock().unwrap_or_else(|e| e.into_inner());
    let p = guard
        .as_mut()
        .ok_or_else(|| no(403, "Pairing is not open on the computer."))?;
    if Instant::now() > p.until || p.tries >= 5 {
        *guard = None;
        return Err(no(
            403,
            "The code expired. Start pairing again on the computer.",
        ));
    }
    p.tries += 1;
    let hello = open(&p.key, "pair", req).map_err(|_| no(403, "That code is not right."))?;
    let name: String = hello
        .get("device")
        .and_then(Value::as_str)
        .unwrap_or("Phone")
        .chars()
        .take(40)
        .collect();
    let id_bytes = random_bytes::<9>().map_err(|e| (500, e))?;
    let key = random_bytes::<32>().map_err(|e| (500, e))?;
    let id = B64.encode(id_bytes).replace(['+', '/'], "x");
    save_provider_key(&device_slot(&id), &B64.encode(key))
        .map_err(|_| no(500, "Could not save the device key."))?;
    let mut list = devices(&state);
    list.push(Device {
        id: id.clone(),
        name,
        paired_at: now(),
        last_seen: now(),
    });
    store_devices(&state, &list).map_err(|_| no(500, "Could not save the phone."))?;
    let computer = crate::personalize::assistant_name(&state);
    let sealed = seal(
        &p.key,
        "pair",
        &json!({"device": id, "key": B64.encode(key), "computer": computer, "ways": ways(&state)}),
    );
    *guard = None;
    let _ = app.emit("remote-changed", ());
    sealed.map_err(|e| (500, e))
}

fn from_device(app: &AppHandle, path: &str, req: &Value) -> Said {
    let state = app.state::<AppState>();
    let dev = req.get("d").and_then(Value::as_str).unwrap_or("");
    let mut list = devices(&state);
    // A phone you removed stays out, also when its key could not be deleted.
    let key = list
        .iter()
        .any(|d| d.id == dev)
        .then(|| load_provider_key(&device_slot(dev)).ok().flatten())
        .flatten()
        .and_then(|k| key_from_b64(&k).ok())
        .ok_or_else(|| no(403, "This phone is not paired."))?;
    let msg = open(&key, dev, req).map_err(|_| no(403, "The message could not be opened."))?;
    // The sealed message says what it is for, so a relay cannot use it for something else.
    if msg.get("to").is_some_and(|to| to != path) {
        return Err(no(403, "The message was changed on the way."));
    }
    // The phone asks every few seconds while a task runs: once a minute is
    // enough for "last seen", without saving the memory file each time.
    if let Some(d) = list
        .iter_mut()
        .find(|d| d.id == dev && now().saturating_sub(d.last_seen) >= 60)
    {
        d.last_seen = now();
        let _ = store_devices(&state, &list);
    }
    // Everything that does something can be sent only once.
    if !matches!(path, "/status" | "/goals") {
        let nonce = req.get("n").and_then(Value::as_str).unwrap_or("");
        let ts = msg.get("ts").and_then(Value::as_u64).unwrap_or(0);
        if !fresh_task(nonce, ts, now()) {
            return Err(no(
                403,
                "That message is old or was already sent. Check the clocks match.",
            ));
        }
    }
    let mut out = act(app, path, dev, &msg)?;
    if let Some(o) = out.as_object_mut() {
        o.insert("ways".into(), ways(&state));
        // An answer belongs to one question, so nobody in between can hand out an old one.
        o.insert("re".into(), req["n"].clone());
    }
    seal(&key, dev, &out).map_err(|e| (500, e))
}

/// Starts a task that came from `dev`: in the orb, or without a window on a Nexo Home.
pub fn start(app: &AppHandle, dev: &str, what: &str) -> Result<String, String> {
    let id = format!(
        "t{}",
        B64.encode(random_bytes::<6>()?).replace(['+', '/'], "x")
    );
    let task = RemoteTask {
        id: id.clone(),
        text: what.to_string(),
        device: dev.to_string(),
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
    if crate::home::on() {
        crate::home::start_task(app, &id, what);
    } else {
        crate::mascot::emit_to_orb(app, "remote-task", json!({"id": id, "text": what}));
    }
    Ok(id)
}

pub fn task(id: &str) -> Option<RemoteTask> {
    let g = TASKS.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()?.get(id).cloned()
}

/// Yes or no to the step a task of `dev` waits for; false when it is not that step any more.
pub fn settle(app: &AppHandle, dev: &str, id: &str, ask: &str, yes: bool) -> bool {
    let mut mine = false;
    update_task(id, |t| {
        if t.device == dev && t.ask.as_deref() == Some(ask) {
            t.ask = None;
            t.state = "running".into();
            mine = true;
        }
    });
    if mine {
        if crate::home::on() {
            crate::home::answer(app, id, ask, yes);
        } else {
            let _ = app.emit("remote-answer", json!({"id": id, "ask": ask, "ok": yes}));
        }
    }
    mine
}

/// What a paired phone asked for.
fn act(app: &AppHandle, path: &str, dev: &str, msg: &Value) -> Said {
    let text = |k: &str, most: usize| -> String {
        let t = msg.get(k).and_then(Value::as_str).unwrap_or("").trim();
        t.chars().take(most).collect()
    };
    let yes = msg.get("ok").and_then(Value::as_bool).unwrap_or(false);
    match path {
        "/task" => {
            let what = text("text", 2000);
            if what.is_empty() {
                return Err(no(400, "empty task"));
            }
            let id = start(app, dev, &what).map_err(|e| (500, e))?;
            Ok(json!({"id": id}))
        }
        "/status" => {
            let t = task(&text("id", 40));
            Ok(match t {
                Some(t) if t.device == dev => serde_json::to_value(&t).unwrap_or(Value::Null),
                _ => json!({"state": "unknown"}),
            })
        }
        // Yes or no to the step a task waits for; only while it is still the same step.
        "/answer" => {
            if !settle(app, dev, &text("id", 40), &text("ask", 400), yes) {
                return Err(no(409, "That step does not wait any more."));
            }
            Ok(json!({"ok": true}))
        }
        "/goals" => Ok(json!({"view": crate::goals::goals_state(app.clone())})),
        "/goal" => {
            let what = text("what", 20);
            if what == "create" {
                crate::goals::create(app, &text("title", 80), &text("detail", 1500), 0, None, 0)
                    .map(|_| ())
            } else {
                crate::goals::control(app, &text("id", 60), &what)
            }
            .map_err(|e| (400, e))?;
            Ok(json!({"ok": true}))
        }
        // A step can take longer than the phone waits: its result shows in the goal.
        _ => {
            let app = app.clone();
            let (goal, ask, said) = (text("goal", 60), text("ask", 90), text("text", 600));
            std::thread::spawn(move || {
                let _ = crate::goals::decide(&app, &goal, &ask, yes, &said);
            });
            Ok(json!({"ok": true}))
        }
    }
}

// ---------- the relay ----------

/// Keeps one request open at the relay and answers what comes in, until the settings change.
fn relay_loop(app: AppHandle, p: RemotePrefs, turn: usize) {
    let mine = || RELAY_TURN.load(Ordering::Acquire) == turn && ENABLED.load(Ordering::Acquire);
    let note = |text: &str| {
        let ok = text.is_empty();
        if RELAY_ON.swap(ok, Ordering::AcqRel) != ok || !ok {
            *RELAY_NOTE.lock().unwrap_or_else(|e| e.into_inner()) = text.to_string();
            let _ = app.emit("remote-changed", ());
        }
    };
    let Ok(client) = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return;
    };
    let base = p.link();
    let mut pause = 2;
    while mine() {
        let got = client
            .post(format!("{base}/listen"))
            .bearer_auth(&p.secret)
            .header("x-relay-key", &p.relay_key)
            .body("")
            .send();
        let trouble = match got {
            Ok(r) if r.status().as_u16() == 204 => None,
            Ok(r) if r.status().is_success() => {
                let head = |k: &str| {
                    r.headers()
                        .get(k)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string()
                };
                let (id, path) = (head("x-id"), head("x-path"));
                match r.bytes() {
                    Ok(body) if body.len() <= MAX_BODY && !id.is_empty() => {
                        if let Some(guard) = try_acquire_conn() {
                            let (app, client, base) = (app.clone(), client.clone(), base.clone());
                            let secret = p.secret.clone();
                            std::thread::spawn(move || {
                                let _conn = guard;
                                let (status, out) = answer(&app, &path, &body);
                                let _ = client
                                    .post(format!("{base}/answer/{id}"))
                                    .bearer_auth(&secret)
                                    .header("x-status", status)
                                    .body(out.to_string())
                                    .send();
                            });
                        }
                        None
                    }
                    Ok(_) => Some("This address is not a Nexo relay.".to_string()),
                    Err(_) => None,
                }
            }
            Ok(r) => Some(match r.status().as_u16() {
                401 => "The relay did not accept the password.".into(),
                403 => "This room belongs to another computer. Save the relay again.".into(),
                s => format!("The relay answered {s}."),
            }),
            Err(e) if e.is_timeout() && !e.is_connect() => None,
            Err(_) => Some("The relay cannot be reached.".into()),
        };
        if !mine() {
            break;
        }
        match trouble {
            None => {
                note("");
                pause = 2;
            }
            Some(t) => {
                note(&t);
                let until = Instant::now() + Duration::from_secs(pause);
                while mine() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(500));
                }
                pause = (pause * 2).min(60);
            }
        }
    }
}

fn start_relay(app: &AppHandle) {
    let turn = RELAY_TURN.fetch_add(1, Ordering::AcqRel) + 1;
    RELAY_ON.store(false, Ordering::Release);
    RELAY_NOTE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let p = prefs(&app.state::<AppState>());
    if p.enabled && !p.relay.is_empty() {
        let app = app.clone();
        std::thread::spawn(move || relay_loop(app, p, turn));
    }
}

/// "relay.example.com" → "https://relay.example.com". Plain http only inside a private network.
fn relay_address(raw: &str) -> Result<String, String> {
    const HOW: &str = "Type the relay's address, like https://relay.example.com";
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return Ok(String::new());
    }
    let full = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let url = reqwest::Url::parse(&full).map_err(|_| HOW)?;
    let host = url.host_str().ok_or(HOW)?;
    let private = !crate::context::is_public_host(host);
    if !(url.scheme() == "https" || url.scheme() == "http" && private) {
        return Err("The relay needs an https:// address.".into());
    }
    if !url.username().is_empty() || url.query().is_some() || url.fragment().is_some() {
        return Err(HOW.into());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

/// Saves the relay ("" for none). A new address gets a new room.
#[tauri::command]
pub async fn remote_relay(
    app: AppHandle,
    address: String,
    password: String,
) -> Result<RemoteStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        set_relay(&app, &address, &password)?;
        // Long enough to say whether it worked.
        std::thread::sleep(Duration::from_millis(1500));
        Ok(status_now(&app.state::<AppState>()))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn set_relay(app: &AppHandle, address: &str, password: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut p = prefs(&state);
    let relay = relay_address(address)?;
    if relay != p.relay || p.room.is_empty() {
        p.room = normalize_code(&format!("{}{}", new_code()?, new_code()?));
        p.secret = B64.encode(random_bytes::<32>()?);
    }
    p.relay = relay;
    p.relay_key = password.trim().to_string();
    store_prefs(&state, &p)?;
    start_relay(app);
    Ok(())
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
    start_relay(app);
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
    let saved = prefs(state);
    RemoteStatus {
        enabled: saved.enabled,
        relay_link: saved.link(),
        relay: saved.relay,
        relay_on: RELAY_ON.load(Ordering::Acquire),
        relay_note: RELAY_NOTE.lock().unwrap_or_else(|e| e.into_inner()).clone(),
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
    let mut p = prefs(&state);
    p.enabled = enabled;
    store_prefs(&state, &p)?;
    ENABLED.store(enabled, Ordering::Release);
    if enabled {
        ensure_running(&app);
        std::thread::sleep(Duration::from_millis(250));
    } else {
        *PAIRING.lock().unwrap_or_else(|e| e.into_inner()) = None;
        start_relay(&app);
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
        open_pairing(PAIR_WINDOW)?;
        Ok(status_now(&state))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Makes a code a phone can pair with for `long`.
pub fn open_pairing(long: Duration) -> Result<String, String> {
    let code = new_code()?;
    *PAIRING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pairing {
        code: code.clone(),
        key: code_key(&code),
        until: Instant::now() + long,
        tries: 0,
    });
    Ok(code)
}

/// What the terminal of a Nexo Home shows.
pub fn overview(state: &AppState) -> (bool, Vec<String>) {
    let mut at = local_addresses();
    at.extend(Some(prefs(state).link()).filter(|l| !l.is_empty()));
    (devices(state).is_empty(), at)
}

pub fn switch_on(state: &AppState) -> Result<(), String> {
    let mut p = prefs(state);
    p.enabled = true;
    store_prefs(state, &p)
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
pub fn remote_report(
    id: String,
    state: String,
    steps: Vec<String>,
    outcome: String,
    ask: Option<String>,
) {
    update_task(&id, |t| {
        t.ask = ask
            .filter(|_| state == "waiting")
            .map(|a| a.chars().take(400).collect::<String>().trim().to_string());
        if matches!(state.as_str(), "running" | "waiting" | "done" | "failed") {
            t.state = state;
        }
        t.steps = steps
            .into_iter()
            .take(40)
            .map(|s| s.chars().take(160).collect())
            .collect();
        t.outcome = outcome.chars().take(4000).collect();
    });
}

// ---------- the phone side ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientPairing {
    pub host: String,
    /// The way through a relay, "" without one (M115).
    #[serde(default)]
    pub relay: String,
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

/// "192.168.1.5", "192.168.1.5:47800", "mac.tailnet.ts.net", or the link of a relay.
pub fn base_url(host: &str) -> Result<String, String> {
    if host.contains("/r/") {
        return relay_address(host);
    }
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

/// Sends a message to the first way that leads to the computer. Another way is tried only when
/// this one did not take the message, so nothing is done twice.
fn post(ways: &[String], path: &str, body: &Value) -> Result<Value, String> {
    let mut last = "Your computer cannot be reached.".to_string();
    for (i, way) in ways.iter().enumerate() {
        let more = i + 1 < ways.len();
        let c = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(if more { 2 } else { 12 }))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        let r = match c.post(format!("{way}{path}")).json(body).send() {
            Ok(r) => r,
            Err(e) if e.is_connect() => {
                last = "Your computer cannot be reached. Is it on, and online?".into();
                continue;
            }
            Err(_) => return Err("Your computer did not answer in time.".into()),
        };
        let status = r.status();
        // In another network the same address can be someone else's device.
        let Ok(v) = r.json::<Value>() else {
            last = "Something else answered at your computer's address.".into();
            continue;
        };
        if status.is_success() {
            return Ok(v);
        }
        last = v
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Your computer said no.")
            .to_string();
        // It was our computer, and it understood: asking again another way would only hide why.
        if !matches!(status.as_u16(), 403 | 404 | 503) {
            break;
        }
    }
    Err(last)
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
        let answer = post(std::slice::from_ref(&base), "/pair", &hello)?;
        let v = open(&key, "pair", &answer)?;
        let p = ClientPairing {
            relay: v["ways"]["relay"].as_str().unwrap_or("").to_string(),
            // Paired through the relay: at home the direct way is still the quicker one.
            host: match v["ways"]["lan"].as_str() {
                Some(lan) if base.contains("/r/") && !lan.is_empty() => lan.to_string(),
                _ => base,
            },
            device: v["device"].as_str().unwrap_or("").to_string(),
            key: v["key"].as_str().unwrap_or("").to_string(),
            computer: v["computer"].as_str().unwrap_or("Nexo").to_string(),
        };
        key_from_b64(&p.key)?;
        client_save(&p)?;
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

fn client_save(p: &ClientPairing) -> Result<(), String> {
    save_provider_key(
        CLIENT_SLOT,
        &serde_json::to_string(p).map_err(|e| e.to_string())?,
    )
}

fn client_call(path: &str, mut msg: Value) -> Result<Value, String> {
    let mut p = client_load().ok_or("Pair with your computer first.")?;
    let key = key_from_b64(&p.key)?;
    msg["ts"] = json!(now());
    msg["to"] = json!(path);
    let mut sealed = seal(&key, &p.device, &msg)?;
    sealed["d"] = Value::String(p.device.clone());
    let ways: Vec<String> = [&p.host, &p.relay]
        .into_iter()
        .filter(|w| !w.is_empty())
        .cloned()
        .collect();
    let out = open(&key, &p.device, &post(&ways, path, &sealed)?)?;
    if out["re"].is_string() && out["re"] != sealed["n"] {
        return Err("That answer belongs to another message.".into());
    }
    // The computer says where it can be found; remember when that changed.
    let relay = out["ways"]["relay"]
        .as_str()
        .unwrap_or(&p.relay)
        .to_string();
    let lan = match out["ways"]["lan"].as_str() {
        // A name or VPN address typed by the user stays.
        Some(l) if !l.is_empty() && is_lan(&p.host) => l.to_string(),
        _ => p.host.clone(),
    };
    if relay != p.relay || lan != p.host {
        (p.relay, p.host) = (relay, lan);
        let _ = client_save(&p);
    }
    Ok(out)
}

/// "http://192.168.1.5:47800": an address the router gave, which can change.
fn is_lan(base: &str) -> bool {
    base.strip_prefix("http://")
        .and_then(|h| h.strip_suffix(&format!(":{PORT}")))
        .and_then(|h| h.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| ip.is_private())
}

async fn client(path: &'static str, msg: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || client_call(path, msg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn remote_client_send(text: String) -> Result<String, String> {
    client("/task", json!({"text": text})).await?["id"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "Your computer did not accept the task.".to_string())
}

#[tauri::command]
pub async fn remote_client_status(id: String) -> Result<Value, String> {
    client("/status", json!({"id": id})).await
}

/// Yes or no to the step a task waits for.
#[tauri::command]
pub async fn remote_client_answer(id: String, ask: String, ok: bool) -> Result<(), String> {
    client("/answer", json!({"id": id, "ask": ask, "ok": ok}))
        .await
        .map(|_| ())
}

#[tauri::command]
pub async fn remote_client_goals() -> Result<Value, String> {
    client("/goals", json!({}))
        .await
        .map(|mut v| v["view"].take())
}

/// "create" (title, detail), "pause", "resume", "now" or "delete" a goal on the computer.
#[tauri::command]
pub async fn remote_client_goal(
    what: String,
    id: String,
    title: String,
    detail: String,
) -> Result<(), String> {
    client(
        "/goal",
        json!({"what": what, "id": id, "title": title, "detail": detail}),
    )
    .await
    .map(|_| ())
}

#[tauri::command]
pub async fn remote_client_decide(
    goal: String,
    ask: String,
    ok: bool,
    text: String,
) -> Result<(), String> {
    client(
        "/decide",
        json!({"goal": goal, "ask": ask, "ok": ok, "text": text}),
    )
    .await
    .map(|_| ())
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
        assert_eq!(
            base_url(" https://relay.example.com/r/ABCDEFGH2345 ").unwrap(),
            "https://relay.example.com/r/ABCDEFGH2345"
        );
        assert!(base_url("http://relay.example.com/r/ABCDEFGH2345").is_err());
        assert!(is_lan("http://192.168.1.5:47800"));
        assert!(!is_lan("http://100.101.1.5:47800") && !is_lan("http://mac.ts.net:47800"));
    }

    #[test]
    fn a_relay_needs_https_unless_it_is_at_home() {
        assert_eq!(
            relay_address("relay.example.com/").unwrap(),
            "https://relay.example.com"
        );
        assert_eq!(
            relay_address("http://192.168.1.9:8080").unwrap(),
            "http://192.168.1.9:8080"
        );
        assert_eq!(relay_address("  ").unwrap(), "");
        for bad in [
            "http://relay.example.com",
            "https://me:pw@relay.example.com",
            "https://relay.example.com/?x=1",
            "ftp://relay.example.com",
        ] {
            assert!(relay_address(bad).is_err(), "{bad}");
        }
    }
}
