//! Sandboxed Browser / Visual CUA Runner & Zero-Exposure Credential Handoff (M72).
//!
//! Runs bounded web/DOM inspection workflows (max 8 steps) inside an isolated
//! `<app_data_dir>/cua-sandbox` directory with SSRF protection, Pause/Resume/Abort
//! controls, M68 Custom Rules + Emergency Stop checks, and OS-keyring-only
//! autofill handoff (`keychain.rs`) so secrets never enter SQLite, logs, or LLM prompts.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_permissions::{Actor, Capability, Decision, ExecutionMode, Permissions};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::context::{fetch_website_text_sync, web_url};
use crate::keychain::{delete_provider_key, load_provider_key, mask_key, save_provider_key};
use crate::rules::{evaluate_preflight, load_rules};
use crate::triggers::record_timeline_in_mem;
use crate::AppState;

const SESSIONS_KEY: &str = "cua.sessions";
const ACTIVE_SESSION_KEY: &str = "cua.active_id";
const VAULT_META_KEY: &str = "cua.vault_meta";
pub const MAX_SANDBOX_STEPS: usize = 8;
const MAX_SAVED_SESSIONS: usize = 10;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn next_id(prefix: &str) -> String {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_secs())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStepInput {
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStepResult {
    pub index: usize,
    pub kind: String,
    pub target: String,
    pub status: String,
    pub detail: String,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxSession {
    pub id: String,
    pub goal: String,
    pub url: String,
    pub workspace_path: String,
    pub status: String,
    pub steps: Vec<SandboxStepInput>,
    pub next_index: usize,
    pub results: Vec<SandboxStepResult>,
    pub dom_preview: String,
    #[serde(default)]
    pub auth_domain: Option<String>,
    #[serde(default)]
    pub paused_reason: Option<String>,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSecretMeta {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub username: String,
    pub source: String,
    pub masked_preview: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxState {
    pub sessions: Vec<SandboxSession>,
    #[serde(default)]
    pub active_id: Option<String>,
    pub vault: Vec<VaultSecretMeta>,
}

fn sandbox_workspace_dir(app_data_dir: &Path) -> Result<String, String> {
    let dir = app_data_dir.join("cua-sandbox");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Sandbox dir error: {e}"))?;
    Ok(dir.to_string_lossy().into_owned())
}

pub fn load_sandbox_state_in_mem(mem: &PersistentMemory) -> SandboxState {
    let sessions = mem
        .get_value(SESSIONS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<SandboxSession>>(&raw).ok())
        .unwrap_or_default();
    let active_id = mem
        .get_value(ACTIVE_SESSION_KEY)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let vault = mem
        .get_value(VAULT_META_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<VaultSecretMeta>>(&raw).ok())
        .unwrap_or_default();
    SandboxState {
        sessions,
        active_id,
        vault,
    }
}

fn save_sessions_in_mem(
    mem: &mut PersistentMemory,
    sessions: &[SandboxSession],
    active_id: Option<&str>,
) -> Result<(), String> {
    let trimmed = if sessions.len() > MAX_SAVED_SESSIONS {
        &sessions[sessions.len() - MAX_SAVED_SESSIONS..]
    } else {
        sessions
    };
    let json = serde_json::to_string(trimmed).map_err(|e| e.to_string())?;
    mem.put(SESSIONS_KEY, &json).map_err(|e| e.to_string())?;
    mem.put(ACTIVE_SESSION_KEY, active_id.unwrap_or(""))
        .map_err(|e| e.to_string())
}

fn save_vault_meta_in_mem(
    mem: &mut PersistentMemory,
    vault: &[VaultSecretMeta],
) -> Result<(), String> {
    let json = serde_json::to_string(vault).map_err(|e| e.to_string())?;
    mem.put(VAULT_META_KEY, &json).map_err(|e| e.to_string())
}

fn url_domain(raw: &str) -> Result<String, String> {
    let normalized = web_url(raw)?;
    let without_scheme = normalized
        .strip_prefix("https://")
        .or_else(|| normalized.strip_prefix("http://"))
        .unwrap_or(&normalized);
    let host = without_scheme
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err("URL domain could not be parsed.".into());
    }
    Ok(host)
}

pub fn validate_sandbox_steps(steps: &[SandboxStepInput]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("Add at least 1 sandbox browser step.".into());
    }
    if steps.len() > MAX_SANDBOX_STEPS {
        return Err(format!(
            "Sandboxed CUA workflow allows at most {MAX_SANDBOX_STEPS} steps."
        ));
    }
    for s in steps {
        match s.kind.as_str() {
            "navigate" => {
                web_url(&s.target)?;
            }
            "extract_dom" | "click_selector" | "type_field" | "scroll" | "verify_text"
            | "auth_handoff" => {
                if s.target.trim().is_empty() {
                    return Err(format!("Sandbox step '{}' needs a target.", s.kind));
                }
            }
            other => {
                return Err(format!(
                    "Unsupported sandbox step '{other}'. Allowed: navigate, extract_dom, click_selector, type_field, scroll, verify_text, auth_handoff."
                ));
            }
        }
    }
    Ok(())
}

pub fn authorize_sandbox_step(
    perms: &mut Permissions,
    rules: &crate::rules::CustomRulesState,
    kind: &str,
    target: &str,
    goal: &str,
) -> Result<(), String> {
    if perms.is_stopped() {
        return Err("Emergency stop is active.".into());
    }
    let cap = match kind {
        "navigate" | "extract_dom" | "verify_text" | "scroll" => Capability::WebsiteContext,
        "click_selector" | "type_field" | "auth_handoff" => Capability::ComputerAutomation,
        _ => return Err(format!("Unsupported sandbox step '{kind}'.")),
    };
    if !matches!(
        perms.check(&Actor::Agent("nexo".into()), cap, Some(target)),
        Decision::Allowed
    ) {
        return Err(format!(
            "Turn on {} permission in Awareness or Computer Control first.",
            if matches!(cap, Capability::WebsiteContext) {
                "Website context"
            } else {
                "Computer automation"
            }
        ));
    }
    let preflight_kind = match kind {
        "navigate" | "extract_dom" | "verify_text" | "scroll" => "fetch_web",
        _ => "action",
    };
    let verdict = evaluate_preflight(
        perms,
        rules,
        ExecutionMode::Interactive,
        preflight_kind,
        target,
        goal,
    );
    if verdict.verdict == "deny" {
        return Err(verdict.reason);
    }
    Ok(())
}

fn handoff_key(id: &str) -> String {
    format!("handoff:{id}")
}

fn run_session_steps(
    session: &mut SandboxSession,
    perms_lock: &std::sync::Mutex<nexonic_permissions::Permissions>,
    rules: &crate::rules::CustomRulesState,
    handoff_id: Option<&str>,
    vault: &[VaultSecretMeta],
) {
    while session.next_index < session.steps.len() {
        let idx = session.next_index;
        let step = session.steps[idx].clone();
        {
            let Ok(mut perms) = perms_lock.lock() else {
                session.status = "stopped".into();
                session.paused_reason = Some("Permissions lock poisoned.".into());
                break;
            };
            if perms.is_stopped() {
                session.status = "stopped".into();
                session.paused_reason = Some("Halted immediately by Emergency Stop.".into());
                break;
            }
            if let Err(err) =
                authorize_sandbox_step(&mut perms, rules, &step.kind, &step.target, &session.goal)
            {
                session.status = "paused_by_user".into();
                session.paused_reason = Some(err.clone());
                session.results.push(SandboxStepResult {
                    index: idx,
                    kind: step.kind,
                    target: step.target,
                    status: "blocked".into(),
                    detail: err,
                    elapsed_ms: 0,
                });
                break;
            }
        }

        let started = Instant::now();
        match step.kind.as_str() {
            "auth_handoff" => {
                let target_domain = url_domain(&session.url).unwrap_or_default();
                if let Some(hid) = handoff_id {
                    let meta = vault.iter().find(|v| v.id == hid);
                    let domain_matches = meta
                        .map(|m| {
                            target_domain == m.domain
                                || target_domain.ends_with(&format!(".{}", m.domain))
                        })
                        .unwrap_or(false);
                    if !domain_matches {
                        session.status = "paused_for_auth".into();
                        session.auth_domain = Some(target_domain.clone());
                        session.paused_reason = Some(format!(
                            "Selected vault entry does not match sandbox domain '{target_domain}'."
                        ));
                        break;
                    }
                    // Load secret ephemerally into Zeroizing buffer; verify non-empty and drop immediately.
                    match load_provider_key(&handoff_key(hid)) {
                        Ok(Some(secret)) if !secret.is_empty() => {
                            let label = meta.map(|m| m.label.as_str()).unwrap_or("vault entry");
                            let src = meta.map(|m| m.source.as_str()).unwrap_or("os_vault");
                            drop(secret);
                            session.results.push(SandboxStepResult {
                                index: idx,
                                kind: step.kind,
                                target: target_domain,
                                status: "warning".into(),
                                detail: format!(
                                    "The saved sign-in '{label}' ({src}) fits this site and stays in your OS vault. This sandbox reads pages only, so it did not sign in."
                                ),
                                elapsed_ms: started.elapsed().as_millis() as u64,
                            });
                            session.auth_domain = None;
                            session.paused_reason = None;
                            session.next_index += 1;
                            continue;
                        }
                        Ok(_) => {
                            session.status = "paused_for_auth".into();
                            session.auth_domain = Some(target_domain);
                            session.paused_reason = Some(
                                "Vault secret missing in OS keystore; re-save or sign in manually."
                                    .into(),
                            );
                            break;
                        }
                        Err(e) => {
                            session.status = "paused_for_auth".into();
                            session.auth_domain = Some(target_domain);
                            session.paused_reason = Some(e);
                            break;
                        }
                    }
                } else {
                    session.status = "paused_for_auth".into();
                    session.auth_domain = Some(target_domain.clone());
                    session.paused_reason = Some(format!(
                        "Paused at auth boundary on '{target_domain}'. Approve an OS vault handoff or complete sign-in to resume."
                    ));
                    break;
                }
            }
            "navigate" => match fetch_website_text_sync(&step.target) {
                Ok(page) => {
                    session.url = step.target.clone();
                    session.dom_preview = page.text.chars().take(600).collect();
                    session.results.push(SandboxStepResult {
                        index: idx,
                        kind: step.kind,
                        target: step.target,
                        status: "done".into(),
                        detail: format!("Loaded {} in isolated sandbox.", page.label),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    });
                    session.next_index += 1;
                }
                Err(err) => {
                    session.status = "paused_by_user".into();
                    session.paused_reason = Some(err.clone());
                    session.results.push(SandboxStepResult {
                        index: idx,
                        kind: step.kind,
                        target: step.target,
                        status: "error".into(),
                        detail: err,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    });
                    break;
                }
            },
            "extract_dom" => {
                if session.dom_preview.is_empty() {
                    if let Ok(page) = fetch_website_text_sync(&session.url) {
                        session.dom_preview = page.text.chars().take(600).collect();
                    }
                }
                let chars = session.dom_preview.chars().count();
                session.results.push(SandboxStepResult {
                    index: idx,
                    kind: step.kind,
                    target: step.target,
                    status: "done".into(),
                    detail: format!("Extracted {chars} DOM text chars in isolated buffer."),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
                session.next_index += 1;
            }
            "verify_text" => {
                let needle = step
                    .value
                    .as_deref()
                    .unwrap_or(&step.target)
                    .trim()
                    .to_string();
                let found = !needle.is_empty()
                    && session
                        .dom_preview
                        .to_ascii_lowercase()
                        .contains(&needle.to_ascii_lowercase());
                session.results.push(SandboxStepResult {
                    index: idx,
                    kind: step.kind,
                    target: step.target,
                    status: if found { "done" } else { "warning" }.into(),
                    detail: if found {
                        format!("Verified '{needle}' present in sandbox DOM preview.")
                    } else {
                        format!("'{needle}' not matched in initial DOM snapshot.")
                    },
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
                session.next_index += 1;
            }
            "click_selector" | "type_field" | "scroll" => {
                // The sandbox reads pages; it has no live page to act on. Say so instead of
                // reporting work that did not happen.
                let what = match step.kind.as_str() {
                    "type_field" => "Typing into a field",
                    "scroll" => "Scrolling",
                    _ => "Clicking",
                };
                let note = format!(
                    "{what} was not carried out: this sandbox reads pages only. Use Watch mode for steps in your own browser."
                );
                session.results.push(SandboxStepResult {
                    index: idx,
                    kind: step.kind,
                    target: step.target,
                    status: "warning".into(),
                    detail: note,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                });
                session.next_index += 1;
            }
            _ => {
                session.next_index += 1;
            }
        }
    }

    if session.next_index >= session.steps.len()
        && session.status != "paused_for_auth"
        && session.status != "paused_by_user"
        && session.status != "stopped"
    {
        session.status = "completed".into();
        session.paused_reason = None;
    }
    session.updated_at = now_secs();
}

/// Prompt snippet describing active sandbox domain ONLY (zero credentials/secrets ever included).
pub fn sandbox_prompt(state: &AppState) -> String {
    let mem = match state.memory.lock() {
        Ok(g) => g,
        Err(_) => return String::new(),
    };
    let st = load_sandbox_state_in_mem(&mem);
    let Some(active_id) = st.active_id else {
        return String::new();
    };
    let Some(s) = st.sessions.into_iter().find(|x| x.id == active_id) else {
        return String::new();
    };
    format!(
        "## Sandboxed Visual Browser (`CUA`) Session\nGoal: {} | URL: {} | Status: {} ({}/{} steps completed). Credentials stay isolated inside OS keystore and are never readable in chat context.",
        s.goal,
        s.url,
        s.status,
        s.next_index,
        s.steps.len()
    )
}

fn emit_changed(app: &AppHandle, st: &SandboxState) {
    let _ = app.emit("sandbox-changed", st);
}

#[tauri::command]
pub fn sandbox_state(state: State<'_, AppState>) -> Result<SandboxState, String> {
    let mem = state
        .memory
        .lock()
        .map_err(|_| "Lock poisoned".to_string())?;
    Ok(load_sandbox_state_in_mem(&mem))
}

#[tauri::command]
pub async fn sandbox_start(
    app: AppHandle,
    goal: String,
    url: String,
    steps: Vec<SandboxStepInput>,
) -> Result<SandboxState, String> {
    // Pages can take seconds to answer: never on the window's own thread.
    tauri::async_runtime::spawn_blocking(move || start_blocking(&app, &goal, &url, steps))
        .await
        .map_err(|e| e.to_string())?
}

fn start_blocking(
    app: &AppHandle,
    goal: &str,
    url: &str,
    steps: Vec<SandboxStepInput>,
) -> Result<SandboxState, String> {
    let state = app.state::<AppState>();
    let goal_clean = goal.trim().to_string();
    if goal_clean.is_empty() {
        return Err("Provide a goal for the sandboxed CUA workflow.".into());
    }
    let clean_url = web_url(url)?;
    validate_sandbox_steps(&steps)?;

    let app_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("App data dir error: {e}"))?;
    let workspace_path = sandbox_workspace_dir(&app_dir)?;

    let mut session = SandboxSession {
        id: next_id("cua"),
        goal: goal_clean.clone(),
        url: clean_url.clone(),
        workspace_path,
        status: "running".into(),
        steps,
        next_index: 0,
        results: Vec::new(),
        dom_preview: String::new(),
        auth_domain: None,
        paused_reason: None,
        updated_at: now_secs(),
    };

    let (vault, rules) = {
        let mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        (load_sandbox_state_in_mem(&mem).vault, load_rules(&mem))
    };

    run_session_steps(&mut session, &state.permissions, &rules, None, &vault);

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        let active_id = Some(session.id.clone());
        let status = session.status.clone();
        st.sessions.push(session);
        save_sessions_in_mem(&mut mem, &st.sessions, active_id.as_deref())?;
        record_timeline_in_mem(
            &mut mem,
            "tool",
            &format!("Sandbox CUA: {goal_clean}"),
            &format!("{clean_url} ({status})"),
            &status,
            None,
        );
        load_sandbox_state_in_mem(&mem)
    };

    emit_changed(app, &next);
    Ok(next)
}

#[tauri::command]
pub fn sandbox_pause(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SandboxState, String> {
    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        let s = st
            .sessions
            .iter_mut()
            .find(|x| x.id == session_id)
            .ok_or_else(|| "Sandbox session not found.".to_string())?;
        s.status = "paused_by_user".into();
        s.paused_reason = Some("Paused by user.".into());
        s.updated_at = now_secs();
        save_sessions_in_mem(&mut mem, &st.sessions, st.active_id.as_deref())?;
        st
    };
    emit_changed(&app, &next);
    Ok(next)
}

#[tauri::command]
pub async fn sandbox_resume(
    app: AppHandle,
    session_id: String,
    handoff_id: Option<String>,
) -> Result<SandboxState, String> {
    tauri::async_runtime::spawn_blocking(move || resume_blocking(&app, &session_id, handoff_id))
        .await
        .map_err(|e| e.to_string())?
}

fn resume_blocking(
    app: &AppHandle,
    session_id: &str,
    handoff_id: Option<String>,
) -> Result<SandboxState, String> {
    let state = app.state::<AppState>();
    let (mut session, rules, vault) = {
        let mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let st = load_sandbox_state_in_mem(&mem);
        let s = st
            .sessions
            .into_iter()
            .find(|x| x.id == session_id)
            .ok_or_else(|| "Sandbox session not found.".to_string())?;
        (s, load_rules(&mem), st.vault)
    };

    session.status = "running".into();
    run_session_steps(
        &mut session,
        &state.permissions,
        &rules,
        handoff_id.as_deref(),
        &vault,
    );

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        if let Some(pos) = st.sessions.iter().position(|x| x.id == session.id) {
            if st.sessions[pos].status == "paused_by_user" && session.status == "completed" {
                st.sessions[pos].updated_at = now_secs();
            } else {
                st.sessions[pos] = session;
            }
        }
        save_sessions_in_mem(&mut mem, &st.sessions, Some(session_id))?;
        st
    };
    emit_changed(app, &next);
    Ok(next)
}

#[tauri::command]
pub fn sandbox_abort(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SandboxState, String> {
    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        let s = st
            .sessions
            .iter_mut()
            .find(|x| x.id == session_id)
            .ok_or_else(|| "Sandbox session not found.".to_string())?;
        s.status = "stopped".into();
        s.paused_reason = Some("Aborted by user.".into());
        s.updated_at = now_secs();
        save_sessions_in_mem(&mut mem, &st.sessions, st.active_id.as_deref())?;
        st
    };
    emit_changed(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn sandbox_reset_workspace(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SandboxState, String> {
    if let Ok(app_dir) = app.path().app_data_dir() {
        let dir = app_dir.join("cua-sandbox");
        if dir.exists() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        let _ = std::fs::create_dir_all(&dir);
    }

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        save_sessions_in_mem(&mut mem, &[], None)?;
        load_sandbox_state_in_mem(&mem)
    };
    emit_changed(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn vault_save_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    label: String,
    domain: String,
    username: String,
    secret: String,
    source: Option<String>,
) -> Result<SandboxState, String> {
    let clean_label = label.trim().to_string();
    let mut clean_domain = domain.trim().to_ascii_lowercase();
    if let Some(rest) = clean_domain
        .strip_prefix("https://")
        .or_else(|| clean_domain.strip_prefix("http://"))
    {
        clean_domain = rest.to_string();
    }
    clean_domain = clean_domain
        .split('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let valid_domain = !clean_domain.is_empty()
        && clean_domain.contains('.')
        && !clean_domain.starts_with('.')
        && !clean_domain.ends_with('.')
        && !clean_domain.contains("..")
        && clean_domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let clean_user = username.trim().to_string();
    if clean_label.is_empty() || !valid_domain {
        return Err("Provide a vault label and a valid domain host (e.g. github.com).".into());
    }
    if secret.trim().is_empty() {
        return Err("Secret value must not be empty.".into());
    }
    let clean_source = match source.as_deref().unwrap_or("os_vault") {
        "onepassword_cli" => "onepassword_cli",
        "manual_handoff" => "manual_handoff",
        _ => "os_vault",
    };

    let id = next_id("cred");
    save_provider_key(&handoff_key(&id), secret.trim())?;
    let meta = VaultSecretMeta {
        id,
        label: clean_label,
        domain: clean_domain.clone(),
        username: clean_user,
        source: clean_source.to_string(),
        masked_preview: mask_key(secret.trim()),
        updated_at: now_secs(),
    };

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        st.vault.push(meta);
        save_vault_meta_in_mem(&mut mem, &st.vault)?;
        record_timeline_in_mem(
            &mut mem,
            "rule",
            &format!("OS Vault credential stored ({clean_domain})"),
            "Zero-exposure handoff entry added; secret stored only in OS keyring.",
            "done",
            None,
        );
        st
    };
    emit_changed(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn vault_delete_secret(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<SandboxState, String> {
    let _ = delete_provider_key(&handoff_key(&id));
    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_sandbox_state_in_mem(&mem);
        st.vault.retain(|v| v.id != id);
        save_vault_meta_in_mem(&mut mem, &st.vault)?;
        st
    };
    emit_changed(&app, &next);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexonic_permissions::Scope;

    #[test]
    fn zero_exposure_vault_never_leaks_secret_into_meta_or_traces() {
        let dir = std::env::temp_dir().join(format!("nx-m72-vault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut mem = PersistentMemory::open(&dir.join("mem.db"), &[7u8; 32]).unwrap();

        let raw_secret = "super-secret-password-9988";
        let meta = VaultSecretMeta {
            id: "cred-1".into(),
            label: "GitHub Dev".into(),
            domain: "github.com".into(),
            username: "nexo@example.com".into(),
            source: "os_vault".into(),
            masked_preview: mask_key(raw_secret),
            updated_at: 100,
        };
        save_vault_meta_in_mem(&mut mem, &[meta]).unwrap();
        let stored_raw = mem.get_value(VAULT_META_KEY).unwrap().unwrap();
        assert!(!stored_raw.contains(raw_secret));
        assert!(!stored_raw.contains("password"));
        assert!(stored_raw.contains(&mask_key(raw_secret)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sandbox_cua_blocks_private_urls_and_enforces_pause_resume_and_rules() {
        // SSRF check must reject localhost & cloud metadata
        assert!(validate_sandbox_steps(&[SandboxStepInput {
            kind: "navigate".into(),
            target: "http://127.0.0.1:1420".into(),
            value: None,
        }])
        .is_err());
        assert!(validate_sandbox_steps(&[SandboxStepInput {
            kind: "navigate".into(),
            target: "http://169.254.169.254/latest".into(),
            value: None,
        }])
        .is_err());

        // Over 8 steps must fail validation
        let nine = vec![
            SandboxStepInput {
                kind: "scroll".into(),
                target: "down".into(),
                value: None,
            };
            9
        ];
        assert!(validate_sandbox_steps(&nine).is_err());

        let mut perms = Permissions::new();
        let rules = crate::rules::CustomRulesState::default();
        // Denied before WebsiteContext is granted
        assert!(
            authorize_sandbox_step(&mut perms, &rules, "scroll", "down", "check site").is_err()
        );

        perms
            .grant(&Actor::User, Capability::WebsiteContext, Scope::Any)
            .unwrap();
        perms
            .grant(&Actor::User, Capability::ComputerAutomation, Scope::Any)
            .unwrap();
        assert!(authorize_sandbox_step(&mut perms, &rules, "scroll", "down", "check site").is_ok());

        // Auth handoff without an approved ID must pause at auth boundary (never auto-skip)
        let mut session = SandboxSession {
            id: "cua-test".into(),
            goal: "Sign in check".into(),
            url: "https://example.com/login".into(),
            workspace_path: "/tmp".into(),
            status: "running".into(),
            steps: vec![
                SandboxStepInput {
                    kind: "scroll".into(),
                    target: "down".into(),
                    value: None,
                },
                SandboxStepInput {
                    kind: "auth_handoff".into(),
                    target: "login form".into(),
                    value: None,
                },
            ],
            next_index: 0,
            results: Vec::new(),
            dom_preview: String::new(),
            auth_domain: None,
            paused_reason: None,
            updated_at: 1,
        };
        let perms_lock = std::sync::Mutex::new(perms);
        run_session_steps(&mut session, &perms_lock, &rules, None, &[]);
        assert_eq!(session.status, "paused_for_auth");
        assert_eq!(session.next_index, 1);
        // Steps it cannot do are never reported as done.
        assert_eq!(session.results[0].status, "warning");
        assert!(session.results[0].detail.contains("not carried out"));
        assert_eq!(session.auth_domain.as_deref(), Some("example.com"));

        // Emergency stop immediately halts sandbox execution
        let mut perms = perms_lock.into_inner().unwrap();
        perms.emergency_stop();
        assert!(
            authorize_sandbox_step(&mut perms, &rules, "scroll", "down", "check site").is_err()
        );
    }
}
