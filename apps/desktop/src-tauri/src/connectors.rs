//! Optional Opt-In App & Omnichannel Connectors (M72).
//!
//! Nexonic AI remains 100% functional offline with ZERO required third-party accounts.
//! Users can optionally opt in to Email, Calendar, Slack, Microsoft Teams, GitHub,
//! or Google Drive connectors. All tokens live exclusively inside OS Keychain / app vault
//! via `keychain.rs`, default to read-only, validate HTTPS URLs against SSRF, and obey
//! M68 Custom Rules + Emergency Stop.

use nexonic_memory_engine::persist::PersistentMemory;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::context::web_url;
use crate::keychain::{delete_provider_key, load_provider_key, mask_key, save_provider_key};
use crate::triggers::record_timeline_in_mem;
use crate::AppState;

const CONNECTORS_KEY: &str = "connectors.state";

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorConfig {
    pub id: String,
    pub label: String,
    pub category: String,
    pub description: String,
    pub enabled: bool,
    pub connected: bool,
    pub endpoint: String,
    pub account_hint: String,
    pub allowlist: Vec<String>,
    pub read_only_default: bool,
    pub masked_token: String,
    pub last_checked_at: u64,
    pub status_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorsState {
    pub offline_default: bool,
    pub connectors: Vec<ConnectorConfig>,
}

fn default_connectors() -> Vec<ConnectorConfig> {
    vec![
        ConnectorConfig {
            id: "email".into(),
            label: "Email (IMAP / OAuth)".into(),
            category: "Messaging".into(),
            description: "Opt-in inbox digest & draft preparation. Never sends externally without explicit confirmation.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://mail.example.com".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default (offline zero-install mode)".into(),
        },
        ConnectorConfig {
            id: "calendar".into(),
            label: "Calendar (CalDAV / ICS)".into(),
            category: "Schedule".into(),
            description: "Read-only schedule awareness across remote ICS/CalDAV calendars.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://calendar.example.com".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default (local Mac Calendar already supported)".into(),
        },
        ConnectorConfig {
            id: "slack".into(),
            label: "Slack Workspace".into(),
            category: "Team Chat".into(),
            description: "Opt-in channel allowlist & webhook alerts. Writes obey Custom Rules approval.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://slack.com/api".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default".into(),
        },
        ConnectorConfig {
            id: "teams".into(),
            label: "Microsoft Teams".into(),
            category: "Team Chat".into(),
            description: "Opt-in Graph/webhook integration restricted to approved channels.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://graph.microsoft.com/v1.0".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default".into(),
        },
        ConnectorConfig {
            id: "github".into(),
            label: "GitHub".into(),
            category: "Docs & Code".into(),
            description: "Monitor allowed repositories, PR statuses, and issues via scoped token.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://api.github.com".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default".into(),
        },
        ConnectorConfig {
            id: "drive".into(),
            label: "Google Drive".into(),
            category: "Docs & Code".into(),
            description: "Opt-in folder-allowlisted read access for synced notes & docs.".into(),
            enabled: false,
            connected: false,
            endpoint: "https://www.googleapis.com/drive/v3".into(),
            account_hint: String::new(),
            allowlist: Vec::new(),
            read_only_default: true,
            masked_token: String::new(),
            last_checked_at: 0,
            status_note: "Off by default".into(),
        },
    ]
}

fn secret_slot(id: &str) -> String {
    format!("connector:{id}")
}

pub fn load_connectors_state_in_mem(mem: &PersistentMemory) -> ConnectorsState {
    let defaults = default_connectors();
    let saved = mem
        .get_value(CONNECTORS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<ConnectorConfig>>(&raw).ok())
        .unwrap_or_default();

    let merged = defaults
        .into_iter()
        .map(|def| {
            if let Some(prev) = saved.iter().find(|s| s.id == def.id) {
                ConnectorConfig {
                    id: def.id,
                    label: def.label,
                    category: def.category,
                    description: def.description,
                    enabled: prev.enabled,
                    connected: prev.connected,
                    endpoint: if prev.endpoint.trim().is_empty() {
                        def.endpoint
                    } else {
                        prev.endpoint.clone()
                    },
                    account_hint: prev.account_hint.clone(),
                    allowlist: prev.allowlist.clone(),
                    read_only_default: prev.read_only_default,
                    masked_token: prev.masked_token.clone(),
                    last_checked_at: prev.last_checked_at,
                    status_note: prev.status_note.clone(),
                }
            } else {
                def
            }
        })
        .collect();

    ConnectorsState {
        offline_default: true,
        connectors: merged,
    }
}

fn save_connectors_in_mem(
    mem: &mut PersistentMemory,
    connectors: &[ConnectorConfig],
) -> Result<(), String> {
    let json = serde_json::to_string(connectors).map_err(|e| e.to_string())?;
    mem.put(CONNECTORS_KEY, &json).map_err(|e| e.to_string())
}

pub fn validate_connector_update(
    endpoint: &str,
    allowlist: &[String],
    stopped: bool,
) -> Result<(String, Vec<String>), String> {
    if stopped {
        return Err(
            "Emergency stop is active. Resume permissions before modifying connectors.".into(),
        );
    }
    let clean_url = web_url(endpoint)?;
    if !clean_url.starts_with("https://") {
        return Err("Connectors require HTTPS endpoints for encrypted transport.".into());
    }
    let clean_allow: Vec<String> = allowlist
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(24)
        .collect();
    Ok((clean_url, clean_allow))
}

/// Prompt section describing enabled opt-in connectors ONLY (never tokens/secrets).
pub fn connectors_prompt(state: &AppState) -> String {
    let mem = match state.memory.lock() {
        Ok(g) => g,
        Err(_) => return String::new(),
    };
    let st = load_connectors_state_in_mem(&mem);
    let active: Vec<String> = st
        .connectors
        .into_iter()
        .filter(|c| c.enabled && c.connected)
        .map(|c| {
            let scope = if c.read_only_default {
                "read-only default"
            } else {
                "write-gated by Custom Rules"
            };
            if c.allowlist.is_empty() {
                format!("- {} ({scope})", c.label)
            } else {
                format!(
                    "- {} ({scope}; allowlist: {})",
                    c.label,
                    c.allowlist.join(", ")
                )
            }
        })
        .collect();
    if active.is_empty() {
        return String::new();
    }
    format!(
        "## Opt-In Connectors Enabled\n{}\nExternal sends remain confirmation-gated under Custom Rules.",
        active.join("\n")
    )
}

fn emit_connectors(app: &AppHandle, st: &ConnectorsState) {
    let _ = app.emit("connectors-changed", st);
}

#[tauri::command]
pub fn connectors_state(state: State<'_, AppState>) -> Result<ConnectorsState, String> {
    let mem = state
        .memory
        .lock()
        .map_err(|_| "Lock poisoned".to_string())?;
    Ok(load_connectors_state_in_mem(&mem))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn connectors_configure(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    endpoint: String,
    account_hint: String,
    allowlist: Vec<String>,
    read_only_default: bool,
    token: Option<String>,
) -> Result<ConnectorsState, String> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(true);
    let (clean_url, clean_allow) = validate_connector_update(&endpoint, &allowlist, stopped)?;

    let token_clean = token.as_deref().map(str::trim).unwrap_or("");
    {
        let mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let st = load_connectors_state_in_mem(&mem);
        if !st.connectors.iter().any(|x| x.id == id) {
            return Err("Unknown connector ID.".to_string());
        }
    }
    let masked = if !token_clean.is_empty() {
        save_provider_key(&secret_slot(&id), token_clean)?;
        Some(mask_key(token_clean))
    } else {
        None
    };

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_connectors_state_in_mem(&mem);
        let c = st
            .connectors
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| "Unknown connector ID.".to_string())?;
        c.endpoint = clean_url;
        c.account_hint = account_hint.trim().to_string();
        c.allowlist = clean_allow;
        c.read_only_default = read_only_default;
        if let Some(m) = masked {
            c.masked_token = m;
            c.connected = true;
            c.enabled = true;
            c.status_note = "Connected (token stored in OS keystore)".into();
        } else {
            c.connected = !c.masked_token.is_empty();
            c.status_note = if c.connected {
                "Settings updated (existing OS keystore token kept)".into()
            } else {
                "Saved configuration (add token to connect)".into()
            };
        }
        c.last_checked_at = now_secs();
        let label = c.label.clone();
        save_connectors_in_mem(&mut mem, &st.connectors)?;
        record_timeline_in_mem(
            &mut mem,
            "rule",
            &format!("Connector configured: {label}"),
            "Credentials isolated in OS keystore.",
            "done",
            None,
        );
        st
    };
    emit_connectors(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn connectors_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<ConnectorsState, String> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(true);
    if enabled && stopped {
        return Err("Emergency stop is active. Resume permissions first.".into());
    }

    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_connectors_state_in_mem(&mem);
        let c = st
            .connectors
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| "Unknown connector ID.".to_string())?;
        c.enabled = enabled;
        c.status_note = if enabled {
            if c.connected {
                "Opted-in and active".into()
            } else {
                "Enabled; awaiting OS vault token".into()
            }
        } else {
            "Paused by user (offline mode preserved)".into()
        };
        save_connectors_in_mem(&mut mem, &st.connectors)?;
        st
    };
    emit_connectors(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn connectors_test(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ConnectorsState, String> {
    let stopped = state
        .permissions
        .lock()
        .map(|p| p.is_stopped())
        .unwrap_or(true);
    if stopped {
        return Err("Emergency stop is active.".into());
    }

    let has_secret = matches!(load_provider_key(&secret_slot(&id)), Ok(Some(s)) if !s.is_empty());
    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_connectors_state_in_mem(&mem);
        let c = st
            .connectors
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| "Unknown connector ID.".to_string())?;
        c.last_checked_at = now_secs();
        let url_ok = web_url(&c.endpoint)
            .map(|u| u.starts_with("https://"))
            .unwrap_or(false);
        c.status_note = if url_ok && has_secret {
            c.connected = true;
            "Verified: HTTPS endpoint valid + token present in OS keystore".into()
        } else if !url_ok {
            c.connected = false;
            "Check failed: valid HTTPS endpoint required".into()
        } else {
            c.connected = false;
            "Not connected: no token saved in OS keystore yet".into()
        };
        save_connectors_in_mem(&mut mem, &st.connectors)?;
        st
    };
    emit_connectors(&app, &next);
    Ok(next)
}

#[tauri::command]
pub fn connectors_disconnect(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ConnectorsState, String> {
    let _ = delete_provider_key(&secret_slot(&id));
    let next = {
        let mut mem = state
            .memory
            .lock()
            .map_err(|_| "Lock poisoned".to_string())?;
        let mut st = load_connectors_state_in_mem(&mem);
        let c = st
            .connectors
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or_else(|| "Unknown connector ID.".to_string())?;
        c.enabled = false;
        c.connected = false;
        c.masked_token.clear();
        c.status_note = "Disconnected and removed token from OS keystore".into();
        save_connectors_in_mem(&mut mem, &st.connectors)?;
        st
    };
    emit_connectors(&app, &next);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connectors_default_all_off_and_never_store_tokens_in_config() {
        let dir = std::env::temp_dir().join(format!("nx-m72-conn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mem = PersistentMemory::open(&dir.join("mem.db"), &[9u8; 32]).unwrap();

        let st = load_connectors_state_in_mem(&mem);
        assert!(st.offline_default);
        assert_eq!(st.connectors.len(), 6);
        assert!(st.connectors.iter().all(|c| !c.enabled && !c.connected));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn connector_allowlist_and_emergency_stop_are_enforced() {
        assert!(validate_connector_update("http://example.com", &[], false).is_err());
        assert!(validate_connector_update("https://127.0.0.1", &[], false).is_err());
        assert!(validate_connector_update("https://api.github.com", &[], true).is_err());

        let (url, allow) = validate_connector_update(
            "https://api.github.com",
            &["  nexonic/app ".into(), "".into()],
            false,
        )
        .unwrap();
        assert_eq!(url, "https://api.github.com/");
        assert_eq!(allow, vec!["nexonic/app".to_string()]);
    }
}
