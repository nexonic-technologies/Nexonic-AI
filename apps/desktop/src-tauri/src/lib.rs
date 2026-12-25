//! Nexonic AI desktop core: typed commands the interface calls over Tauri IPC.
//!
//! Everything returned here is real state: detected hardware, the live
//! permission set and the encrypted SQLite memory store. Nothing is hardcoded or
//! simulated.

mod agent;
mod ambient;
mod appctl;
mod apps;
mod background;
mod brain;
mod brain_download;
mod briefing;
mod browse;
mod calendars;
mod chats;
mod clipboard;
mod cognition;
mod computer;
mod context;
mod custom;
mod desk;
mod eval;
mod fileops;
mod finetune;
mod goals;
mod hands;
mod hardening;
mod home;
mod ideas;
mod inbox;
mod keychain;
mod knowledge;
mod learn;
mod licensing;
mod listen;
#[cfg(target_os = "windows")]
mod listen_windows;
mod mail;
mod mascot;
mod mcp;
mod mcp_oauth;
mod office;
mod parallel;
mod personalize;
mod pointer;
mod proactive;
mod recall;
mod reminders;
mod remote;
mod research;
mod rules;
mod see;
mod sensors;
mod skills;
mod spaces;
#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
mod speech_prep;
mod supertonic;
mod telegram;
mod tools;
mod triggers;
mod undo;
mod updater;
mod vault;
mod voice;
mod wake;
mod web;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use nexonic_memory_engine::persist::{generate_key, PersistentMemory};
use nexonic_memory_engine::{AgentId, Domain, Kind, Memory, MemoryId, NewMemory, Reader};
use nexonic_model_router::{
    fetch_openrouter_catalogue, ChatMessage, CompletionResult, ModelEntry, ModelRouter,
    OpenRouterHttpTransport, RouterConfig,
};
use nexonic_permissions::{Actor, Capability, Permissions, Scope};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

/// Shared application state behind the IPC boundary.
pub struct AppState {
    permissions: Mutex<Permissions>,
    memory: Mutex<PersistentMemory>,
    router: Mutex<ModelRouter>,
    persistent: bool,
    pub(crate) db_path: Option<PathBuf>,
    /// Why the encrypted on-disk store could not be opened, if it failed.
    /// The app then runs on a temporary in-memory store and says so.
    storage_error: Option<String>,
}

fn router_from_memory(mem: &PersistentMemory) -> ModelRouter {
    let allow_paid = mem
        .get_value("router.allow_paid")
        .ok()
        .flatten()
        .is_some_and(|v| v == "true");
    let preferred_model = mem
        .get_value("router.preferred_model")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    ModelRouter::new(RouterConfig {
        allow_paid,
        preferred_model,
        ..RouterConfig::default()
    })
}

impl AppState {
    pub fn open_persistent(path: &Path, key: &[u8; 32]) -> Result<Self, String> {
        let mem = PersistentMemory::open(path, key).map_err(|e| e.to_string())?;
        let router = router_from_memory(&mem);
        Ok(Self {
            permissions: Mutex::new(kept_permissions(&mem)),
            memory: Mutex::new(mem),
            router: Mutex::new(router),
            persistent: true,
            db_path: Some(path.to_path_buf()),
            storage_error: None,
        })
    }

    pub fn in_memory_for_tests() -> Result<Self, String> {
        let key = generate_key();
        let mem = PersistentMemory::open_in_memory(&key).map_err(|e| e.to_string())?;
        Ok(Self {
            permissions: Mutex::new(Permissions::new()),
            memory: Mutex::new(mem),
            router: Mutex::new(ModelRouter::default()),
            persistent: false,
            db_path: None,
            storage_error: None,
        })
    }

    /// Opens the encrypted store; if the Keychain or the database refuses
    /// (denied Keychain prompt, missing key for an existing database, …) the
    /// app still starts on a temporary in-memory store instead of crashing.
    /// The existing database file is never modified or replaced.
    pub fn open_or_fallback(path: &Path) -> Self {
        let opened =
            keychain::load_or_create_key().and_then(|key| Self::open_persistent(path, &key));
        match opened {
            Ok(st) => st,
            Err(err) => {
                eprintln!("[nexonic] encrypted memory unavailable, using a temporary store: {err}");
                let key = generate_key();
                let mem = PersistentMemory::open_in_memory(&key)
                    .expect("in-memory store cannot fail to open");
                Self {
                    permissions: Mutex::new(Permissions::new()),
                    memory: Mutex::new(mem),
                    router: Mutex::new(ModelRouter::default()),
                    persistent: false,
                    db_path: None,
                    storage_error: Some(err),
                }
            }
        }
    }

    pub fn is_persistent(&self) -> bool {
        self.persistent
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    pub fn storage_error(&self) -> Option<&str> {
        self.storage_error.as_deref()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    /// e.g. "Apple M5" as reported by the CPU brand string.
    pub chip: String,
    pub cpu_cores: usize,
    pub memory_bytes: u64,
    pub os_name: String,
    pub os_version: String,
    pub arch: String,
    pub app_version: String,
}

pub fn detect_system() -> SystemInfo {
    let (chip, cpu_cores, memory_bytes) = match sysinfo::System::new() {
        Ok(mut sys) => {
            sys.refresh_cpu_all();
            sys.refresh_memory();
            let chip = sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "Unknown processor".into());
            (chip, sys.cpus().len(), sys.total_memory())
        }
        Err(_) => ("Unknown processor".into(), 0, 0),
    };
    SystemInfo {
        chip,
        cpu_cores,
        memory_bytes,
        os_name: sysinfo::System::name().unwrap_or_else(|_| "Unknown OS".into()),
        os_version: sysinfo::System::os_version().unwrap_or_default(),
        arch: std::env::consts::ARCH.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionView {
    pub capability: String,
    pub granted: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionsView {
    pub stopped: bool,
    /// They stay switched on after a restart (M115); off unless the user chose it.
    pub keep: bool,
    pub items: Vec<PermissionView>,
}

/// What the user allowed, for the next start. Written only when they chose to keep it.
#[derive(Debug, Default, Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    keep: bool,
    stopped: bool,
    allowed: Vec<String>,
}

const KEPT_KEY: &str = "permissions.kept";

fn kept_permissions(mem: &PersistentMemory) -> Permissions {
    let mut p = Permissions::new();
    let kept: Kept = learn::load_kv(mem, KEPT_KEY);
    if kept.keep {
        for cap in kept.allowed.iter().filter_map(|c| parse_cap(c).ok()) {
            let _ = p.grant(&Actor::User, cap, Scope::Any);
        }
        if kept.stopped {
            p.emergency_stop();
        }
    }
    p
}

/// The permissions as the interface shows them; keeps them for the next start when wanted.
fn settled(state: &AppState, keep: Option<bool>) -> Result<PermissionsView, String> {
    let mut v = view(&*state.permissions.lock().map_err(|e| e.to_string())?);
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let before: Kept = learn::load_kv(&mem, KEPT_KEY);
    v.keep = keep.unwrap_or(before.keep);
    if v.keep || before.keep {
        let allowed = v.items.iter().filter(|i| v.keep && i.granted);
        let now = Kept {
            keep: v.keep,
            stopped: v.keep && v.stopped,
            allowed: allowed.map(|i| i.capability.clone()).collect(),
        };
        learn::store_kv(&mut mem, KEPT_KEY, &now)?;
    }
    Ok(v)
}

/// What a Nexo Home without a screen may use; chosen by its owner in the terminal.
fn allow_for_home(state: &AppState, files: bool) -> Result<(), String> {
    {
        let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
        let mut caps = vec![
            Capability::WebsiteContext,
            Capability::Applications,
            Capability::BackgroundReasoning,
            // Its steps still wait for a yes each time.
            Capability::ComputerAutomation,
        ];
        if files {
            caps.push(Capability::FilesAndFolders);
        }
        for c in Capability::ALL {
            if caps.contains(&c) {
                p.grant(&Actor::User, c, Scope::Any)
            } else {
                p.revoke(&Actor::User, c)
            }
            .map_err(|e| e.to_string())?;
        }
    }
    settled(state, Some(true)).map(|_| ())
}

#[tauri::command]
fn permissions_keep(state: State<'_, AppState>, on: bool) -> Result<PermissionsView, String> {
    settled(&state, Some(on))
}

fn cap_name(c: Capability) -> String {
    format!("{c:?}")
}

fn parse_cap(name: &str) -> Result<Capability, String> {
    Capability::ALL
        .into_iter()
        .find(|c| cap_name(*c) == name)
        .ok_or_else(|| format!("unknown capability: {name}"))
}

fn view(p: &Permissions) -> PermissionsView {
    let items = Capability::ALL
        .into_iter()
        .map(|c| PermissionView {
            capability: cap_name(c),
            granted: p.is_granted(c),
        })
        .collect();
    PermissionsView {
        stopped: p.is_stopped(),
        keep: false,
        items,
    }
}

#[tauri::command]
fn system_info() -> SystemInfo {
    detect_system()
}

#[tauri::command]
fn permissions(state: State<'_, AppState>) -> Result<PermissionsView, String> {
    settled(&state, None)
}

/// Called only from the Privacy & Permissions UI, i.e. by the user.
#[tauri::command]
fn set_permission(
    state: State<'_, AppState>,
    listen: State<'_, listen::ListenState>,
    capability: String,
    granted: bool,
) -> Result<PermissionsView, String> {
    let cap = parse_cap(&capability)?;
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    if granted {
        p.grant(&Actor::User, cap, Scope::Any)
            .map_err(|e| e.to_string())?;
    } else {
        p.revoke(&Actor::User, cap).map_err(|e| e.to_string())?;
        if cap == Capability::Microphone {
            listen.cancel();
        }
    }
    drop(p);
    settled(&state, None)
}

pub const READ_ONLY_CAPABILITIES: [Capability; 6] = [
    Capability::Camera,
    Capability::Microphone,
    Capability::Screen,
    Capability::Applications,
    Capability::WebsiteContext,
    Capability::FilesAndFolders,
];

pub fn apply_permission_profile(p: &mut Permissions, profile: &str) -> Result<(), String> {
    let mode = profile.trim().to_ascii_lowercase();
    if mode != "off" && p.is_stopped() {
        return Err("Emergency stop is on. Resume in Privacy & Permissions first.".into());
    }
    match mode.as_str() {
        "read_write" | "full" | "full_rw" => {
            for cap in Capability::ALL {
                p.grant(&Actor::User, cap, Scope::Any)
                    .map_err(|e| e.to_string())?;
            }
        }
        "read_only" | "full_ro" => {
            for cap in Capability::ALL {
                if READ_ONLY_CAPABILITIES.contains(&cap) {
                    p.grant(&Actor::User, cap, Scope::Any)
                        .map_err(|e| e.to_string())?;
                } else {
                    p.revoke(&Actor::User, cap).map_err(|e| e.to_string())?;
                }
            }
        }
        "off" | "revoke_all" => {
            for cap in Capability::ALL {
                p.revoke(&Actor::User, cap).map_err(|e| e.to_string())?;
            }
        }
        _ => {
            return Err("Unsupported access profile (choose read_write, read_only, or off).".into())
        }
    }
    Ok(())
}

/// Grants or revokes all capabilities in one click (`read_write`, `read_only`, `off`).
#[tauri::command]
fn set_permission_profile(
    state: State<'_, AppState>,
    listen: State<'_, listen::ListenState>,
    profile: String,
) -> Result<PermissionsView, String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    apply_permission_profile(&mut p, &profile)?;
    if !p.is_granted(Capability::Microphone) {
        listen.cancel();
    }
    drop(p);
    settled(&state, None)
}

#[tauri::command]
fn emergency_stop(
    state: State<'_, AppState>,
    listen: State<'_, listen::ListenState>,
) -> Result<PermissionsView, String> {
    listen.cancel();
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    p.emergency_stop();
    drop(p);
    settled(&state, None)
}

#[tauri::command]
fn resume(state: State<'_, AppState>) -> Result<PermissionsView, String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    p.resume(&Actor::User).map_err(|e| e.to_string())?;
    drop(p);
    settled(&state, None)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummary {
    pub user_visible: usize,
    pub encrypted: bool,
    pub persistent: bool,
    pub storage_error: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    pub id: u64,
    pub domain: String,
    pub kind: String,
    pub text: String,
    pub source: String,
    pub confidence: f32,
    pub never_share_with: Vec<String>,
    pub created_at: u64,
}

fn agent_label(a: AgentId) -> &'static str {
    match a {
        AgentId::Nexo => "nexo",
    }
}

fn domain_label(d: Domain) -> &'static str {
    match d {
        Domain::Private(AgentId::Nexo) => "nexo",
        Domain::Collective => "collective",
    }
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Episodic => "episodic",
        Kind::Semantic => "semantic",
        Kind::Procedural => "procedural",
        Kind::Preference => "preference",
        Kind::Prospective => "prospective",
        Kind::Reflective => "reflective",
    }
}

fn memory_to_view(m: &Memory) -> MemoryView {
    MemoryView {
        id: m.id.0,
        domain: domain_label(m.domain).into(),
        kind: kind_label(m.kind).into(),
        text: m.text.clone(),
        source: m.source.clone(),
        confidence: m.confidence,
        never_share_with: m
            .never_share_with
            .iter()
            .map(|a| agent_label(*a).into())
            .collect(),
        created_at: m.created_at,
    }
}

fn parse_domain_arg(raw: Option<&str>) -> Result<Domain, String> {
    match raw.unwrap_or("collective") {
        "collective" => Ok(Domain::Collective),
        "nexo" | "sharee" | "core" => Ok(Domain::Private(AgentId::Nexo)),
        other => Err(format!("unknown memory domain: {other}")),
    }
}

fn parse_kind_arg(raw: Option<&str>) -> Result<Kind, String> {
    match raw.unwrap_or("semantic") {
        "episodic" => Ok(Kind::Episodic),
        "semantic" => Ok(Kind::Semantic),
        "procedural" => Ok(Kind::Procedural),
        "preference" => Ok(Kind::Preference),
        "prospective" => Ok(Kind::Prospective),
        "reflective" => Ok(Kind::Reflective),
        other => Err(format!("unknown memory kind: {other}")),
    }
}

fn parse_agent_arg(raw: &str) -> Result<AgentId, String> {
    match raw {
        "nexo" | "sharee" | "core" => Ok(AgentId::Nexo),
        other => Err(format!("unknown agent: {other}")),
    }
}

#[tauri::command]
fn memory_summary(state: State<'_, AppState>) -> Result<MemorySummary, String> {
    let m = state.memory.lock().map_err(|e| e.to_string())?;
    Ok(MemorySummary {
        user_visible: m.context_for(Reader::User).len(),
        encrypted: true,
        persistent: state.persistent,
        storage_error: state.storage_error.clone(),
    })
}

#[tauri::command]
fn memories_recent(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<MemoryView>, String> {
    let m = state.memory.lock().map_err(|e| e.to_string())?;
    let cap = limit.unwrap_or(20).clamp(1, 200);
    Ok(m.recent(Reader::User, cap)
        .into_iter()
        .map(memory_to_view)
        .collect())
}

#[tauri::command]
fn remember_note(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    text: String,
    domain: Option<String>,
    kind: Option<String>,
    never_share_with: Option<Vec<String>>,
) -> Result<MemoryView, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("memory text must not be empty".into());
    }
    let domain = parse_domain_arg(domain.as_deref())?;
    let kind = parse_kind_arg(kind.as_deref())?;
    let never: BTreeSet<AgentId> = never_share_with
        .unwrap_or_default()
        .iter()
        .map(|s| parse_agent_arg(s))
        .collect::<Result<_, _>>()?;

    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    let id = m
        .remember(NewMemory {
            domain,
            kind,
            text: trimmed.to_string(),
            source: "user".into(),
            confidence: 1.0,
            never_share_with: never,
        })
        .map_err(|e| e.to_string())?;
    let stored = m.get(Reader::User, id).map_err(|e| e.to_string())?;
    let view = memory_to_view(stored);
    // M109: the Memory stream carries it into the core.
    cognition::pulse_later(&app, "Memory", format!("Remembered: {trimmed}"), false);
    Ok(view)
}

#[tauri::command]
fn forget_memory(state: State<'_, AppState>, id: u64) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.forget(Reader::User, MemoryId(id))
        .map_err(|e| e.to_string())
}

/// Memories matching every word of `query` (any part of a word, any case),
/// optionally in one area ("collective", "core"), newest first.
/// An empty query lists the newest.
pub fn search_memories(
    store: &PersistentMemory,
    query: &str,
    area: Option<&str>,
    limit: usize,
) -> Result<Vec<MemoryView>, String> {
    let area = area
        .filter(|a| !a.is_empty() && *a != "all")
        .map(|a| parse_domain_arg(Some(a)))
        .transpose()?;
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    Ok(store
        .recent(Reader::User, usize::MAX)
        .into_iter()
        .filter(|m| area.map_or(true, |d| m.domain == d))
        .filter(|m| {
            let t = m.text.to_lowercase();
            terms.iter().all(|w| t.contains(w.as_str()))
        })
        .take(limit)
        .map(memory_to_view)
        .collect())
}

#[tauri::command]
fn memory_search(
    state: State<'_, AppState>,
    query: String,
    area: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<MemoryView>, String> {
    let m = state.memory.lock().map_err(|e| e.to_string())?;
    search_memories(
        &m,
        &query,
        area.as_deref(),
        limit.unwrap_or(500).clamp(1, 5_000),
    )
}

/// The user corrects what Nexo remembers.
#[tauri::command]
fn memory_correct(state: State<'_, AppState>, id: u64, text: String) -> Result<MemoryView, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("memory text must not be empty".into());
    }
    if text.chars().count() > 2_000 {
        return Err("a memory can be at most 2,000 characters".into());
    }
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.correct(Reader::User, MemoryId(id), text)
        .map_err(|e| e.to_string())?;
    let stored = m
        .get(Reader::User, MemoryId(id))
        .map_err(|e| e.to_string())?;
    Ok(memory_to_view(stored))
}

/// Everything Nexo and the workspace remember, as readable JSON (not encrypted).
pub fn export_json(store: &PersistentMemory, version: &str, now: u64) -> Result<String, String> {
    let memories: Vec<MemoryView> = store
        .recent(Reader::User, usize::MAX)
        .into_iter()
        .map(memory_to_view)
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "app": "Nexonic AI",
        "version": version,
        "exportedAt": now,
        "count": memories.len(),
        "memories": memories,
    }))
    .map_err(|e| e.to_string())
}

/// Writes the export to the Downloads folder and returns the file's path.
#[tauri::command]
fn memory_export(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let json = {
        let m = state.memory.lock().map_err(|e| e.to_string())?;
        export_json(&m, &app.package_info().version.to_string(), now_secs())?
    };
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Downloads folder not found: {e}"))?;
    let path = dir.join(format!("Nexonic AI memories {}.json", now_secs()));
    hardening::write_private_file(&path, json.as_bytes())?;
    Ok(path.display().to_string())
}

/// Whether conversations are remembered (on unless the user turned it off).
#[tauri::command]
fn memory_consent(state: State<'_, AppState>) -> Result<bool, String> {
    let m = state.memory.lock().map_err(|e| e.to_string())?;
    Ok(recall::consent(&m))
}

#[tauri::command]
fn memory_set_consent(state: State<'_, AppState>, on: bool) -> Result<bool, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(recall::CONSENT_KEY, if on { "on" } else { "off" })
        .map_err(|e| e.to_string())?;
    Ok(recall::consent(&m))
}

#[derive(Debug, Deserialize)]
pub struct ReplyNote {
    pub agent: String,
    pub text: String,
}

/// Called once per exchange, after Nexo replied. Keeps
/// "remember that …" facts always, and the exchange itself only with consent.
/// Returns how many records were written.
#[tauri::command]
fn remember_exchange(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    user_text: String,
    replies: Vec<ReplyNote>,
) -> Result<usize, String> {
    let replies: Vec<(AgentId, String)> = replies
        .into_iter()
        .filter_map(|r| recall::agent_id(&r.agent).map(|a| (a, r.text)))
        .collect();
    let n = {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        recall::store_exchange(&mut m, &user_text, &replies)?
    };
    if n > 0 {
        cognition::pulse_later(
            &app,
            "Memory",
            "Saved this conversation into the core".into(),
            false,
        );
    }
    Ok(n)
}

#[tauri::command]
fn kv_get(state: State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    if !hardening::is_allowed_ui_kv_key(&key) {
        return Err("Restricted kv key.".into());
    }
    let m = state.memory.lock().map_err(|e| e.to_string())?;
    m.get_value(key.trim()).map_err(|e| e.to_string())
}

#[tauri::command]
fn kv_set(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    if !hardening::is_allowed_ui_kv_key(&key) {
        return Err("Restricted kv key.".into());
    }
    if value.len() > hardening::MAX_KV_VALUE_BYTES {
        return Err("kv value exceeds maximum allowed size.".into());
    }
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(key.trim(), &value).map_err(|e| e.to_string())
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_url: String,
    pub website_url: String,
    pub message: String,
}

/// True only when `latest` is a strictly higher version than `current`
/// (numeric major.minor.patch; pre-release suffixes are ignored).
fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    }
    let (a, b) = (parts(latest), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

fn parse_release_json(body: &str, current: &str) -> UpdateStatus {
    let release_default = "https://github.com/nexonic-technologies/Nexonic-AI/releases".to_string();
    let website = "https://nexonictechnologies.com/".to_string();
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(body);
    if let Ok(v) = parsed {
        if let Some(tag) = v.get("tag_name").and_then(|t| t.as_str()) {
            let latest = tag.trim_start_matches('v').to_string();
            let url = v
                .get("html_url")
                .and_then(|u| u.as_str())
                .unwrap_or(&release_default)
                .to_string();
            let newer = is_newer(&latest, current);
            let message = if newer {
                format!("Update available: v{latest} (current v{current})")
            } else {
                format!("You are up to date (v{current})")
            };
            return UpdateStatus {
                current_version: current.to_string(),
                latest_version: Some(latest),
                update_available: newer,
                release_url: url,
                website_url: website,
                message,
            };
        }
    }
    UpdateStatus {
        current_version: current.to_string(),
        latest_version: None,
        update_available: false,
        release_url: release_default,
        website_url: website,
        message: format!("Running v{current} (pre-release development build)"),
    }
}

/// Runs on a worker thread so the window never freezes while GitHub answers.
#[tauri::command]
async fn check_updates() -> UpdateStatus {
    tauri::async_runtime::spawn_blocking(fetch_update_status)
        .await
        .unwrap_or_else(|_| parse_release_json("{}", env!("CARGO_PKG_VERSION")))
}

fn fetch_update_status() -> UpdateStatus {
    let current = env!("CARGO_PKG_VERSION");
    let body = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .user_agent(concat!("NexonicAI/", env!("CARGO_PKG_VERSION")))
        .build()
        .and_then(|c| {
            c.get("https://api.github.com/repos/nexonic-technologies/Nexonic-AI/releases/latest")
                .header("Accept", "application/vnd.github+json")
                .send()
        })
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text());
    parse_release_json(body.as_deref().unwrap_or("{}"), current)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider: String,
    pub has_key: bool,
    pub key_hint: Option<String>,
    pub allow_paid: bool,
    pub preferred_model: Option<String>,
    pub free_count: usize,
    pub total_count: usize,
    pub cooldown_count: usize,
    pub models: Vec<ModelEntry>,
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn build_provider_status(state: &AppState) -> Result<ProviderStatus, String> {
    let key = keychain::load_provider_key("openrouter")?;
    let now = now_secs();
    let mut r = state.router.lock().map_err(|e| e.to_string())?;
    r.clear_expired_cooldowns(now);
    let total_count = r.catalogue().len();
    let free_count = r.catalogue().iter().filter(|m| m.is_free).count();
    let models: Vec<ModelEntry> = r
        .visible_catalogue()
        .into_iter()
        .take(40)
        .cloned()
        .collect();
    Ok(ProviderStatus {
        provider: "openrouter".into(),
        has_key: key.is_some(),
        key_hint: key.as_deref().map(|s| keychain::mask_key(s)),
        allow_paid: r.config().allow_paid,
        preferred_model: r.config().preferred_model.clone(),
        free_count,
        total_count,
        cooldown_count: r.cooldown_count(now),
        models,
    })
}

#[tauri::command]
fn provider_status(state: State<'_, AppState>) -> Result<ProviderStatus, String> {
    build_provider_status(&state)
}

#[tauri::command]
fn save_provider_key(
    state: State<'_, AppState>,
    api_key: String,
) -> Result<ProviderStatus, String> {
    keychain::save_provider_key("openrouter", &api_key)?;
    build_provider_status(&state)
}

#[tauri::command]
fn clear_provider_key(state: State<'_, AppState>) -> Result<ProviderStatus, String> {
    keychain::delete_provider_key("openrouter")?;
    build_provider_status(&state)
}

#[tauri::command]
fn set_router_policy(
    state: State<'_, AppState>,
    allow_paid: bool,
    preferred_model: Option<String>,
) -> Result<ProviderStatus, String> {
    {
        let mut r = state.router.lock().map_err(|e| e.to_string())?;
        r.set_policy(allow_paid, preferred_model.clone());
    }
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        m.put(
            "router.allow_paid",
            if allow_paid { "true" } else { "false" },
        )
        .map_err(|e| e.to_string())?;
        m.put(
            "router.preferred_model",
            preferred_model.as_deref().unwrap_or("").trim(),
        )
        .map_err(|e| e.to_string())?;
    }
    build_provider_status(&state)
}

#[tauri::command]
async fn refresh_models(state: State<'_, AppState>) -> Result<ProviderStatus, String> {
    let key = keychain::load_provider_key("openrouter")?;
    let models = tauri::async_runtime::spawn_blocking(move || {
        fetch_openrouter_catalogue(key.as_deref().map(|s| s.as_str()))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    {
        let mut r = state.router.lock().map_err(|e| e.to_string())?;
        r.update_catalogue(models);
    }
    build_provider_status(&state)
}

#[tauri::command]
async fn test_completion(
    state: State<'_, AppState>,
    prompt: String,
) -> Result<CompletionResult, String> {
    let Some(api_key) = keychain::load_provider_key("openrouter")? else {
        return Err("Save an OpenRouter API key in Intelligence → Providers first.".into());
    };
    let clean_prompt = prompt.trim().to_string();
    if clean_prompt.is_empty() {
        return Err("Prompt must not be empty.".into());
    }
    let now = now_secs();
    let mut router_snapshot = state.router.lock().map_err(|e| e.to_string())?.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: clean_prompt,
        }];
        let out = router_snapshot.complete_chat(&api_key, &msgs, now, &OpenRouterHttpTransport);
        (router_snapshot, out)
    })
    .await
    .map_err(|e| e.to_string())?;
    state
        .router
        .lock()
        .map_err(|e| e.to_string())?
        .merge_cooldowns(&res.0);
    res.1.map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    if home::on() {
        context.config_mut().app.windows.clear();
    }
    let builder = tauri::Builder::default();
    // First of all plugins: opening the app again (it keeps running in the tray) shows
    // the window that is there. A second copy would overwrite the first one's memory.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        background::show_main(app);
    }));
    let builder = builder
        .plugin(tauri_plugin_notification::init())
        .manage(brain_download::DownloadFlag::default());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder
        .plugin(ambient::plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::Pending::default())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .on_window_event(|w, e| {
            if w.label() != "main" {
                if w.label() == "mascot" && matches!(e, tauri::WindowEvent::Destroyed) {
                    mascot::mark_orb_unready();
                }
                return;
            }
            match e {
                // Closing the window keeps Nexonic AI in the menu bar, so
                // reminders still run (Settings can turn this off).
                tauri::WindowEvent::CloseRequested { api, .. }
                    if background::keep_running(&w.app_handle().state::<AppState>()) =>
                {
                    api.prevent_close();
                    let _ = w.hide();
                    mascot::on_main_backgrounded(w.app_handle(), true);
                }
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Moved(_) => {
                    if w.is_minimized().unwrap_or(false) {
                        mascot::on_main_backgrounded(w.app_handle(), true);
                    }
                }
                // M97: as soon as you switch to another app (or minimise), Nexo's orb
                // stays on screen so you can ask about what you're working on.
                tauri::WindowEvent::Focused(false) => {
                    mascot::on_main_backgrounded(w.app_handle(), true);
                }
                tauri::WindowEvent::Focused(true) => {
                    if !w.is_minimized().unwrap_or(false) && w.is_visible().unwrap_or(true) {
                        mascot::on_main_backgrounded(w.app_handle(), false);
                    }
                }
                // The floating window must not keep the app alive on its own.
                tauri::WindowEvent::Destroyed => w.app_handle().exit(0),
                _ => {}
            }
        });

    builder
        .setup(|app| {
            let dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("failed to locate app data directory: {e}"))?;
            std::fs::create_dir_all(&dir)?;
            // Phones, and a server without a desktop, keep secrets in the app's own folder.
            if cfg!(any(target_os = "android", target_os = "ios")) || home::on() {
                keychain::use_files(&dir);
            }
            app.manage(AppState::open_or_fallback(&dir.join("memory.sqlite")));
            vault::forget_old_connectors(&app.state::<AppState>());
            app.manage(brain::BrainState::default());
            app.manage(listen::ListenState::default());
            app.manage(wake::WakeState::default());
            app.manage(mcp::McpState::default());
            app.manage(supertonic::VoiceState::default());
            app.manage(context::Found::default());
            if home::on() {
                home::start(app.handle());
                background::start(app.handle());
                remote::ensure_running(app.handle());
                telegram::ensure_running(app.handle());
                return Ok(());
            }
            home::stay_awake(app.handle());
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                ambient::register(app.handle());
                if let Err(e) = background::tray(app.handle()) {
                    eprintln!("menu-bar icon not shown: {e}");
                }
            }
            background::start(app.handle());
            // M98: listen for "Hey Nexo" if the user turned it on.
            wake::ensure_running(app.handle());
            // M108: let the paired phone send tasks (only when turned on).
            remote::ensure_running(app.handle());
            telegram::ensure_running(app.handle());
            // M105: keep the private file index fresh (only when turned on).
            knowledge::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_info,
            permissions,
            set_permission,
            permissions_keep,
            set_permission_profile,
            emergency_stop,
            resume,
            memory_summary,
            memories_recent,
            remember_note,
            forget_memory,
            memory_consent,
            memory_set_consent,
            remember_exchange,
            memory_search,
            memory_correct,
            memory_export,
            kv_get,
            kv_set,
            check_updates,
            provider_status,
            save_provider_key,
            clear_provider_key,
            set_router_policy,
            refresh_models,
            test_completion,
            brain::brain_status,
            brain::brain_set_active,
            brain::brain_probe_local_engines,
            brain::brain_set_local_runtime,
            brain::brain_set_model,
            brain::brain_save_key,
            brain::brain_clear_key,
            brain::brain_test_provider,
            brain::brain_stop,
            brain::brain_set_fallback,
            brain::brain_set_reasoning,
            brain::memory_consolidate,
            brain::agent_reply,
            listen::listen_status,
            listen::listen_start,
            listen::listen_stop,
            listen::listen_cancel,
            see::see_screen,
            sensors::sensors_state,
            sensors::sensors_prefs_set,
            sensors::sensors_record_motion,
            sensors::sensors_clear_events,
            sensors::camera_devices_list,
            sensors::camera_detect,
            sensors::see_screen_ui,
            context::context_selection,
            context::context_file,
            context::context_search,
            context::context_open_found,
            context::context_website,
            context::context_camera,
            voice::voice_status,
            voice::voice_setup_local,
            voice::voice_remove_local,
            voice::voice_elevenlabs_voices,
            voice::voice_save_key,
            voice::voice_clear_key,
            voice::voice_say,
            apps::computer_apps,
            computer::computer_open,
            hands::computer_workflow,
            hands::hands_session,
            hands::hands_hold,
            ideas::ideas_state,
            ideas::ideas_set,
            ideas::ideas_look,
            ideas::ideas_take,
            goals::goals_state,
            goals::goals_create,
            goals::goals_control,
            goals::goals_decide,
            pointer::pointer_prefs,
            pointer::pointer_set,
            pointer::pointer_ready,
            computer::computer_workflows_list,
            computer::computer_workflows_save,
            computer::computer_workflows_delete,
            ambient::ambient_toggle,
            ambient::ambient_hide,
            ambient::ambient_open_main,
            ambient::ambient_shortcut,
            ambient::ambient_shortcut_set,
            mascot::mascot_prefs_get,
            mascot::mascot_prefs_set,
            mascot::mascot_toggle,
            mascot::mascot_hide,
            mascot::mascot_set_expanded,
            mascot::mascot_ready,
            wake::wake_status,
            wake::wake_set,
            wake::wake_resume,
            mcp::mcp_servers,
            mcp::mcp_save,
            mcp::mcp_remove,
            mcp::mcp_refresh,
            mcp::mcp_sign_in,
            mcp::mcp_sign_out,
            web::web_state,
            web::web_control,
            vault::vault_list,
            vault::vault_save,
            vault::vault_delete,
            calendars::calendar_links,
            calendars::calendar_link_add,
            calendars::calendar_link_remove,
            briefing::briefing_get,
            briefing::briefing_set,
            briefing::briefing_now,
            knowledge::knowledge_get,
            knowledge::knowledge_set,
            knowledge::knowledge_scan,
            learn::people_projects,
            learn::people_projects_forget,
            see::see_last_picture,
            undo::undo_list,
            undo::undo_run,
            brain::brain_set_auto_route,
            cognition::cognition_state,
            cognition::cognition_pulse,
            remote::remote_status,
            remote::remote_set,
            remote::remote_pair_start,
            remote::remote_forget,
            remote::remote_report,
            remote::remote_client_pair,
            remote::remote_client_info,
            remote::remote_client_forget,
            remote::remote_relay,
            computer::open_link,
            chats::chats_list,
            chats::chats_save,
            chats::chats_open,
            chats::chats_forget,
            telegram::telegram_status,
            telegram::telegram_setup,
            telegram::telegram_change,
            remote::remote_client_send,
            remote::remote_client_answer,
            remote::remote_client_goals,
            remote::remote_client_goal,
            remote::remote_client_decide,
            home::home_state,
            home::home_set,
            remote::remote_client_status,
            background::background_settings,
            background::background_set,
            triggers::triggers_state,
            triggers::triggers_add,
            triggers::triggers_toggle,
            triggers::triggers_pause,
            triggers::triggers_delete,
            triggers::triggers_run_now,
            triggers::activity_timeline_clear,
            spaces::spaces_state,
            spaces::spaces_create,
            spaces::spaces_select,
            spaces::spaces_add_note,
            spaces::spaces_reset,
            spaces::spaces_delete,
            spaces::stream_edit_note,
            spaces::stream_delete_note,
            parallel::parallel_list,
            parallel::parallel_run,
            proactive::proactive_list,
            proactive::proactive_check,
            proactive::proactive_dismiss,
            proactive::proactive_mark_seen,
            proactive::proactive_clear,
            learn::learn_note,
            mail::mail_account_get,
            mail::mail_account_set,
            mail::mail_account_clear,
            mail::mail_account_test,
            mail::mail_sent_list,
            learn::learned_list,
            learn::learned_forget,
            learn::learned_suggestions,
            learn::learned_accept_suggestion,
            learn::learned_dismiss_suggestion,
            skills::skills_state,
            skills::skills_create,
            skills::skills_approve,
            skills::skills_dismiss,
            skills::skills_toggle,
            skills::skills_delete,
            finetune::finetune_status,
            finetune::finetune_build_dataset,
            finetune::finetune_run,
            finetune::finetune_set_active,
            finetune::finetune_attach_adapter,
            finetune::finetune_clear,
            personalize::personalization_get,
            personalize::personalization_save,
            personalize::personalization_reset,
            licensing::licensing_status,
            licensing::licensing_save_account,
            licensing::licensing_activate,
            licensing::licensing_clear,
            licensing::licensing_export_bundle,
            hardening::hardening_status,
            hardening::release_audit,
            updater::update_offer,
            updater::update_install,
            brain_download::brain_download_local,
            tools::tool_run,
            tools::outcome_record,
            tools::outcome_list,
            rules::rules_state,
            rules::rules_add,
            rules::rules_toggle,
            rules::rules_set_tier,
            rules::rules_delete,
            rules::rules_set_notes,
            rules::rules_preflight
        ])
        .build(context)
        .expect("error while building Nexonic AI")
        .run(|app, event| {
            // Without windows there is no last one to close.
            if let tauri::RunEvent::ExitRequested {
                api, code: None, ..
            } = &event
            {
                if home::on() {
                    api.prevent_exit();
                }
            }
            // Clicking the Dock icon brings the window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                background::show_main(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

#[cfg(test)]
mod tests {
    fn mem_store() -> PersistentMemory {
        let mut m = PersistentMemory::open_in_memory(&generate_key()).unwrap();
        for (domain, text) in [
            (
                Domain::Collective,
                "The user said: my sister Ayesha lives in Lahore",
            ),
            (
                Domain::Private(AgentId::Nexo),
                "I (Nexo) replied about the Lahore trip",
            ),
            (
                Domain::Private(AgentId::Nexo),
                "I (Nexo) noted a release timeline reminder",
            ),
        ] {
            m.remember(NewMemory {
                domain,
                kind: Kind::Episodic,
                text: text.into(),
                source: "conversation".into(),
                confidence: 0.9,
                never_share_with: BTreeSet::new(),
            })
            .unwrap();
        }
        m
    }

    #[test]
    fn permissions_survive_a_restart_only_when_the_user_wants_it() {
        let st = AppState::in_memory_for_tests().unwrap();
        let allow = |c| {
            let mut p = st.permissions.lock().unwrap();
            p.grant(&Actor::User, c, Scope::Any).unwrap();
        };
        let after_restart = || {
            let mem = st.memory.lock().unwrap();
            let p = kept_permissions(&mem);
            (p.granted().count(), p.is_stopped())
        };
        allow(Capability::Applications);
        assert!(!settled(&st, None).unwrap().keep);
        assert_eq!(after_restart(), (0, false));
        assert!(settled(&st, Some(true)).unwrap().keep);
        allow(Capability::BackgroundReasoning);
        settled(&st, None).unwrap();
        assert_eq!(after_restart(), (2, false));
        st.permissions.lock().unwrap().emergency_stop();
        settled(&st, None).unwrap();
        assert!(after_restart().1, "a stop stays a stop");
        settled(&st, Some(false)).unwrap();
        assert_eq!(after_restart(), (0, false));
    }

    #[test]
    fn memory_search_matches_parts_of_words_and_filters_by_area() {
        let m = mem_store();
        assert_eq!(search_memories(&m, "", None, 10).unwrap().len(), 3);
        assert_eq!(search_memories(&m, "LAHOR", None, 10).unwrap().len(), 2);
        assert_eq!(
            search_memories(&m, "lahore ayesha", None, 10)
                .unwrap()
                .len(),
            1
        );
        let nexo = search_memories(&m, "lahore", Some("nexo"), 10).unwrap();
        assert_eq!(nexo.len(), 1);
        assert_eq!(nexo[0].domain, "nexo");
        assert_eq!(search_memories(&m, "", Some("all"), 2).unwrap().len(), 2);
        assert!(search_memories(&m, "", Some("bob"), 10).is_err());
    }

    #[test]
    fn export_has_every_memory_in_readable_json() {
        let m = mem_store();
        let json = export_json(&m, "0.1.1", 1_700_000_000).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["count"], 3);
        assert_eq!(v["version"], "0.1.1");
        assert_eq!(v["memories"].as_array().unwrap().len(), 3);
        assert!(json.contains("release timeline reminder"));
    }

    use super::*;

    #[test]
    fn system_info_is_detected_not_hardcoded() {
        let s = detect_system();
        assert!(s.cpu_cores > 0);
        assert!(s.memory_bytes > 0);
        assert_eq!(s.arch, std::env::consts::ARCH);
    }

    #[test]
    fn capability_names_round_trip() {
        for c in Capability::ALL {
            assert_eq!(parse_cap(&cap_name(c)).unwrap(), c);
        }
        assert!(parse_cap("Nope").is_err());
    }

    #[test]
    fn permissions_view_starts_all_off() {
        let p = Permissions::new();
        let v = view(&p);
        assert!(!v.stopped);
        assert!(v.items.iter().all(|i| !i.granted));
        assert_eq!(v.items.len(), Capability::ALL.len());
    }

    #[test]
    fn persistent_state_survives_reopen_with_isolation() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "nexonic-app-mem-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let key = generate_key();
        let id = {
            let st = AppState::open_persistent(&path, &key).unwrap();
            assert!(st.persistent);
            let mut m = st.memory.lock().unwrap();
            m.put("focus", r#"[{"id":"1","text":"Review M20","done":false}]"#)
                .unwrap();
            m.remember(NewMemory {
                domain: Domain::Private(AgentId::Nexo),
                kind: Kind::Preference,
                text: "Prefer dark workspace".into(),
                source: "user".into(),
                confidence: 1.0,
                never_share_with: [AgentId::Nexo].into_iter().collect(),
            })
            .unwrap()
        };

        let reopened = AppState::open_persistent(&path, &key).unwrap();
        let m = reopened.memory.lock().unwrap();
        assert_eq!(m.context_for(Reader::User).len(), 1);
        assert!(m.get(Reader::Agent(AgentId::Nexo), id).is_err());
        assert!(m
            .get_value("focus")
            .unwrap()
            .unwrap()
            .contains("Review M20"));
        drop(m);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn memory_helpers_parse_and_forget() {
        let st = AppState::in_memory_for_tests().unwrap();
        let mut m = st.memory.lock().unwrap();
        let id = m
            .remember(NewMemory {
                domain: parse_domain_arg(Some("nexo")).unwrap(),
                kind: parse_kind_arg(Some("semantic")).unwrap(),
                text: "User works on Apple Silicon".into(),
                source: "user".into(),
                confidence: 1.0,
                never_share_with: BTreeSet::new(),
            })
            .unwrap();
        let recent: Vec<MemoryView> = m
            .recent(Reader::User, 10)
            .into_iter()
            .map(memory_to_view)
            .collect();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].domain, "nexo");
        m.forget(Reader::User, id).unwrap();
        assert!(m.recent(Reader::User, 10).is_empty());
    }

    #[test]
    fn release_update_parser_handles_tag_and_prerelease() {
        let up = parse_release_json(
            r#"{"tag_name":"v0.2.0","html_url":"https://github.com/nexonic-technologies/Nexonic-AI/releases/tag/v0.2.0"}"#,
            "0.1.0",
        );
        assert!(up.update_available);
        assert_eq!(up.latest_version.as_deref(), Some("0.2.0"));

        let older = parse_release_json(r#"{"tag_name":"v0.0.9"}"#, "0.1.0");
        assert!(!older.update_available, "an older release is not an update");
        let same = parse_release_json(r#"{"tag_name":"v0.1.0"}"#, "0.1.0");
        assert!(!same.update_available);
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("1.0.0-beta", "1.0.0"));

        let dev = parse_release_json("{}", "0.1.0");
        assert!(!dev.update_available);
        assert!(dev.latest_version.is_none());
    }

    #[test]
    fn router_policy_defaults_free_and_restores_from_memory() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "nexonic-router-mem-{}-{}.sqlite",
            std::process::id(),
            now_secs()
        ));
        let key = generate_key();
        {
            let st = AppState::open_persistent(&path, &key).unwrap();
            let status = build_provider_status(&st).unwrap();
            assert!(!status.allow_paid);
            assert!(status.free_count > 0);
            let mut m = st.memory.lock().unwrap();
            m.put("router.allow_paid", "true").unwrap();
            m.put("router.preferred_model", "google/gemma-3-27b-it:free")
                .unwrap();
        }
        let reopened = AppState::open_persistent(&path, &key).unwrap();
        let status2 = build_provider_status(&reopened).unwrap();
        assert!(status2.allow_paid);
        assert_eq!(
            status2.preferred_model.as_deref(),
            Some("google/gemma-3-27b-it:free")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn permission_profiles_apply_read_write_read_only_and_off() {
        let mut p = Permissions::new();
        apply_permission_profile(&mut p, "read_only").unwrap();
        assert!(p.is_granted(Capability::Camera));
        assert!(p.is_granted(Capability::Screen));
        assert!(p.is_granted(Capability::FilesAndFolders));
        assert!(!p.is_granted(Capability::ComputerAutomation));
        assert!(!p.is_granted(Capability::AutomaticMemoryLearning));

        apply_permission_profile(&mut p, "read_write").unwrap();
        for cap in Capability::ALL {
            assert!(p.is_granted(cap), "{cap:?} should be granted in read_write");
        }

        apply_permission_profile(&mut p, "off").unwrap();
        for cap in Capability::ALL {
            assert!(!p.is_granted(cap), "{cap:?} should be revoked in off");
        }
    }
}
