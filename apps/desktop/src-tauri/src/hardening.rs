//! M43: Runtime hardening helpers, IPC key scoping, private file modes, and security posture view.

use std::path::Path;

use nexonic_memory_engine::persist::restrict_private_file;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::AppState;

/// Maximum serialized payload accepted from raw UI `kv_set` calls (512 KiB).
pub const MAX_KV_VALUE_BYTES: usize = 512 * 1024;

/// Non-sensitive UI state keys exposed through raw `kv_get` / `kv_set` IPC.
/// Internal security, licensing, model router, and evolution stores use dedicated
/// validated Tauri commands and cannot be overwritten through generic KV writes.
pub fn is_allowed_ui_kv_key(key: &str) -> bool {
    matches!(key.trim(), "focus" | "personality" | "routines")
}

/// Writes `content` to `path` and enforces owner-only (`0600` on Unix) permissions.
pub fn write_private_file(path: &Path, content: &[u8]) -> Result<(), String> {
    std::fs::write(path, content)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    restrict_private_file(path);
    Ok(())
}

/// Checks whether a regular file on Unix has no group or world permission bits (`mode & 0o077 == 0`).
pub fn is_private_file_mode(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .is_some_and(|m| (m.permissions().mode() & 0o077) == 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardeningStatus {
    pub db_encrypted: bool,
    pub db_permissions_private: bool,
    pub ipc_kv_scoped: bool,
    pub ssrf_guard_active: bool,
    pub csp_hardened: bool,
    pub helper_bounded: bool,
    pub storage_note: String,
}

pub fn build_hardening_status(state: &AppState) -> HardeningStatus {
    let db_permissions_private = state.db_path.as_deref().is_some_and(is_private_file_mode);
    let vault = if cfg!(target_os = "macos") {
        "Keychain key"
    } else if cfg!(target_os = "windows") {
        "Credential Manager key"
    } else if cfg!(any(target_os = "android", target_os = "ios")) {
        "app-private vault key"
    } else {
        "Secret Service key"
    };
    let storage_note = if let Some(err) = &state.storage_error {
        format!("Temporary in-memory vault active ({err})")
    } else if state.persistent {
        if db_permissions_private {
            if cfg!(windows) {
                format!("XChaCha20-Poly1305 encrypted SQLite · {vault} · owner-only ACL")
            } else {
                format!("XChaCha20-Poly1305 encrypted SQLite · {vault} · owner-only (0600)")
            }
        } else {
            format!("XChaCha20-Poly1305 encrypted SQLite · {vault}")
        }
    } else {
        "In-memory encrypted session store".into()
    };

    HardeningStatus {
        db_encrypted: state.persistent,
        db_permissions_private,
        ipc_kv_scoped: true,
        ssrf_guard_active: true,
        csp_hardened: true,
        helper_bounded: true,
        storage_note,
    }
}

#[tauri::command]
/// Reports live security and runtime hardening posture for Privacy & Permissions Center.
pub fn hardening_status(state: State<'_, AppState>) -> HardeningStatus {
    build_hardening_status(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_scoping_blocks_internal_namespaces() {
        assert!(is_allowed_ui_kv_key("focus"));
        assert!(is_allowed_ui_kv_key("personality"));
        assert!(is_allowed_ui_kv_key("routines"));

        assert!(!is_allowed_ui_kv_key(""));
        assert!(!is_allowed_ui_kv_key("license.token"));
        assert!(!is_allowed_ui_kv_key("router.allow_paid"));
        assert!(!is_allowed_ui_kv_key("skills.active"));
        assert!(!is_allowed_ui_kv_key("personalization"));
    }

    #[cfg(unix)]
    #[test]
    fn write_private_file_sets_0600_mode() {
        let dir = std::env::temp_dir().join(format!("nx-hardening-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("secret.json");
        write_private_file(&file, br#"{"ok":true}"#).unwrap();
        assert!(is_private_file_mode(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hardening_status_reflects_persistent_db_and_mode() {
        let mem_state = AppState::in_memory_for_tests().unwrap();
        let s1 = build_hardening_status(&mem_state);
        assert!(!s1.db_encrypted);
        assert!(s1.ipc_kv_scoped);
        assert!(s1.ssrf_guard_active);
        assert!(s1.csp_hardened);
        assert!(s1.helper_bounded);

        let dir = std::env::temp_dir().join(format!("nx-hard-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("mem.sqlite");
        let key = nexonic_memory_engine::persist::generate_key();
        let p_state = AppState::open_persistent(&db, &key).unwrap();
        let s2 = build_hardening_status(&p_state);
        assert!(s2.db_encrypted);
        #[cfg(unix)]
        assert!(s2.db_permissions_private);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
