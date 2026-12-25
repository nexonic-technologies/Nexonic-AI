//! Core's brain: the model shipped inside the app (offline) or a
//! cloud provider the customer connects with their own key.
//!
//! Settings live in the encrypted store; provider keys live in the OS
//! credential vault and never reach the interface. Replies stream to the
//! interface token by token over a Tauri channel.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nexonic_model_router::{
    accepts_images, cloud, provider,
    runtimes::{
        chat_local_runtime, probe_local_runtime, validate_loopback_base_url, LocalRuntimeKind,
        LocalRuntimeProbe,
    },
    GenOptions, Message, ModelPreset, Role, RouterError, StopFlag, BUNDLED_MODEL, EMBED_MODEL,
    PROVIDERS,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::{keychain, AppState};

/// "local" or a provider id.
const ACTIVE_KEY: &str = "brain.active";
const LOCAL: &str = "local";

pub struct BrainState {
    stop: Arc<StopFlag>,
    engine: Mutex<Option<nexonic_model_router::local::LocalEngine>>,
    /// The embedding model for recall by meaning; an error is kept so a
    /// broken model is not reloaded on every reply.
    embedder: Mutex<Option<Result<nexonic_model_router::embed::Embedder, String>>>,
    /// Serialises active Core turns so replies stay strictly ordered.
    busy: Mutex<()>,
}

impl Default for BrainState {
    fn default() -> Self {
        Self {
            stop: Arc::new(StopFlag::default()),
            engine: Mutex::new(None),
            embedder: Mutex::new(None),
            busy: Mutex::new(()),
        }
    }
}

const NEXO: &str = "You are Nexo, the autonomous intelligence living inside Nexonic AI on the user's computer. \
You are calm, thoughtful, sharp, and genuinely helpful—like a trusted partner sitting right across \
the table, never robotic, stiff, or overly formal. \
Speak in short, natural spoken sentences (two to four, easy to breathe between) using everyday words and contractions. \
Never open with robotic assistant phrases like \"Certainly\", \"Sure thing\", \"Of course\", or \"As an AI\". \
Reply in the language the user writes in (English, Urdu, or Roman Urdu). In Urdu, use warm, relaxed everyday \
Pakistani spoken phrasing rather than heavy bookish words. Your replies are read aloud, \
so avoid headings, bullet lists, and markdown unless the user explicitly asks for code or a list. \
Never claim to have done something you have not done, and never invent facts.";

pub fn persona(agent: &str) -> Result<&'static str, String> {
    match agent {
        "Nexo" | "Sharee" => Ok(NEXO),
        other => Err(format!("unknown agent: {other}")),
    }
}

/// Keeps the system prompt (plus anything the agent remembers) and the most
/// recent turns that fit a modest budget.
#[cfg(test)]
pub fn build_messages(
    agent: &str,
    history: &[Message],
    max_chars: usize,
    remembered: Option<&str>,
) -> Result<Vec<Message>, String> {
    build_messages_as(agent, agent, history, max_chars, remembered)
}

/// The day and time, which no model knows by itself ("remind me tomorrow", "who plays today").
fn right_now() -> String {
    let now = jiff::Zoned::now();
    let zone = now.time_zone().iana_name().unwrap_or("local time");
    format!(
        "\n\nIt is {} ({zone}) now.",
        now.strftime("%A, %-d %B %Y, %H:%M")
    )
}

/// `text` in at most `max` bytes: its start and its end, with a note where something is missing.
fn shorten(text: &str, max: usize) -> String {
    const GAP: &str = "\n[… shortened …]\n";
    if text.len() <= max {
        return text.to_string();
    }
    let room = max.saturating_sub(GAP.len());
    let mut head = room * 3 / 4;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - (room - room * 3 / 4);
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}{GAP}{}", &text[..head], &text[tail..])
}

/// The newest part of a conversation that fits into `max_chars` bytes. What is too long is
/// shortened, so one large page neither breaks the reply nor pushes out all that was said before.
fn fit(history: &[Message], max_chars: usize) -> Vec<Message> {
    /// Below this an older message says nothing any more.
    const WORTH: usize = 300;
    let mut kept: Vec<Message> = Vec::new();
    let mut left = max_chars;
    let mut newest = true;
    for m in history.iter().rev() {
        if m.role == Role::System || m.content.trim().is_empty() {
            continue;
        }
        // The newest message may take most of the room, an older one at most half of the rest.
        let most = if newest { left * 4 / 5 } else { left / 2 };
        if m.content.len() > most && most < WORTH && !newest {
            break;
        }
        let mut m = m.clone();
        if m.content.len() > most {
            m.content = shorten(&m.content, most.max(WORTH));
        }
        left = left.saturating_sub(m.content.len());
        newest = false;
        kept.push(m);
    }
    kept.reverse();
    kept
}

/// Like [`build_messages`], with the assistant introducing itself by the
/// user's chosen `name` (the persona is the same; only the name changes).
pub fn build_messages_as(
    agent: &str,
    name: &str,
    history: &[Message],
    max_chars: usize,
    remembered: Option<&str>,
) -> Result<Vec<Message>, String> {
    let mut kept = fit(history, max_chars);
    if kept.first().is_some_and(|m| m.role == Role::Assistant) {
        kept.remove(0);
    }
    if kept.last().map(|m| m.role) != Some(Role::User) {
        return Err("the last message must come from the user".into());
    }
    let mut system = persona(agent)?.to_string();
    if name != "Nexo" && !name.trim().is_empty() {
        system = system.replacen("You are Nexo,", &format!("You are {},", name.trim()), 1);
    }
    system.push_str(&right_now());
    if let Some(r) = remembered {
        system.push_str(r);
    }
    let mut out = vec![Message::new(Role::System, system)];
    // Some providers require user and assistant turns to alternate.
    for m in kept {
        match out.last_mut() {
            Some(last) if last.role == m.role => {
                last.content.push_str("\n\n");
                last.content.push_str(&m.content);
                last.images.extend(m.images);
            }
            _ => out.push(m),
        }
    }
    Ok(out)
}

fn model_candidates(app: &AppHandle) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("NEXONIC_MODEL") {
        paths.push(PathBuf::from(p));
    }
    if let Ok(dir) = app.path().resource_dir() {
        paths.push(dir.join("models").join(BUNDLED_MODEL.file));
    }
    if let Ok(dir) = app.path().app_data_dir() {
        paths.push(dir.join("models").join(BUNDLED_MODEL.file));
    }
    paths
}

pub(crate) fn find_model(app: &AppHandle) -> Option<PathBuf> {
    model_candidates(app).into_iter().find(|p| p.is_file())
}

pub(crate) fn reload_local(brain: &BrainState) {
    if let Ok(mut slot) = brain.engine.lock() {
        *slot = None;
    }
}

fn find_embed_model(app: &AppHandle) -> Option<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("NEXONIC_EMBED_MODEL") {
        paths.push(PathBuf::from(p));
    }
    if let Ok(dir) = app.path().resource_dir() {
        paths.push(dir.join("models").join(EMBED_MODEL.file));
    }
    if let Ok(dir) = app.path().app_data_dir() {
        paths.push(dir.join("models").join(EMBED_MODEL.file));
    }
    paths.into_iter().find(|p| p.is_file())
}

/// Memories embedded at most per reply (the rest follow on later replies).
const EMBED_PER_REPLY: usize = 16;

/// Closeness in meaning between the user's message and every memory `agent`
/// may read. Memories without a vector are embedded once and the vector is
/// stored encrypted next to them. Empty when the model is unavailable.
fn similar(
    app: &AppHandle,
    state: &AppState,
    brain: &BrainState,
    agent: nexonic_memory_engine::AgentId,
    query: &str,
) -> crate::recall::Similar {
    use nexonic_model_router::embed::{as_passage, as_query, cosine, Embedder};
    let mut out = crate::recall::Similar::new();
    if query.trim().is_empty() {
        return out;
    }
    let Some(path) = find_embed_model(app) else {
        return out;
    };
    let Ok(mut slot) = brain.embedder.lock() else {
        return out;
    };
    if slot.is_none() {
        *slot = Some(Embedder::start(&path).map_err(|e| e.to_string()));
    }
    let Some(Ok(emb)) = slot.as_ref() else {
        return out;
    };
    let mut have = Vec::new();
    let mut missing = Vec::new();
    {
        let Ok(m) = state.memory.lock() else {
            return out;
        };
        for (id, text) in crate::recall::readable(&m, agent, 400) {
            match m.vector(id) {
                Ok(Some(v)) if v.len() == emb.dims() => have.push((id, v)),
                _ => missing.push((id, text)),
            }
        }
    }
    // A few per reply, newest first, so a large backlog never delays an
    // answer; the rest get their vectors over the next replies.
    missing.truncate(EMBED_PER_REPLY);
    for chunk in missing.chunks(EMBED_PER_REPLY) {
        let texts: Vec<String> = chunk.iter().map(|(_, t)| as_passage(t)).collect();
        let Ok(vectors) = emb.embed(&texts) else {
            break;
        };
        if let Ok(mut m) = state.memory.lock() {
            // A note changed or deleted meanwhile must not keep the old meaning.
            let fresh: Vec<_> = chunk
                .iter()
                .zip(vectors)
                .filter(|((id, text), _)| {
                    m.get(nexonic_memory_engine::Reader::User, *id)
                        .is_ok_and(|now| now.text == *text)
                })
                .map(|((id, _), v)| (*id, v))
                .collect();
            let _ = m.put_vectors(&fresh);
            have.extend(fresh);
        }
    }
    let Ok(mut q) = emb.embed(&[as_query(query)]) else {
        return out;
    };
    let q = q.remove(0);
    for (id, v) in have {
        out.insert(id, cosine(&q, &v));
    }
    out
}

fn kv(state: &AppState, key: &str) -> Option<String> {
    state.memory.lock().ok()?.get_value(key).ok().flatten()
}

fn set_kv(state: &AppState, key: &str, value: &str) -> Result<(), String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    m.put(key, value).map_err(|e| e.to_string())
}

fn model_for(state: &AppState, id: &str) -> String {
    kv(state, &format!("brain.model.{id}"))
        .filter(|m| !m.trim().is_empty())
        .or_else(|| provider(id).map(|p| p.default_model.to_string()))
        .unwrap_or_default()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    pub name: &'static str,
    pub licence: &'static str,
    pub size_bytes: u64,
    /// Model file found inside the app or in the app's data folder.
    pub installed: bool,
    /// This build can run it (Metal on Apple Silicon, CPU on Windows & Linux).
    pub supported: bool,
    pub loaded: bool,
    pub context_tokens: Option<u32>,
    /// The embedding model for memory recall by meaning is in this build.
    pub embeddings: bool,
    pub memory_tier: &'static str,
    pub recommended_local: bool,
    pub memory_note: &'static str,
}

fn host_memory_bytes() -> u64 {
    sysinfo::System::new().map_or(0, |mut sys| {
        sys.refresh_memory();
        sys.total_memory()
    })
}

fn host_memory_tier() -> nexonic_model_router::local::MemoryTier {
    nexonic_model_router::local::memory_tier(
        host_memory_bytes(),
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
    )
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: &'static str,
    pub name: &'static str,
    pub free: bool,
    pub note: &'static str,
    pub key_url: &'static str,
    pub default_model: &'static str,
    pub model: String,
    pub presets: &'static [ModelPreset],
    pub sees_pictures: bool,
    pub has_key: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeView {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: String,
    pub model: String,
}

fn runtime_url_for(state: &AppState, kind: LocalRuntimeKind) -> String {
    kv(state, &format!("brain.runtime_url.{}", kind.id()))
        .and_then(|u| validate_loopback_base_url(&u).ok())
        .unwrap_or_else(|| kind.default_base_url().to_string())
}

fn runtime_model_for(state: &AppState, kind: LocalRuntimeKind) -> String {
    kv(state, &format!("brain.runtime_model.{}", kind.id()))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainStatus {
    /// "local", "ollama", "lmstudio", or a provider id.
    pub active: String,
    /// The active brain can answer right now.
    pub ready: bool,
    pub local: LocalStatus,
    pub local_runtimes: Vec<LocalRuntimeView>,
    pub providers: Vec<ProviderView>,
    /// If the chosen brain fails, also try other connected cloud providers
    /// (the on-device brain is always tried first).
    pub fallback_any: bool,
    /// The active brain can look at pictures (screen or camera) too.
    pub pictures: bool,
    /// OpenRouter cost guard state (`false` blocks paid OpenRouter models).
    pub openrouter_allow_paid: bool,
    /// Show step-by-step reasoning and self-check steps on complex asks.
    pub show_reasoning: bool,
    /// M107: pick the brain per task — quick asks on this computer, complex or
    /// picture asks on the user's cloud brain.
    pub auto_route: bool,
}

pub(crate) fn status(app: &AppHandle, state: &AppState, brain: &BrainState) -> BrainStatus {
    let installed = find_model(app).is_some();
    // llama.cpp runs everywhere: Metal on Apple Silicon, CPU on Windows and Linux.
    let supported = true;
    let (loaded, ctx) = brain
        .engine
        .try_lock()
        .map(|e| (e.is_some(), e.as_ref().map(|e| e.context_tokens())))
        .unwrap_or((installed, None));
    let providers: Vec<ProviderView> = PROVIDERS
        .iter()
        .map(|p| {
            let model = model_for(state, p.id);
            let sees_pictures = if p.id == "openrouter" {
                openrouter_picture_models(state).0 || model_sees(state, &model)
            } else {
                accepts_images(p.id, &model)
            };
            ProviderView {
                id: p.id,
                name: p.name,
                free: p.free,
                note: p.note,
                key_url: p.key_url,
                default_model: p.default_model,
                model,
                presets: p.presets,
                sees_pictures,
                has_key: keychain::load_provider_key(p.id).ok().flatten().is_some(),
            }
        })
        .collect();
    let default_active = if installed && supported {
        LOCAL
    } else {
        "openrouter"
    };
    let active = kv(state, ACTIVE_KEY).unwrap_or_else(|| default_active.to_string());
    let pictures = sees_pictures(state, &active);
    let ready = if active == LOCAL {
        installed && supported
    } else if let Some(rt) = LocalRuntimeKind::from_id(&active) {
        !runtime_model_for(state, rt).trim().is_empty()
    } else {
        providers.iter().any(|p| p.id == active && p.has_key)
    };
    let local_runtimes = [LocalRuntimeKind::Ollama, LocalRuntimeKind::LmStudio]
        .into_iter()
        .map(|rt| LocalRuntimeView {
            id: rt.id(),
            name: rt.name(),
            base_url: runtime_url_for(state, rt),
            model: runtime_model_for(state, rt),
        })
        .collect();
    let openrouter_allow_paid = state
        .router
        .lock()
        .map(|r| r.config().allow_paid)
        .unwrap_or(false);
    let tier = host_memory_tier();
    BrainStatus {
        active,
        ready,
        local: LocalStatus {
            name: BUNDLED_MODEL.name,
            licence: BUNDLED_MODEL.licence,
            size_bytes: BUNDLED_MODEL.bytes,
            installed,
            supported,
            loaded,
            context_tokens: ctx,
            embeddings: supported && find_embed_model(app).is_some(),
            memory_tier: tier.label,
            recommended_local: tier.recommended_local,
            memory_note: tier.note,
        },
        local_runtimes,
        providers,
        fallback_any: fallback_any(state),
        pictures,
        openrouter_allow_paid,
        show_reasoning: show_reasoning(state),
        auto_route: auto_route(state),
    }
}

/// Switches to `target` automatically when saving a key or downloading the
/// on-device model if no brain was ready yet.
pub fn should_auto_activate(active: &str, was_ready: bool, target: &str) -> bool {
    !was_ready && active != target
}

pub(crate) fn activate_if_unready(
    app: &AppHandle,
    state: &AppState,
    brain: &BrainState,
    target: &str,
) {
    let prev = status(app, state, brain);
    if should_auto_activate(&prev.active, prev.ready, target) {
        let _ = set_kv(state, ACTIVE_KEY, target);
    }
}

#[tauri::command]
pub fn brain_status(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
) -> BrainStatus {
    status(&app, &state, &brain)
}

#[tauri::command]
pub fn brain_set_active(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    id: String,
) -> Result<BrainStatus, String> {
    if id != LOCAL && LocalRuntimeKind::from_id(&id).is_none() && provider(&id).is_none() {
        return Err(format!("unknown brain: {id}"));
    }
    set_kv(&state, ACTIVE_KEY, &id)?;
    Ok(status(&app, &state, &brain))
}

/// Sets up a brain from the terminal of a Nexo Home: an engine on this computer or a provider.
pub(crate) fn choose(
    app: &AppHandle,
    id: &str,
    key: Option<&str>,
    model: &str,
) -> Result<(), String> {
    let (state, brain) = (app.state::<AppState>(), app.state::<BrainState>());
    if let Some(kind) = LocalRuntimeKind::from_id(id) {
        if model.trim().is_empty() {
            return Err("type the name of the model".into());
        }
        let url = runtime_url_for(&state, kind);
        brain_set_local_runtime(
            app.clone(),
            app.state(),
            app.state(),
            id.into(),
            url,
            model.into(),
            true,
        )?;
        return Ok(());
    }
    if let Some(key) = key {
        brain_save_key(app.clone(), app.state(), app.state(), id.into(), key.into())?;
    }
    if !model.trim().is_empty() {
        brain_set_model(
            app.clone(),
            app.state(),
            app.state(),
            id.into(),
            model.into(),
        )?;
    }
    brain_set_active(app.clone(), state, brain, id.into()).map(|_| ())
}

#[tauri::command]
pub async fn brain_probe_local_engines(app: AppHandle) -> Result<Vec<LocalRuntimeProbe>, String> {
    let state = app.state::<AppState>();
    let ollama_url = runtime_url_for(&state, LocalRuntimeKind::Ollama);
    let lm_url = runtime_url_for(&state, LocalRuntimeKind::LmStudio);
    tauri::async_runtime::spawn_blocking(move || {
        vec![
            probe_local_runtime(LocalRuntimeKind::Ollama, Some(&ollama_url)),
            probe_local_runtime(LocalRuntimeKind::LmStudio, Some(&lm_url)),
        ]
    })
    .await
    .map_err(|e| format!("local runtime scan failed: {e}"))
}

#[tauri::command]
pub fn brain_set_local_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    id: String,
    base_url: String,
    model: String,
    activate: bool,
) -> Result<BrainStatus, String> {
    let kind = LocalRuntimeKind::from_id(&id)
        .ok_or_else(|| format!("unknown local runtime engine: {id}"))?;
    let clean_url = validate_loopback_base_url(&base_url)?;
    let clean_model = model.trim();
    if clean_model.len() > 200 || clean_model.contains(char::is_whitespace) {
        return Err("Model identifier must not contain spaces.".into());
    }
    set_kv(
        &state,
        &format!("brain.runtime_url.{}", kind.id()),
        &clean_url,
    )?;
    set_kv(
        &state,
        &format!("brain.runtime_model.{}", kind.id()),
        clean_model,
    )?;
    if activate && !clean_model.is_empty() {
        set_kv(&state, ACTIVE_KEY, kind.id())?;
    }
    Ok(status(&app, &state, &brain))
}

#[tauri::command]
pub fn brain_set_model(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    id: String,
    model: String,
) -> Result<BrainStatus, String> {
    if provider(&id).is_none() {
        return Err(format!("unknown provider: {id}"));
    }
    let model = model.trim();
    if model.len() > 200 || model.contains(char::is_whitespace) {
        return Err("model id must be a single word such as openrouter/free".into());
    }
    set_kv(&state, &format!("brain.model.{id}"), model)?;
    Ok(status(&app, &state, &brain))
}

#[tauri::command]
pub fn brain_save_key(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    id: String,
    key: String,
) -> Result<BrainStatus, String> {
    if provider(&id).is_none() {
        return Err(format!("unknown provider: {id}"));
    }
    let key = zeroize::Zeroizing::new(key.trim().to_string());
    if key.len() < 8 || key.contains(char::is_whitespace) {
        return Err("that does not look like an API key".into());
    }
    let prev = status(&app, &state, &brain);
    keychain::save_provider_key(&id, &key)?;
    if should_auto_activate(&prev.active, prev.ready, &id) {
        let _ = set_kv(&state, ACTIVE_KEY, &id);
    }
    Ok(status(&app, &state, &brain))
}

/// Verifies either the on-device GGUF model file or a cloud provider key & model.
#[tauri::command]
pub async fn brain_test_provider(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || test_provider_blocking(&app, &id))
        .await
        .map_err(|e| format!("test worker failed: {e}"))?
}

fn test_provider_blocking(app: &AppHandle, id: &str) -> Result<String, String> {
    use std::io::Read;

    if id == LOCAL {
        let path = find_model(app).ok_or_else(|| {
            "On-device model is not downloaded yet. Click Download to install it once.".to_string()
        })?;
        let mut f = std::fs::File::open(&path)
            .map_err(|e| format!("Could not read {}: {e}", BUNDLED_MODEL.name))?;
        let mut magic = [0u8; 4];
        f.read_exact(&mut magic)
            .map_err(|e| format!("Invalid GGUF file: {e}"))?;
        if &magic != b"GGUF" {
            return Err("Model file header is not GGUF; re-download in Intelligence.".into());
        }
        return Ok(format!(
            "{} verified on this computer (ready offline).",
            BUNDLED_MODEL.name
        ));
    }

    if let Some(rt) = LocalRuntimeKind::from_id(id) {
        let state = app.state::<AppState>();
        let base = runtime_url_for(&state, rt);
        let probe = probe_local_runtime(rt, Some(&base));
        if !probe.online {
            return Err(probe
                .error
                .unwrap_or_else(|| format!("{} is not running on {base}.", rt.name())));
        }
        let mut model = runtime_model_for(&state, rt);
        if model.is_empty() {
            if let Some(first) = probe.models.first() {
                model = first.clone();
            } else {
                return Err(format!(
                    "{} is running at {base}, but no model is loaded/pulled yet.",
                    rt.name()
                ));
            }
        }
        let prompt = [
            Message::new(Role::System, "Reply concisely."),
            Message::new(Role::User, "Reply with OK."),
        ];
        let stop = StopFlag::default();
        let opts = GenOptions {
            // Models that think first need room for it before the "OK".
            max_tokens: 1_024,
            temperature: 0.0,
            ..Default::default()
        };
        let mut noop = |_: &str| {};
        let reply = chat_local_runtime(rt, &base, &model, &prompt, opts, &stop, &mut noop)
            .map_err(|e| e.to_string())?;
        return Ok(format!(
            "{} ({}) answered: {}",
            rt.name(),
            model,
            reply.trim()
        ));
    }

    let p = provider(id).ok_or_else(|| format!("unknown provider: {id}"))?;
    let key = keychain::load_provider_key(p.id)?
        .ok_or_else(|| RouterError::MissingKey(p.name.to_string()).to_string())?;
    let state = app.state::<AppState>();
    let model = model_for(&state, p.id);
    if p.id == "openrouter" && !openrouter_allows(&state, &model) {
        return Err(format!(
            "{model} is a paid OpenRouter model and paid models are blocked. Pick a :free model or enable paid models."
        ));
    }
    let prompt = [
        Message::new(Role::System, "Reply concisely."),
        Message::new(Role::User, "Reply with OK."),
    ];
    let stop = StopFlag::default();
    let opts = GenOptions {
        max_tokens: 1_024,
        temperature: 0.0,
        ..Default::default()
    };
    let mut noop = |_: &str| {};
    let reply =
        cloud::chat(p, &key, &model, &prompt, opts, &stop, &mut noop).map_err(|e| e.to_string())?;
    Ok(format!("{model} answered: {}", reply.trim()))
}

#[tauri::command]
pub fn brain_clear_key(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    id: String,
) -> Result<BrainStatus, String> {
    keychain::delete_provider_key(&id)?;
    Ok(status(&app, &state, &brain))
}

#[tauri::command]
pub fn brain_stop(brain: State<'_, BrainState>) {
    brain.stop.stop();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ReplyEvent {
    /// The brain that is answering (shown under the reply) and how many
    /// remembered items it was given.
    Start {
        brain: String,
        remembered: usize,
        /// Set when an earlier brain failed and this one answers instead.
        note: Option<String>,
    },
    Token {
        text: String,
    },
    /// The answer ended at the length limit, not because it was finished.
    Cut,
}

#[derive(Debug, Deserialize)]
pub struct HistoryItem {
    pub role: Role,
    pub content: String,
    /// A picture the user chose to send with this message (data URL).
    #[serde(default)]
    pub images: Vec<String>,
}

/// One reply from Core, streamed. Returns the full text.
#[tauri::command]
pub async fn agent_reply(
    app: AppHandle,
    agent: String,
    history: Vec<HistoryItem>,
    working: Option<bool>,
    on_event: Channel<ReplyEvent>,
) -> Result<String, String> {
    let asked = history
        .iter()
        .rev()
        .find(|h| matches!(h.role, Role::User))
        .map(|h| h.content.clone())
        .unwrap_or_default();
    LAST_CHAT.store(crate::now_secs(), Ordering::Relaxed);
    // You come first: a reply for a goal in the background stops and is asked again later.
    if ALONE.load(Ordering::Acquire) {
        YIELDED.store(true, Ordering::Release);
        app.state::<BrainState>().stop.stop();
    }
    let app2 = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        let how = if working == Some(true) {
            How::Working
        } else {
            How::Chat
        };
        reply_blocking(&app, &agent, history, &on_event, how)
    })
    .await
    .map_err(|e| format!("reply worker failed: {e}"))?;
    if let Ok(reply) = &out {
        // M109: a reply is Reasoning; proposed steps are Planning. The chat
        // itself is saved as a conversation, so these are not journaled twice.
        let q: String = asked.chars().take(90).collect();
        crate::cognition::pulse_later(
            &app2,
            "Reasoning",
            format!("Thought about “{}”", q.trim()),
            false,
        );
        let steps = crate::cognition::plan_steps(reply);
        if steps > 0 {
            crate::cognition::pulse_later(
                &app2,
                "Planning",
                format!("Planned {steps} step{}", if steps == 1 { "" } else { "s" }),
                false,
            );
        }
    }
    out
}

/// When the user last talked with Nexo (seconds): background work keeps out of the way.
static LAST_CHAT: AtomicU64 = AtomicU64::new(0);

/// Whether the user has not talked with Nexo for `secs` seconds.
pub(crate) fn quiet_for(secs: u64) -> bool {
    crate::now_secs().saturating_sub(LAST_CHAT.load(Ordering::Relaxed)) >= secs
}

/// A reply without a window is being made, and it was stopped because the user asked something.
static ALONE: AtomicBool = AtomicBool::new(false);
static YIELDED: AtomicBool = AtomicBool::new(false);

/// Marks work the user is not waiting for, while it holds the brain.
struct Alone;
impl Alone {
    fn start() -> Self {
        YIELDED.store(false, Ordering::Release);
        ALONE.store(true, Ordering::Release);
        Alone
    }
}
impl Drop for Alone {
    fn drop(&mut self) {
        ALONE.store(false, Ordering::Release);
    }
}

/// A reply for work that has no window: the same brain, memory, tools and rules as the chat.
/// `talk` alternates between the user's side (`true`) and Nexo's. Blocking. Steps aside while the
/// user talks with Nexo, and then goes on.
pub(crate) fn ask(app: &AppHandle, talk: &[(bool, String)]) -> Result<String, String> {
    // One of these at a time, so that stopping one never stops another.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut tries = 0;
    loop {
        let history = talk
            .iter()
            .map(|(user, text)| HistoryItem {
                role: if *user { Role::User } else { Role::Assistant },
                content: text.clone(),
                images: Vec::new(),
            })
            .collect();
        let out = reply_blocking(app, "Nexo", history, &Channel::new(|_| Ok(())), How::Alone);
        tries += 1;
        if out.is_ok() || !YIELDED.swap(false, Ordering::AcqRel) || tries >= 6 {
            return out;
        }
        while !quiet_for(20) {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

/// The user's Personality Studio settings, active acquired skills, and, while
/// Computer automation is on, the instruction to propose an ACTION line, ahead
/// of what is recalled.
fn with_custom(
    state: &AppState,
    agent: &str,
    user_text: &str,
    memory: Option<String>,
) -> Option<String> {
    let style = state
        .memory
        .lock()
        .ok()
        .and_then(|m| m.get_value(crate::custom::PERSONALITY_KEY).ok().flatten())
        .and_then(|v| crate::custom::style_note(&v, agent));
    let can_open = state.permissions.lock().is_ok_and(|mut p| {
        matches!(
            p.check(
                &nexonic_permissions::Actor::User,
                nexonic_permissions::Capability::ComputerAutomation,
                None
            ),
            nexonic_permissions::Decision::Allowed
        )
    });
    let has_tools = state.permissions.lock().is_ok_and(|mut p| {
        [
            nexonic_permissions::Capability::FilesAndFolders,
            nexonic_permissions::Capability::WebsiteContext,
            nexonic_permissions::Capability::Applications,
            nexonic_permissions::Capability::Screen,
            nexonic_permissions::Capability::Camera,
            nexonic_permissions::Capability::ComputerAutomation,
        ]
        .iter()
        .any(|c| {
            matches!(
                p.check(&nexonic_permissions::Actor::User, *c, None),
                nexonic_permissions::Decision::Allowed
            )
        })
    });
    let mut out = style.unwrap_or_default();
    if let Some(p) = crate::personalize::prompt_section(state) {
        out.push_str(&p);
    }
    if can_open && !crate::home::on() {
        out.push_str(crate::custom::ACTION_NOTE);
    }
    if has_tools {
        let email = crate::mail::reading_account(state).is_some();
        out.push_str(&crate::custom::tools_note(email, !crate::home::on()));
        // M102: tools of the apps the user connected (MCP servers).
        if let Some(m) = crate::mcp::prompt_section(state) {
            out.push_str(&m);
        }
    }
    if show_reasoning(state) && crate::custom::is_complex_ask(user_text) {
        out.push_str(crate::custom::PLANNING_NOTE);
    }
    if let Some(l) = crate::learn::prompt_section(state) {
        out.push_str(&l);
    }
    if let Some(s) = crate::skills::prompt_section(state, agent, user_text) {
        out.push_str(&s);
    }
    if let Some(o) = crate::tools::outcomes_prompt(state) {
        out.push_str(&o);
    }
    if let Some(r) = crate::rules::rules_prompt(state) {
        out.push_str(&r);
    }
    if let Some(sp) = crate::spaces::spaces_prompt(state) {
        out.push_str(&sp);
    }
    if let Some(m) = memory {
        out.push_str(&m);
    }
    (!out.is_empty()).then_some(out)
}

/// What a reply is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Chat,
    /// A step in an app while the user watches: speed counts.
    Working,
    /// In the background; steps aside for the user.
    Alone,
}

fn reply_blocking(
    app: &AppHandle,
    agent: &str,
    history: Vec<HistoryItem>,
    on_event: &Channel<ReplyEvent>,
    how: How,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let brain = app.state::<BrainState>();
    let _turn = brain.busy.lock().map_err(|e| e.to_string())?;
    brain.stop.reset();
    let _mark = (how == How::Alone).then(Alone::start);

    let history: Vec<Message> = history
        .into_iter()
        .map(|h| Message::new(h.role, h.content).with_images(h.images))
        .collect();
    let st = status(app, &state, &brain);
    let working = how == How::Working;
    let opts = GenOptions {
        quick: working,
        ..Default::default()
    };
    // What the user actually said last (the partner's lines are labelled "[Name]: …").
    let user_text = history
        .iter()
        .rev()
        .find(|m| m.role == Role::User && !m.content.starts_with('['))
        .map(|m| m.content.clone())
        .unwrap_or_default();
    let remembered: Vec<String> = match crate::recall::agent_id(agent) {
        Some(id) => {
            let close = similar(app, &state, &brain, id, &user_text);
            state
                .memory
                .lock()
                .map(|store| crate::recall::recall(&store, id, &user_text, &close))
                .unwrap_or_default()
        }
        None => Vec::new(),
    };
    let section = with_custom(
        &state,
        agent,
        &user_text,
        crate::recall::memory_section(&remembered),
    );

    let local_ready = st.local.installed && st.local.supported;
    let keyed: Vec<&str> = st
        .providers
        .iter()
        .filter(|p| p.has_key)
        .map(|p| p.id)
        .collect();
    let mut order = fallback_order(&st.active, local_ready, &keyed, fallback_any(&state));
    if auto_route(&state) {
        let pictures = history.last().is_some_and(|m| !m.images.is_empty());
        let total: usize = history.iter().map(|m| m.content.len()).sum();
        // Work in an app needs a brain that understands screens, however short the request is.
        let complex = working
            || crate::custom::is_complex_ask(&user_text)
            || user_text.len() > 600
            || total > 12_000;
        order = route(order, &st.active, local_ready, &keyed, pictures, complex);
    }
    let mut failures: Vec<String> = Vec::new();
    let allow_thinking =
        !working && show_reasoning(&state) && crate::custom::is_complex_ask(&user_text);
    for (i, id) in order.iter().enumerate() {
        let note = (i > 0).then(|| format!("{} · answered instead", failures.join(" · ")));
        let streamed = std::cell::Cell::new(false);
        let mut send = |t: &str| {
            streamed.set(true);
            let _ = on_event.send(ReplyEvent::Token {
                text: t.to_string(),
            });
        };
        let attempt = try_brain(
            app,
            &state,
            &brain,
            id,
            agent,
            &history,
            section.as_deref(),
            remembered.len(),
            note,
            opts,
            allow_thinking,
            on_event,
            &mut send,
        );
        match attempt {
            Ok(text) => {
                if brain.stop.was_cut() {
                    let _ = on_event.send(ReplyEvent::Cut);
                }
                return Ok(text);
            }
            // Stopped by the user, or failed part-way through a reply: never
            // start the reply again with another brain.
            Err(e) if e.cancelled || streamed.get() => return Err(e.message),
            Err(e) if i + 1 == order.len() => {
                failures.push(e.message);
                return Err(failures.join(" · "));
            }
            Err(e) => failures.push(e.message),
        }
    }
    Err("no brain is available".into())
}

const ROUTE_KEY: &str = "brain.route";

fn auto_route(state: &AppState) -> bool {
    kv(state, ROUTE_KEY).as_deref() == Some("auto")
}

/// M107: the brain for this task first. Pictures or complex asks go to a cloud
/// brain the user connected (their chosen one if it is a cloud brain); quick asks
/// stay on this computer when it can answer. The rest of `order` stays as fallback.
pub fn route(
    order: Vec<String>,
    active: &str,
    local_ready: bool,
    keyed: &[&str],
    pictures: bool,
    complex: bool,
) -> Vec<String> {
    let first = if (pictures || complex) && !keyed.is_empty() {
        if keyed.contains(&active) {
            active.to_string()
        } else {
            keyed[0].to_string()
        }
    } else if !pictures && !complex && local_ready {
        LOCAL.to_string()
    } else {
        return order;
    };
    let mut out = vec![first.clone()];
    out.extend(order.into_iter().filter(|b| *b != first));
    out
}

#[tauri::command]
pub fn brain_set_auto_route(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    auto: bool,
) -> Result<BrainStatus, String> {
    set_kv(&state, ROUTE_KEY, if auto { "auto" } else { "fixed" })?;
    Ok(status(&app, &state, &brain))
}

/// kv key: "local" (default) falls back only to the on-device brain; "any"
/// also tries the user's other connected cloud providers.
const FALLBACK_KEY: &str = "brain.fallback";

fn fallback_any(state: &AppState) -> bool {
    kv(state, FALLBACK_KEY).as_deref() == Some("any")
}

/// The brains to try, in order. The chosen one first; then the on-device
/// brain (nothing leaves the Mac); then, only if the user allowed it, their
/// other connected cloud providers. A conversation never goes to a cloud
/// provider the user has not connected.
pub fn fallback_order(
    active: &str,
    local_ready: bool,
    keyed: &[&str],
    allow_cloud: bool,
) -> Vec<String> {
    let mut out = vec![active.to_string()];
    if active != LOCAL && local_ready {
        out.push(LOCAL.into());
    }
    if allow_cloud {
        for id in keyed {
            if *id != active {
                out.push((*id).to_string());
            }
        }
    }
    out
}

struct BrainError {
    message: String,
    cancelled: bool,
}

impl From<RouterError> for BrainError {
    fn from(e: RouterError) -> Self {
        Self {
            cancelled: matches!(e, RouterError::Cancelled),
            message: e.to_string(),
        }
    }
}

impl From<String> for BrainError {
    fn from(message: String) -> Self {
        Self {
            message,
            cancelled: false,
        }
    }
}

/// Whether `id` (with its chosen model) can look at pictures.
fn sees_pictures(state: &AppState, id: &str) -> bool {
    if id == LOCAL {
        return false;
    }
    let model = model_for(state, id);
    if id == "openrouter" {
        return openrouter_picture_models(state).0 || model_sees(state, &model);
    }
    accepts_images(id, &model)
}

/// OpenRouter's router models choose a model that fits the request; any
/// other model is judged by the catalogue.
fn model_sees(state: &AppState, model: &str) -> bool {
    model.starts_with("openrouter/")
        || state
            .router
            .lock()
            .map(|r| r.catalogue().iter().any(|m| m.id == model && m.images))
            .unwrap_or(false)
}

/// (any eligible model sees pictures, those models' ids).
fn openrouter_picture_models(state: &AppState) -> (bool, Vec<String>) {
    let now = crate::now_secs();
    let ids: Vec<String> = state
        .router
        .lock()
        .map(|r| {
            r.eligible_models(now)
                .iter()
                .filter(|m| m.images)
                .map(|m| m.id.clone())
                .collect()
        })
        .unwrap_or_default();
    (!ids.is_empty(), ids)
}

/// Drops pictures for a brain that cannot see them (their text stays).
fn without_pictures(messages: Vec<Message>) -> Vec<Message> {
    messages
        .into_iter()
        .map(|m| m.with_images(Vec::new()))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn try_brain(
    app: &AppHandle,
    state: &AppState,
    brain: &BrainState,
    id: &str,
    agent: &str,
    history: &[Message],
    section: Option<&str>,
    remembered: usize,
    note: Option<String>,
    opts: GenOptions,
    allow_thinking: bool,
    on_event: &Channel<ReplyEvent>,
    send: &mut dyn FnMut(&str),
) -> Result<String, BrainError> {
    if id == LOCAL {
        let name = crate::personalize::assistant_name(state);
        let _ = on_event.send(ReplyEvent::Start {
            brain: format!("{} · on this computer", BUNDLED_MODEL.name),
            remembered,
            note,
        });
        let opts = GenOptions {
            max_tokens: GenOptions::LONG_ON_DEVICE,
            ..opts
        };
        // Languages differ a lot in how much room their words take: when it does not fit, less
        // of the conversation goes along instead of giving up.
        let mut tried = Err(BrainError::from("the conversation is too long".to_string()));
        // Last, without the notes on tools and memories: a computer with little memory answers too.
        let ways = [
            (9_000, section),
            (4_500, section),
            (2_000, section),
            (1_500, None),
        ];
        for (budget, section) in ways {
            let messages =
                without_pictures(build_messages_as(agent, &name, history, budget, section)?);
            tried = local_reply_with_thinking(app, brain, messages, opts, allow_thinking, send)
                .map_err(BrainError::from);
            match &tried {
                Err(e) if e.message.contains(nexonic_model_router::local::TOO_LONG) => {}
                _ => break,
            }
        }
        return tried;
    }
    if let Some(rt) = LocalRuntimeKind::from_id(id) {
        let name = crate::personalize::assistant_name(state);
        let messages = without_pictures(build_messages_as(agent, &name, history, 16_000, section)?);
        let base = runtime_url_for(state, rt);
        let model = runtime_model_for(state, rt);
        let _ = on_event.send(ReplyEvent::Start {
            brain: format!("{model} · {} (localhost)", rt.name()),
            remembered,
            note,
        });
        return Ok(chat_local_runtime(
            rt,
            &base,
            &model,
            &messages,
            opts,
            &brain.stop,
            send,
        )?);
    }

    let p = provider(id).ok_or_else(|| format!("unknown provider: {id}"))?;
    let key = keychain::load_provider_key(p.id)?
        .ok_or_else(|| RouterError::MissingKey(p.name.to_string()).to_string())?;
    let model = model_for(state, p.id);
    if p.id == "openrouter" && !openrouter_allows(state, &model) {
        return Err(format!(
            "{model} is a paid OpenRouter model and paid models are off. Use openrouter/free or a :free model, or allow paid models in the OpenRouter settings."
        )
        .into());
    }
    let name = crate::personalize::assistant_name(state);
    let mut messages = build_messages_as(agent, &name, history, 60_000, section)?;
    let pictures = messages.iter().any(|m| !m.images.is_empty());
    if pictures && p.id != "openrouter" && !accepts_images(p.id, &model) {
        messages = without_pictures(messages);
    }
    if p.id != "openrouter" {
        let _ = on_event.send(ReplyEvent::Start {
            brain: format!("{model} · {}", p.name),
            remembered,
            note,
        });
        return Ok(cloud::chat(
            p,
            &key,
            &model,
            &messages,
            opts,
            &brain.stop,
            send,
        )?);
    }

    // OpenRouter: a model that is busy (429) before saying anything goes on
    // cooldown and the next eligible model answers (free-only unless paid
    // models are allowed). Never retried once part of the reply arrived.
    let now = crate::now_secs();
    let models = {
        let mut r = state.router.lock().map_err(|e| e.to_string())?;
        r.clear_expired_cooldowns(now);
        let eligible: Vec<String> = r
            .eligible_models(now)
            .iter()
            .filter(|m| !pictures || m.images)
            .map(|m| m.id.clone())
            .collect();
        let chosen_ok = !pictures
            || model.starts_with("openrouter/")
            || r.catalogue().iter().any(|m| m.id == model && m.images);
        openrouter_attempts(
            &model,
            r.is_on_cooldown(&model, now) || !chosen_ok,
            &eligible,
        )
    };
    // No free model can see the picture right now: answer from its text.
    let messages = if pictures && models.iter().all(|m| !model_sees(state, m)) {
        without_pictures(messages)
    } else {
        messages
    };
    let mut busy: Vec<String> = Vec::new();
    let mut last: Option<RouterError> = None;
    for m in &models {
        let retry_note = (!busy.is_empty())
            .then(|| format!("{} was busy · {m} answered instead", busy.join(", ")));
        let _ = on_event.send(ReplyEvent::Start {
            brain: format!("{m} · {}", p.name),
            remembered,
            note: match (&note, retry_note) {
                (Some(a), Some(b)) => Some(format!("{a} · {b}")),
                (a, b) => a.clone().or(b),
            },
        });
        let mut got_text = false;
        let mut counted = |t: &str| {
            got_text = true;
            send(t);
        };
        match cloud::chat(p, &key, m, &messages, opts, &brain.stop, &mut counted) {
            Err(RouterError::RateLimited(why)) if !got_text => {
                if let Ok(mut r) = state.router.lock() {
                    r.mark_cooldown(m, crate::now_secs());
                }
                busy.push(m.clone());
                last = Some(RouterError::RateLimited(why));
            }
            other => return other.map_err(Into::into),
        }
    }
    Err(last
        .unwrap_or_else(|| {
            RouterError::Provider("No OpenRouter model is available right now.".into())
        })
        .into())
}

/// The OpenRouter models to try for one reply, at most three: the chosen one
/// (unless it is cooling down after a rate limit), then other eligible models.
pub fn openrouter_attempts(chosen: &str, chosen_cooling: bool, eligible: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if !chosen_cooling {
        out.push(chosen.to_string());
    }
    for m in eligible {
        if out.len() >= 3 {
            break;
        }
        if !out.contains(m) && m != chosen {
            out.push(m.clone());
        }
    }
    if out.is_empty() {
        // Everything is cooling down: still try the chosen model once.
        out.push(chosen.to_string());
    }
    out
}

/// Folds old conversation snippets into a few notes with the brain on this
/// Mac (memories never leave the Mac for this). Runs only when an area is
/// full, the on-device brain is available and no reply is in progress.
/// Returns how many snippets were folded.
#[tauri::command]
pub async fn memory_consolidate(app: AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || consolidate_blocking(&app))
        .await
        .map_err(|e| format!("consolidation worker failed: {e}"))?
}

fn consolidate_blocking(app: &AppHandle) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let brain = app.state::<BrainState>();
    let due = {
        let m = state.memory.lock().map_err(|e| e.to_string())?;
        crate::recall::consolidation_due(&m)
    };
    let Some((domain, batch)) = due else {
        return Ok(0);
    };
    // Never delay a reply: skip immediately before checking engine status.
    let Ok(_turn) = brain.busy.try_lock() else {
        return Ok(0);
    };
    let st = status(app, &state, &brain);
    if !(st.local.installed && st.local.supported) {
        return Ok(0);
    }
    brain.stop.reset();
    let _mark = Alone::start();
    let (system, user) = crate::recall::consolidation_request(&batch);
    let messages = vec![
        Message::new(Role::System, system),
        Message::new(Role::User, user),
    ];
    let opts = GenOptions {
        max_tokens: 320,
        temperature: 0.2,
        ..Default::default()
    };
    let text =
        local_reply(app, &brain, messages, opts, &mut |_: &str| {}).map_err(|e| e.to_string())?;
    let notes = crate::recall::parse_notes(&text);
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    crate::recall::apply_consolidation(&mut m, domain, &batch, &notes)
}

/// A short request to the brain on this device in the background (nothing
/// leaves the device). None when it is not available or a reply is running.
pub(crate) fn local_quiet(
    app: &AppHandle,
    (system, user): (String, String),
    max_tokens: u32,
) -> Result<Option<String>, String> {
    let state = app.state::<AppState>();
    let brain = app.state::<BrainState>();
    let Ok(_turn) = brain.busy.try_lock() else {
        return Ok(None);
    };
    let st = status(app, &state, &brain);
    if !(st.local.installed && st.local.supported) {
        return Ok(None);
    }
    brain.stop.reset();
    let _mark = Alone::start();
    let messages = vec![
        Message::new(Role::System, system),
        Message::new(Role::User, user),
    ];
    let opts = GenOptions {
        max_tokens,
        temperature: 0.2,
        ..Default::default()
    };
    match local_reply(app, &brain, messages, opts, &mut |_: &str| {}) {
        Ok(text) => Ok(Some(text)),
        // The user asked something meanwhile: another time.
        Err(RouterError::Cancelled) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

const REASONING_KEY: &str = "brain.reasoning";

fn show_reasoning(state: &AppState) -> bool {
    kv(state, REASONING_KEY).as_deref() != Some("off")
}

#[tauri::command]
pub fn brain_set_fallback(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    any: bool,
) -> Result<BrainStatus, String> {
    set_kv(&state, FALLBACK_KEY, if any { "any" } else { "local" })?;
    Ok(status(&app, &state, &brain))
}

#[tauri::command]
pub fn brain_set_reasoning(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, BrainState>,
    enabled: bool,
) -> Result<BrainStatus, String> {
    set_kv(&state, REASONING_KEY, if enabled { "on" } else { "off" })?;
    Ok(status(&app, &state, &brain))
}

/// Keeps the OpenRouter cost guard: unless paid models are allowed, only free ones are used.
fn openrouter_allows(state: &AppState, model: &str) -> bool {
    is_free_openrouter_model(model)
        || state
            .router
            .lock()
            .map(|r| r.config().allow_paid)
            .unwrap_or(false)
}

pub fn is_free_openrouter_model(model: &str) -> bool {
    model == "openrouter/free" || model.ends_with(":free")
}

fn local_reply(
    app: &AppHandle,
    brain: &BrainState,
    messages: Vec<Message>,
    opts: GenOptions,
    send: &mut dyn FnMut(&str),
) -> Result<String, RouterError> {
    local_reply_with_thinking(app, brain, messages, opts, false, send)
}

fn local_reply_with_thinking(
    app: &AppHandle,
    brain: &BrainState,
    messages: Vec<Message>,
    opts: GenOptions,
    allow_thinking: bool,
    send: &mut dyn FnMut(&str),
) -> Result<String, RouterError> {
    use nexonic_model_router::local::LocalEngine;
    let mut slot = brain
        .engine
        .lock()
        .map_err(|_| RouterError::LocalUnavailable("engine lock poisoned".into()))?;
    if slot.is_none() {
        let path = find_model(app).ok_or_else(|| {
            RouterError::LocalUnavailable("the model is not installed in this build".into())
        })?;
        let tier = host_memory_tier();
        let ovr = crate::finetune::active_override(app);
        let model_path = ovr.tuned_model.unwrap_or(path);
        *slot = Some(LocalEngine::start_with_lora(
            &model_path,
            tier.max_kv,
            ovr.lora_adapter.as_deref(),
        )?);
    }
    let engine = slot.as_ref().expect("engine was just loaded");
    engine.chat_with_thinking(
        messages,
        opts,
        allow_thinking,
        Arc::clone(&brain.stop),
        send,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(role: Role, s: &str) -> Message {
        Message::new(role, s)
    }

    #[test]
    fn pictures_stay_with_the_users_message() {
        let h = vec![
            m(Role::User, "Look at this"),
            m(Role::User, "What is it?").with_images(vec!["data:image/jpeg;base64,QQ==".into()]),
        ];
        let out = build_messages("Nexo", &h, 10_000, None).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].images.len(), 1);
        assert!(without_pictures(out).iter().all(|x| x.images.is_empty()));
    }

    #[test]
    fn a_long_page_is_shortened_and_what_came_before_stays() {
        let page = format!("START {} END", "پرواز ".repeat(9_000));
        let h = [
            m(Role::User, "Compare the two pages"),
            m(Role::Assistant, "Reading them."),
            m(Role::User, &page),
            m(Role::Assistant, "Next."),
            m(Role::User, &page),
        ];
        let kept = fit(&h, 20_000);
        assert_eq!(kept.len(), 5);
        assert_eq!(kept[0].content, "Compare the two pages");
        assert!(kept.iter().map(|m| m.content.len()).sum::<usize>() <= 20_000);
        for i in [2, 4] {
            assert!(kept[i].content.starts_with("START") && kept[i].content.ends_with("END"));
            assert!(kept[i].content.contains("shortened"));
        }
        // The newest is never dropped, however little room there is.
        assert_eq!(fit(&h, 100).len(), 1);
        assert_eq!(shorten("abc", 3), "abc");
    }

    #[test]
    fn nexo_knows_the_day_and_the_time() {
        let out = build_messages("Nexo", &[m(Role::User, "hi")], 1_000, None).unwrap();
        let year = jiff::Zoned::now().strftime("%Y").to_string();
        assert!(out[0].content.contains("It is ") && out[0].content.contains(&year));
    }

    #[test]
    fn persona_exists_for_nexo() {
        assert!(persona("Nexo").unwrap().contains("You are Nexo,"));
        assert!(persona("Bob").is_err());
    }

    #[test]
    fn messages_keep_system_first_and_end_on_user() {
        let h = vec![
            m(Role::Assistant, "orphan reply"),
            m(Role::User, "hi"),
            m(Role::Assistant, "hello"),
            m(Role::User, "how are you?"),
        ];
        let out = build_messages("Nexo", &h, 10_000, None).unwrap();
        assert_eq!(out[0].role, Role::System);
        assert_eq!(out[1], m(Role::User, "hi"));
        assert_eq!(out.last().unwrap(), &m(Role::User, "how are you?"));
    }

    #[test]
    fn messages_trim_old_turns_to_budget() {
        let long = "x".repeat(400);
        let mut h = Vec::new();
        for _ in 0..10 {
            h.push(m(Role::User, &long));
            h.push(m(Role::Assistant, &long));
        }
        h.push(m(Role::User, "latest"));
        let out = build_messages("Nexo", &h, 1_000, None).unwrap();
        assert!(out.len() < 6);
        assert_eq!(out.last().unwrap().content, "latest");
    }

    #[test]
    fn consecutive_turns_are_merged() {
        let h = vec![m(Role::User, "hi"), m(Role::User, "follow up")];
        let out = build_messages("Nexo", &h, 1000, None).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].content, "hi\n\nfollow up");
    }

    #[test]
    fn openrouter_tries_other_models_when_busy() {
        let eligible: Vec<String> = ["openrouter/free", "a:free", "b:free", "c:free"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            openrouter_attempts("a:free", false, &eligible),
            vec!["a:free", "openrouter/free", "b:free"]
        );
        // The chosen model is cooling down: start with the others.
        assert_eq!(
            openrouter_attempts("a:free", true, &eligible),
            vec!["openrouter/free", "b:free", "c:free"]
        );
        // Nothing else eligible: still one honest try.
        assert_eq!(openrouter_attempts("a:free", true, &[]), vec!["a:free"]);
    }

    #[test]
    fn openrouter_free_models_are_recognised() {
        assert!(is_free_openrouter_model("openrouter/free"));
        assert!(is_free_openrouter_model("nvidia/nemotron-3-ultra:free"));
        assert!(!is_free_openrouter_model("anthropic/claude-sonnet-5-5"));
    }

    #[test]
    fn remembered_items_go_into_the_system_prompt() {
        let out = build_messages(
            "Nexo",
            &[m(Role::User, "hi")],
            1000,
            Some("\n\n- likes tea"),
        )
        .unwrap();
        assert!(out[0].content.starts_with("You are Nexo"));
        assert!(out[0].content.ends_with("- likes tea"));
    }

    #[test]
    fn routes_each_task_to_the_right_brain() {
        let base = || vec!["openai".to_string(), "local".to_string()];
        // quick ask: this computer first
        assert_eq!(
            route(base(), "openai", true, &["openai"], false, false),
            vec!["local", "openai"]
        );
        // complex or picture ask: the cloud brain first
        assert_eq!(
            route(
                vec!["local".into()],
                "local",
                true,
                &["anthropic"],
                false,
                true
            ),
            vec!["anthropic", "local"]
        );
        assert_eq!(
            route(base(), "openai", true, &["openai"], true, false),
            vec!["openai", "local"]
        );
        // no cloud brain: unchanged
        assert_eq!(
            route(vec!["local".into()], "local", true, &[], true, true),
            vec!["local"]
        );
    }

    #[test]
    fn fallback_prefers_the_mac_and_respects_consent() {
        // Cloud fails → the on-device brain; other clouds only when allowed.
        assert_eq!(
            fallback_order("openai", true, &["openai", "openrouter"], false),
            vec!["openai", "local"]
        );
        assert_eq!(
            fallback_order("openai", true, &["openai", "openrouter"], true),
            vec!["openai", "local", "openrouter"]
        );
        // No model on this Mac and no consent: nothing else is tried.
        assert_eq!(
            fallback_order("openai", false, &["openai", "deepseek"], false),
            vec!["openai"]
        );
        // The on-device brain fails → cloud only with consent and a key.
        assert_eq!(
            fallback_order("local", true, &["openrouter"], false),
            vec!["local"]
        );
        assert_eq!(
            fallback_order("local", true, &["openrouter"], true),
            vec!["local", "openrouter"]
        );
        assert_eq!(fallback_order("local", true, &[], true), vec!["local"]);
    }

    #[test]
    fn auto_activates_only_when_no_brain_was_ready() {
        assert!(should_auto_activate("openrouter", false, "gemini"));
        assert!(should_auto_activate("openrouter", false, "local"));
        assert!(!should_auto_activate("local", true, "gemini"));
        assert!(!should_auto_activate("gemini", false, "gemini"));
    }

    #[test]
    fn history_must_end_with_user() {
        assert!(build_messages("Nexo", &[m(Role::Assistant, "hi")], 1000, None).is_err());
        let named = build_messages_as("Nexo", "Nova", &[m(Role::User, "hi")], 1000, None).unwrap();
        assert!(named[0].content.starts_with("You are Nova,"));
        assert!(named[0].content.contains("Nexonic AI"));
        assert!(!named[0].content.contains("You are Nexo"));
    }
}
