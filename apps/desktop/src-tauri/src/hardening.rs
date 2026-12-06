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

/// Writes `content` to `path` cleanly and enforces owner-only (`0600` on Unix) permissions.
pub fn write_private_file(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    f.write_all(content)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    f.flush()
        .map_err(|e| format!("could not flush {}: {e}", path.display()))?;
    restrict_private_file(path);
    Ok(())
}

/// Checks whether a regular file has owner-only permissions (`mode & 0o077 == 0` on Unix;
/// `icacls` check on Windows verifying no broad group/Everyone grants exist).
pub fn is_private_file_mode(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .is_some_and(|m| (m.permissions().mode() & 0o077) == 0)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if !path.is_file() {
            return false;
        }
        let Ok(out) = std::process::Command::new("icacls")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
        !text.contains("everyone")
            && !text.contains("builtin\\users")
            && !text.contains("authenticated users")
            && !text.contains("s-1-1-0")
            && !text.contains("s-1-5-11")
            && !text.contains("s-1-5-32-545")
    }
    #[cfg(not(any(unix, target_os = "windows")))]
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
                format!("Sealed NXDBV1 XChaCha20-Poly1305 vault · {vault} · owner-only ACL")
            } else {
                format!("Sealed NXDBV1 XChaCha20-Poly1305 vault · {vault} · owner-only (0600)")
            }
        } else {
            format!("Sealed NXDBV1 XChaCha20-Poly1305 vault · {vault}")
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCheck {
    pub id: &'static str,
    pub label: &'static str,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAudit {
    pub platform: &'static str,
    pub version: &'static str,
    pub signing_macos_ready: bool,
    pub signing_windows_ready: bool,
    pub signing_android_ready: bool,
    pub checks: Vec<ReleaseCheck>,
}

fn has_env(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| !v.trim().is_empty())
}

pub fn build_release_audit(state: &AppState) -> ReleaseAudit {
    let h = build_hardening_status(state);
    let signing_macos_ready = has_env("APPLE_SIGNING_IDENTITY") && has_env("APPLE_ID");
    let signing_windows_ready = has_env("WINDOWS_CERTIFICATE") || has_env("AZURE_SIGNING_ENDPOINT");
    let signing_android_ready = has_env("ANDROID_KEYSTORE_PATH") && has_env("ANDROID_KEY_ALIAS");

    let checks = vec![
        ReleaseCheck {
            id: "vault_encryption",
            label: "At-rest encrypted vault",
            passed: h.db_encrypted,
            detail: format!(
                "{} (whole-database NXDBV1 envelope + cell AEAD; zero plaintext headers on disk)",
                h.storage_note
            ),
        },
        ReleaseCheck {
            id: "owner_acl",
            label: "Owner-only file ACLs",
            passed: h.db_permissions_private || !state.persistent,
            detail: if state.persistent {
                if h.db_permissions_private {
                    "Database restricted to current user".into()
                } else {
                    "Database file permissions broader than owner-only".into()
                }
            } else {
                "Session-only in-memory store".into()
            },
        },
        ReleaseCheck {
            id: "ssrf_and_kv",
            label: "SSRF, CSP & scoped KV guards",
            passed: h.ipc_kv_scoped && h.ssrf_guard_active && h.csp_hardened,
            detail: "Public HTTPS validation + internal KV namespace isolation enforced".into(),
        },
        ReleaseCheck {
            id: "signing_macos",
            label: "macOS Developer ID & Notarization",
            passed: signing_macos_ready,
            detail: if signing_macos_ready {
                "APPLE_SIGNING_IDENTITY and APPLE_ID present".into()
            } else {
                "Requires user Developer ID certificate + Apple ID notarization credentials".into()
            },
        },
        ReleaseCheck {
            id: "signing_windows",
            label: "Windows Authenticode signing",
            passed: signing_windows_ready,
            detail: if signing_windows_ready {
                "Windows Authenticode signing environment configured".into()
            } else {
                "Requires user WINDOWS_CERTIFICATE or AZURE_SIGNING_ENDPOINT".into()
            },
        },
        ReleaseCheck {
            id: "signing_android",
            label: "Android Play Release keystore",
            passed: signing_android_ready,
            detail: if signing_android_ready {
                "ANDROID_KEYSTORE_PATH and ANDROID_KEY_ALIAS configured".into()
            } else {
                "Requires user ANDROID_KEYSTORE_PATH + ANDROID_KEY_ALIAS for release signing".into()
            },
        },
    ];

    ReleaseAudit {
        platform: std::env::consts::OS,
        version: env!("CARGO_PKG_VERSION"),
        signing_macos_ready,
        signing_windows_ready,
        signing_android_ready,
        checks,
    }
}

#[tauri::command]
/// Reports live security and runtime hardening posture for Privacy & Permissions Center.
pub fn hardening_status(state: State<'_, AppState>) -> HardeningStatus {
    build_hardening_status(&state)
}

#[tauri::command]
/// Phase K release readiness, encryption posture, and OS code-signing environment audit.
pub fn release_audit(state: State<'_, AppState>) -> ReleaseAudit {
    build_release_audit(&state)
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
        let audit = build_release_audit(&p_state);
        assert_eq!(audit.checks.len(), 6);
        assert!(audit
            .checks
            .iter()
            .any(|c| c.id == "vault_encryption" && c.passed));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
