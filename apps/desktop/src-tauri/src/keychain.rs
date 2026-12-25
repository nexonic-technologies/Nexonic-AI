//! OS secret storage for the memory database encryption key and provider
//! API keys: the macOS Keychain on Macs, Windows Credential Manager on
//! Windows and the Secret Service (GNOME Keyring / KWallet) on Linux.
//!
//! Keeps the 256-bit XChaCha20-Poly1305 key inside the user's Keychain rather
//! than on disk. Never falls back to an unencrypted or hardcoded key.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use nexonic_memory_engine::persist::generate_key;
use zeroize::Zeroizing;

/// Private files instead of the system's key store: on phones (where the app's folder is closed to
/// others), and on a server without a desktop that runs Nexo Home.
static FILES: OnceLock<PathBuf> = OnceLock::new();

/// Keeps secrets in the app's own folder from now on. Call before opening `AppState`.
pub fn use_files(app_data_dir: &Path) {
    let vault = app_data_dir.join(".nx-vault");
    let _ = std::fs::create_dir_all(&vault);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&vault, std::fs::Permissions::from_mode(0o700));
    }
    let _ = FILES.set(vault);
}

const ACCOUNT: &str = "memory-db-key";

/// Why a secret could not be read.
enum Trouble {
    /// There is no key store here (a minimal Linux desktop).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    NoStore(String),
    Other(String),
}

impl From<Trouble> for String {
    fn from(t: Trouble) -> Self {
        match t {
            Trouble::NoStore(e) | Trouble::Other(e) => e,
        }
    }
}

type Secret = Option<Zeroizing<String>>;

mod files {
    use super::*;

    fn path(dir: &Path, account: &str) -> PathBuf {
        let safe: String = account
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        dir.join(format!("{safe}.secret"))
    }

    pub fn get(dir: &Path, account: &str) -> Result<Secret, String> {
        match std::fs::read_to_string(path(dir, account)) {
            Ok(s) => Ok(Some(Zeroizing::new(s))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("could not read a saved secret: {e}")),
        }
    }

    pub fn set(dir: &Path, account: &str, secret: &str) -> Result<(), String> {
        crate::hardening::write_private_file(&path(dir, account), secret.as_bytes())
    }

    pub fn delete(dir: &Path, account: &str) -> Result<(), String> {
        match std::fs::remove_file(path(dir, account)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("could not remove a saved secret: {e}"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use security_framework::passwords as keychain;

    const SERVICE: &str = "com.nexonictechnologies.ai";
    const NOT_FOUND: i32 = -25300;

    pub fn get(account: &str) -> Result<Secret, Trouble> {
        match keychain::get_generic_password(SERVICE, account) {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                std::str::from_utf8(&bytes)
                    .map(|s| Some(Zeroizing::new(s.to_string())))
                    .map_err(|_| Trouble::Other("a Keychain entry is not valid text".into()))
            }
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(Trouble::Other(format!(
                "failed to read from the macOS Keychain: {e}"
            ))),
        }
    }

    pub fn set(account: &str, secret: &str) -> Result<(), String> {
        keychain::set_generic_password(SERVICE, account, secret.as_bytes())
            .map_err(|e| format!("failed to save in the macOS Keychain: {e}"))
    }

    pub fn delete(account: &str) -> Result<(), String> {
        match keychain::delete_generic_password(SERVICE, account) {
            Err(e) if e.code() != NOT_FOUND => {
                Err(format!("failed to remove from the macOS Keychain: {e}"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(all(
    not(target_os = "macos"),
    not(any(target_os = "android", target_os = "ios"))
))]
mod system {
    use super::*;
    use keyring::Error;

    const SERVICE: &str = "com.nexonictechnologies.ai";

    fn entry(account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, account)
            .map_err(|e| format!("secret storage is unavailable: {e}"))
    }

    pub fn get(account: &str) -> Result<Secret, Trouble> {
        match entry(account).map_err(Trouble::NoStore)?.get_password() {
            Ok(s) => Ok(Some(Zeroizing::new(s))),
            Err(Error::NoEntry) => Ok(None),
            Err(e @ (Error::PlatformFailure(_) | Error::NoStorageAccess(_))) => Err(
                Trouble::NoStore(format!("secret storage is unavailable: {e}")),
            ),
            Err(e) => Err(Trouble::Other(format!(
                "failed to read from secret storage: {e}"
            ))),
        }
    }

    pub fn set(account: &str, secret: &str) -> Result<(), String> {
        entry(account)?
            .set_password(secret)
            .map_err(|e| format!("failed to save in secret storage: {e}"))
    }

    pub fn delete(account: &str) -> Result<(), String> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("failed to remove from secret storage: {e}")),
        }
    }
}

/// Phones always use files; `use_files` runs at start.
#[cfg(any(target_os = "android", target_os = "ios"))]
mod system {
    use super::*;

    const NOT_READY: &str = "app secret vault is not initialized yet";

    pub fn get(_: &str) -> Result<Secret, Trouble> {
        Err(Trouble::NoStore(NOT_READY.into()))
    }
    pub fn set(_: &str, _: &str) -> Result<(), String> {
        Err(NOT_READY.into())
    }
    pub fn delete(_: &str) -> Result<(), String> {
        Err(NOT_READY.into())
    }
}

fn get(account: &str) -> Result<Secret, Trouble> {
    match FILES.get() {
        Some(dir) => files::get(dir, account).map_err(Trouble::Other),
        None => system::get(account),
    }
}

fn set(account: &str, secret: &str) -> Result<(), String> {
    match FILES.get() {
        Some(dir) => files::set(dir, account, secret),
        None => system::set(account, secret),
    }
}

pub fn encode_hex(key: &[u8; 32]) -> Zeroizing<String> {
    let mut s = Zeroizing::new(String::with_capacity(64));
    for b in key {
        use std::fmt::Write;
        let _ = write!(&mut *s, "{b:02x}");
    }
    s
}

pub fn decode_hex(raw: &[u8]) -> Result<Zeroizing<[u8; 32]>, String> {
    let trimmed = std::str::from_utf8(raw)
        .map_err(|_| "Keychain memory key is not valid UTF-8".to_string())?
        .trim();
    if trimmed.len() != 64 {
        return Err(format!(
            "Keychain memory key has unexpected length {} (expected 64 hex chars)",
            trimmed.len()
        ));
    }
    let mut out = Zeroizing::new([0u8; 32]);
    let bytes = trimmed.as_bytes();
    for i in 0..32 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("Keychain memory key contains non-hex characters".to_string()),
    }
}

/// The key of the memory database: made once, then always the same. Any trouble reading it is an
/// error; a new key would lock the user out of what is stored.
pub fn load_or_create_key() -> Result<Zeroizing<[u8; 32]>, String> {
    load_or_create(|| get(ACCOUNT).map_err(String::from), |s| set(ACCOUNT, s))
}

fn load_or_create(
    get: impl Fn() -> Result<Secret, String>,
    set: impl Fn(&str) -> Result<(), String>,
) -> Result<Zeroizing<[u8; 32]>, String> {
    if let Some(hex) = get()? {
        return decode_hex(hex.as_bytes());
    }
    let key = generate_key();
    set(&encode_hex(&key))?;
    Ok(key)
}

fn provider_account(provider: &str) -> String {
    format!("provider-key-{provider}")
}

pub fn mask_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 10 {
        return "••••".into();
    }
    let prefix: String = trimmed.chars().take(6).collect();
    let suffix: String = trimmed
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}…{suffix}")
}

pub fn load_provider_key(provider: &str) -> Result<Secret, String> {
    match get(&provider_account(provider)) {
        Ok(found) => Ok(found
            .map(|s| Zeroizing::new(s.trim().to_string()))
            .filter(|s| !s.is_empty())),
        // Nothing can have been saved there; saving a key still reports the problem clearly.
        Err(Trouble::NoStore(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save_provider_key(provider: &str, api_key: &str) -> Result<(), String> {
    let cleaned = api_key.trim();
    if cleaned.is_empty() {
        return Err("API key must not be empty".into());
    }
    set(&provider_account(provider), cleaned)
}

pub fn delete_provider_key(provider: &str) -> Result<(), String> {
    let account = provider_account(provider);
    match FILES.get() {
        Some(dir) => files::delete(dir, &account),
        None => system::delete(&account),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip_matches_key() {
        let key = generate_key();
        let hex = encode_hex(&key);
        assert_eq!(hex.len(), 64);
        let decoded = decode_hex(hex.as_bytes()).unwrap();
        assert_eq!(*decoded, *key);
    }

    #[test]
    fn invalid_hex_is_rejected() {
        assert!(decode_hex(b"short").is_err());
        assert!(decode_hex(&[b'z'; 64]).is_err());
    }

    #[test]
    fn provider_key_mask_hides_middle() {
        assert_eq!(mask_key("sk-or-v1-1234567890abcdef"), "sk-or-…cdef");
        assert_eq!(mask_key("short"), "••••");
    }

    #[test]
    fn secrets_in_files_stay_the_same_and_go_when_removed() {
        let dir = std::env::temp_dir().join(format!("nx-vault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = || {
            load_or_create(
                || files::get(&dir, ACCOUNT),
                |s| files::set(&dir, ACCOUNT, s),
            )
            .unwrap()
        };
        assert_eq!(*key(), *key());
        assert!(load_or_create(|| Err("locked".into()), |_| panic!("no new key")).is_err());
        files::set(&dir, "../a/b", "x").unwrap();
        assert!(dir.join("___a_b.secret").is_file(), "stays in its folder");
        files::delete(&dir, ACCOUNT).unwrap();
        files::delete(&dir, ACCOUNT).unwrap();
        assert!(files::get(&dir, ACCOUNT).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
