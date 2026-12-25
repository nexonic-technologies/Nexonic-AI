//! Sign-ins Nexo may fill in on websites, in its own browser only (M72, M114).
//!
//! The password lives in the system's key store. It is never part of a prompt, a log or an answer
//! to the interface, and goes only into a page on the exact site it was saved for, over https.

// Phones keep the list but have no browser of their own to fill in.
#![cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]

use nexonic_memory_engine::persist::PersistentMemory;
use serde::{Deserialize, Serialize};
use tauri::State;
use zeroize::Zeroizing;

use crate::keychain::{delete_provider_key, load_provider_key, save_provider_key};
use crate::learn::{load_kv, store_kv};
use crate::AppState;

const KEY: &str = "cua.vault_meta";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignIn {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub username: String,
}

fn slot(id: &str) -> String {
    format!("handoff:{id}")
}

fn site(raw: &str) -> Option<String> {
    let d = raw.trim().to_ascii_lowercase();
    let d = d
        .strip_prefix("https://")
        .or_else(|| d.strip_prefix("http://"))
        .unwrap_or(&d);
    let d = d.split('/').next().unwrap_or("").trim_start_matches("www.");
    let ok = d.contains('.')
        && !d.starts_with('.')
        && !d.ends_with('.')
        && !d.contains("..")
        && d.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then(|| d.to_string())
}

/// The saved sign-in for a host: the site itself or a part of it (accounts.example.com).
fn fitting(all: &[SignIn], host: &str) -> Option<SignIn> {
    all.iter()
        .filter(|s| host == s.domain || host.ends_with(&format!(".{}", s.domain)))
        .max_by_key(|s| s.domain.len())
        .cloned()
}

fn list(mem: &PersistentMemory) -> Vec<SignIn> {
    load_kv(mem, KEY)
}

/// The user name and password for a page on `host`.
pub fn for_host(state: &AppState, host: &str) -> Result<(SignIn, Zeroizing<String>), String> {
    let all = list(&*state.memory.lock().map_err(|e| e.to_string())?);
    let s = fitting(&all, host).ok_or_else(|| {
        format!("No sign-in is saved for {host}. Ask the user to add one in Nexo's browser, or to sign in there themselves (TOOL: page show).")
    })?;
    let secret = load_provider_key(&slot(&s.id))?
        .ok_or("The saved password is gone from the key store. Save it again.")?;
    Ok((s, secret))
}

#[tauri::command]
pub fn vault_list(state: State<'_, AppState>) -> Result<Vec<SignIn>, String> {
    Ok(list(&*state.memory.lock().map_err(|e| e.to_string())?))
}

#[tauri::command]
pub fn vault_save(
    state: State<'_, AppState>,
    label: String,
    domain: String,
    username: String,
    secret: String,
) -> Result<Vec<SignIn>, String> {
    let secret = Zeroizing::new(secret);
    let domain = site(&domain).ok_or("Which website is it for? For example: github.com")?;
    if secret.is_empty() {
        return Err("Enter the password.".into());
    }
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut all = list(&mem);
    let label = label.trim();
    let entry = SignIn {
        id: format!("cred-{}-{}", crate::now_secs(), all.len()),
        label: if label.is_empty() { &domain } else { label }.to_string(),
        username: username.trim().to_string(),
        domain,
    };
    save_provider_key(&slot(&entry.id), &secret)?;
    all.push(entry);
    store_kv(&mut mem, KEY, &all)?;
    Ok(all)
}

#[tauri::command]
pub fn vault_delete(state: State<'_, AppState>, id: String) -> Result<Vec<SignIn>, String> {
    let _ = delete_provider_key(&slot(&id));
    let mut mem = state.memory.lock().map_err(|e| e.to_string())?;
    let mut all = list(&mem);
    all.retain(|s| s.id != id);
    store_kv(&mut mem, KEY, &all)?;
    Ok(all)
}

/// Before M114 there were connector cards that stored a token nothing used. Remove those tokens.
pub fn forget_old_connectors(state: &AppState) {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Old {
        id: String,
    }
    let Ok(mut mem) = state.memory.lock() else {
        return;
    };
    for key in ["connectors.state", "cua.sessions", "cua.active_id"] {
        if !matches!(mem.get_value(key), Ok(Some(v)) if !v.is_empty()) {
            continue;
        }
        if key == "connectors.state" {
            for o in load_kv::<Vec<Old>>(&mem, key) {
                let _ = delete_provider_key(&format!("connector:{}", o.id));
            }
        }
        let _ = mem.put(key, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_only_fits_its_own_site() {
        let s = |d: &str| SignIn {
            id: d.into(),
            domain: d.into(),
            ..Default::default()
        };
        let all = [s("example.com"), s("shop.example.com")];
        let id = |h: &str| fitting(&all, h).map(|s| s.id);
        assert_eq!(id("example.com").as_deref(), Some("example.com"));
        assert_eq!(id("accounts.example.com").as_deref(), Some("example.com"));
        assert_eq!(id("shop.example.com").as_deref(), Some("shop.example.com"));
        assert_eq!(id("evilexample.com"), None);
        assert_eq!(id("example.com.evil.net"), None);
    }

    #[test]
    fn sites_are_read_from_what_people_paste() {
        assert_eq!(
            site(" https://www.GitHub.com/login "),
            Some("github.com".into())
        );
        for bad in ["github", "..com", ".com", "a b.com", "exa_mple.com", ""] {
            assert_eq!(site(bad), None, "{bad}");
        }
    }

    #[test]
    fn older_saved_entries_are_still_read() {
        let mut mem = PersistentMemory::open_in_memory(&[7u8; 32]).unwrap();
        mem.put(KEY, r#"[{"id":"cred-1","label":"GitHub","domain":"github.com","username":"me","source":"os_vault","maskedPreview":"supe…9988","updatedAt":100}]"#).unwrap();
        let all = list(&mem);
        assert_eq!(all[0].username, "me");
        assert!(!serde_json::to_string(&all).unwrap().contains("supe"));
    }
}
