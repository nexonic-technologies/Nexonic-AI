//! Encrypted on-disk memory.
//!
//! Records live in SQLite. Text, source and stored values are sealed with
//! XChaCha20-Poly1305 under a 256-bit key that the app keeps in the macOS
//! Keychain; each ciphertext is bound to its row and field (associated data),
//! so ciphertexts can't be swapped between rows or fields. Isolation rules are
//! the same as [`MemoryStore`]: this type writes through and then delegates
//! every read to it.

use std::collections::BTreeSet;
use std::path::Path;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use zeroize::Zeroizing;

use crate::{AgentId, Domain, Kind, Memory, MemoryError, MemoryId, MemoryStore, NewMemory, Reader};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS memories (
  id INTEGER PRIMARY KEY,
  domain TEXT NOT NULL,
  kind TEXT NOT NULL,
  confidence REAL NOT NULL,
  never_share TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  text BLOB NOT NULL,
  source BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v BLOB NOT NULL);
";

/// A fresh random 256-bit key (store it in the Keychain).
pub fn generate_key() -> Zeroizing<[u8; 32]> {
    let mut k = Zeroizing::new([0u8; 32]);
    rand::rng().fill_bytes(&mut k[..]);
    k
}

fn err<E: std::fmt::Display>(e: E) -> MemoryError {
    MemoryError::Storage(e.to_string())
}

const SEALED_DB_MAGIC: &[u8; 8] = b"NXDBV1\0\0";
const SEALED_DB_AAD: &[u8] = b"nexonic-db-file-v1";
const SQLITE_HEADER: &[u8] = b"SQLite format 3\0";

#[cfg(unix)]
struct TempFileGuard(Option<std::path::PathBuf>);

#[cfg(unix)]
impl TempFileGuard {
    fn new(path: std::path::PathBuf) -> Self {
        Self(Some(path))
    }

    fn path(&self) -> &Path {
        self.0
            .as_deref()
            .expect("TempFileGuard accessed after disarm")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

#[cfg(unix)]
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(unix)]
fn write_private_bytes(path: &Path, bytes: &[u8]) -> Result<(), MemoryError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(err)?;
    f.write_all(bytes).map_err(err)?;
    // On disk before the rename: a power cut can then never leave an empty file.
    f.sync_data().map_err(err)?;
    Ok(())
}

/// Removes half-written copies an earlier crash left beside the memory file.
#[cfg(unix)]
fn remove_stale_temp_files(base: &Path) {
    let (Some(dir), Some(stem)) = (base.parent(), base.file_name().and_then(|s| s.to_str())) else {
        return;
    };
    let prefix = format!(".{stem}.nxtmp.");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let ours = e
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(&prefix));
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() > 600);
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Holds a complete copy while the memory file itself is rewritten in place.
fn journal_path(base: &Path) -> std::path::PathBuf {
    let stem = base
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("memory");
    base.with_file_name(format!(".{stem}.nxjournal"))
}

/// Rewrites the memory file without replacing it, so its owner-only access list
/// stays (Windows). The new content is first saved beside it: if the app stops
/// half-way, the next start finishes the job from that copy.
#[cfg(any(test, not(unix)))]
fn write_in_place(path: &Path, bytes: &[u8]) -> Result<(), MemoryError> {
    use std::io::Write;
    let write = |target: &Path| -> Result<(), MemoryError> {
        let existed = target.exists();
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(target)
            .map_err(err)?;
        f.write_all(bytes).map_err(err)?;
        f.sync_data().map_err(err)?;
        drop(f);
        if !existed {
            restrict_private_file(target);
        }
        Ok(())
    };
    let journal = journal_path(path);
    write(&journal)?;
    write(path)?;
    clear_journal(path);
    Ok(())
}

fn clear_journal(path: &Path) {
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(journal_path(path));
}

/// Decrypts the outer envelope and returns the plain SQLite image.
fn unseal_file(cipher: &XChaCha20Poly1305, raw: &[u8]) -> Result<Vec<u8>, MemoryError> {
    let header_len = SEALED_DB_MAGIC.len() + 24;
    if raw.len() < header_len {
        return Err(MemoryError::Storage(
            "corrupt sealed database header".into(),
        ));
    }
    let nonce: [u8; 24] = raw[SEALED_DB_MAGIC.len()..header_len]
        .try_into()
        .map_err(|_| MemoryError::Storage("corrupt sealed nonce".into()))?;
    cipher
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &raw[header_len..],
                aad: SEALED_DB_AAD,
            },
        )
        .map_err(|_| MemoryError::Storage("wrong encryption key or corrupt database".into()))
}

#[cfg(unix)]
fn unique_sibling_path(base: &Path, tag: &str) -> std::path::PathBuf {
    let parent = base
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = base
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("memory");
    parent.join(format!(
        ".{stem}.{tag}.{}.{}",
        std::process::id(),
        rand::random::<u64>()
    ))
}

pub struct PersistentMemory {
    db: Connection,
    cipher: XChaCha20Poly1305,
    store: MemoryStore,
    seal_path: Option<std::path::PathBuf>,
}

/// Restricts a regular file so only the owning user can read or write it
/// (`0600` on Unix, owner-only NTFS DACL on Windows).
pub fn restrict_private_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            if meta.is_file() {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(path, perms);
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Some(user) = std::env::var_os("USERNAME").and_then(|u| u.into_string().ok()) {
            let clean_user = user.trim();
            if !clean_user.is_empty() {
                let owner = match std::env::var_os("USERDOMAIN").and_then(|d| d.into_string().ok())
                {
                    Some(dom) if !dom.trim().is_empty() => {
                        format!("{}\\{}", dom.trim(), clean_user)
                    }
                    _ => clean_user.to_string(),
                };
                let _ = std::process::Command::new("icacls")
                    .arg(path)
                    .args(["/inheritance:r", "/grant:r", &format!("{owner}:(F)")])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
            }
        }
    }
    #[cfg(all(not(unix), not(windows)))]
    let _ = path;
}

fn copy_sqlite_file_into_memory(src_path: &Path, mem_db: &Connection) -> Result<(), MemoryError> {
    let src_str = src_path
        .to_str()
        .ok_or_else(|| MemoryError::Storage("non-utf8 database path".into()))?;
    mem_db.execute_batch(SCHEMA).map_err(err)?;
    mem_db
        .execute("ATTACH DATABASE ?1 AS disk_db", params![src_str])
        .map_err(err)?;
    let has_table = |name: &str| -> Result<bool, MemoryError> {
        let count: i64 = mem_db
            .query_row(
                "SELECT COUNT(*) FROM disk_db.sqlite_master WHERE type = 'table' AND name = ?1",
                params![name],
                |r| r.get(0),
            )
            .map_err(err)?;
        Ok(count > 0)
    };
    if has_table("memories")? {
        mem_db
            .execute_batch(
                "INSERT INTO main.memories (id, domain, kind, confidence, never_share, created_at, text, source)
                 SELECT id, domain, kind, confidence, never_share, created_at, text, source FROM disk_db.memories;",
            )
            .map_err(err)?;
    }
    if has_table("kv")? {
        mem_db
            .execute_batch("INSERT INTO main.kv (k, v) SELECT k, v FROM disk_db.kv;")
            .map_err(err)?;
    }
    if has_table("meta")? {
        mem_db
            .execute_batch("INSERT OR REPLACE INTO main.meta (k, v) SELECT k, v FROM disk_db.meta;")
            .map_err(err)?;
    }
    mem_db
        .execute_batch("DETACH DATABASE disk_db;")
        .map_err(err)?;
    Ok(())
}

impl PersistentMemory {
    /// Opens (or creates) the sealed database envelope at `path` using `key`.
    /// Both individual cell payloads and the outer SQLite file are encrypted with
    /// XChaCha20-Poly1305 (`NXDBV1`), so table names and row counts never rest
    /// unsealed on disk. Legacy plaintext-header SQLite vaults are migrated
    /// automatically on open. Enforces owner-only permissions (`0600` on Unix).
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, MemoryError> {
        if path.to_str().is_none() {
            return Err(MemoryError::Storage("non-utf8 database path".into()));
        }
        let cipher = XChaCha20Poly1305::new(key.into());
        if path.exists() {
            #[cfg(unix)]
            remove_stale_temp_files(path);
            // A complete copy here means the last save was cut off: it is the newest state.
            // A half-written copy does not decrypt and is ignored.
            let unfinished = std::fs::read(journal_path(path)).ok().filter(|raw| {
                raw.starts_with(SEALED_DB_MAGIC) && unseal_file(&cipher, raw).is_ok()
            });
            if let Some(raw) = unfinished {
                let mut me = Self::from_sealed(&cipher, &raw, key, path)?;
                me.sync_sealed()?;
                clear_journal(path);
                return Ok(me);
            }
            let raw = std::fs::read(path).map_err(err)?;
            if raw.is_empty() {
                let mut me = Self::init_with_path(
                    Connection::open_in_memory().map_err(err)?,
                    key,
                    Some(path.to_path_buf()),
                )?;
                me.sync_sealed()?;
                restrict_private_file(path);
                return Ok(me);
            }
            if raw.starts_with(SEALED_DB_MAGIC) {
                return Self::from_sealed(&cipher, &raw, key, path);
            }
            if raw.starts_with(SQLITE_HEADER) {
                let mem_db = Connection::open_in_memory().map_err(err)?;
                copy_sqlite_file_into_memory(path, &mem_db)?;
                let mut me = Self::init_with_path(mem_db, key, Some(path.to_path_buf()))?;
                me.verify_legacy_kv_if_unmarked()?;
                me.sync_sealed()?;
                restrict_private_file(path);
                if let Some(s) = path.to_str() {
                    let _ = std::fs::remove_file(format!("{s}-wal"));
                    let _ = std::fs::remove_file(format!("{s}-shm"));
                }
                return Ok(me);
            }
            return Err(MemoryError::Storage("unrecognized database format".into()));
        }

        let mut me = Self::init_with_path(
            Connection::open_in_memory().map_err(err)?,
            key,
            Some(path.to_path_buf()),
        )?;
        me.sync_sealed()?;
        restrict_private_file(path);
        Ok(me)
    }

    fn from_sealed(
        cipher: &XChaCha20Poly1305,
        raw: &[u8],
        key: &[u8; 32],
        path: &Path,
    ) -> Result<Self, MemoryError> {
        let plain_db = unseal_file(cipher, raw)?;
        let mut mem_db = Connection::open_in_memory().map_err(err)?;
        mem_db
            .deserialize_read_exact(
                rusqlite::MAIN_DB,
                plain_db.as_slice(),
                plain_db.len(),
                false,
            )
            .map_err(err)?;
        restrict_private_file(path);
        Self::init_with_path(mem_db, key, Some(path.to_path_buf()))
    }

    fn verify_legacy_kv_if_unmarked(&self) -> Result<(), MemoryError> {
        let mut stmt = self.db.prepare("SELECT k, v FROM kv").map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        for (k, v) in rows {
            self.open_blob(&v, format!("kv:{k}").as_bytes())
                .map_err(|_| {
                    MemoryError::Storage("wrong key for this legacy memory database".into())
                })?;
        }
        Ok(())
    }

    /// In-memory database, for tests.
    pub fn open_in_memory(key: &[u8; 32]) -> Result<Self, MemoryError> {
        Self::init_with_path(Connection::open_in_memory().map_err(err)?, key, None)
    }

    fn init_with_path(
        db: Connection,
        key: &[u8; 32],
        seal_path: Option<std::path::PathBuf>,
    ) -> Result<Self, MemoryError> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-16384; PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;",
        )
        .map_err(err)?;
        db.execute_batch(SCHEMA).map_err(err)?;
        let cipher = XChaCha20Poly1305::new(key.into());
        let mut me = Self {
            db,
            cipher,
            store: MemoryStore::new(),
            seal_path,
        };
        me.check_key()?;
        me.load()?;
        Ok(me)
    }

    fn sync_sealed(&mut self) -> Result<(), MemoryError> {
        if self.seal_path.is_none() {
            return Ok(());
        }
        let out = {
            let plain_db = self.db.serialize(rusqlite::MAIN_DB).map_err(err)?;
            let mut nonce_bytes = [0u8; 24];
            rand::rng().fill_bytes(&mut nonce_bytes);
            let ct = self
                .cipher
                .encrypt(
                    &XNonce::from(nonce_bytes),
                    Payload {
                        msg: &plain_db,
                        aad: SEALED_DB_AAD,
                    },
                )
                .map_err(|_| MemoryError::Storage("failed to seal database".into()))?;
            let mut out = Vec::with_capacity(SEALED_DB_MAGIC.len() + 24 + ct.len());
            out.extend_from_slice(SEALED_DB_MAGIC);
            out.extend_from_slice(&nonce_bytes);
            out.extend_from_slice(&ct);
            out
        };
        let seal_path = self
            .seal_path
            .as_deref()
            .ok_or_else(|| MemoryError::Storage("missing sealed database path".into()))?;

        #[cfg(unix)]
        {
            let mut tmp = TempFileGuard::new(unique_sibling_path(seal_path, "nxtmp"));
            write_private_bytes(tmp.path(), &out)?;
            std::fs::rename(tmp.path(), seal_path).map_err(err)?;
            tmp.disarm();
        }
        #[cfg(not(unix))]
        write_in_place(seal_path, &out)?;
        Ok(())
    }

    /// A sealed marker proves the key matches the database.
    fn check_key(&mut self) -> Result<(), MemoryError> {
        let marker: Option<Vec<u8>> = self
            .db
            .query_row("SELECT v FROM meta WHERE k = 'keycheck'", [], |r| r.get(0))
            .optional()
            .map_err(err)?;
        match marker {
            Some(blob) => {
                let plain = self.open_blob(&blob, b"meta:keycheck").map_err(|_| {
                    MemoryError::Storage("wrong key for this memory database".into())
                })?;
                if plain != b"nexonic-memory-v1" {
                    return Err(MemoryError::Storage(
                        "memory database marker mismatch".into(),
                    ));
                }
            }
            None => {
                let blob = self.seal(b"nexonic-memory-v1", b"meta:keycheck")?;
                self.db
                    .execute(
                        "INSERT INTO meta (k, v) VALUES ('keycheck', ?1)",
                        params![blob],
                    )
                    .map_err(err)?;
            }
        }
        Ok(())
    }

    fn seal(&self, plain: &[u8], aad: &[u8]) -> Result<Vec<u8>, MemoryError> {
        let mut nonce = [0u8; 24];
        rand::rng().fill_bytes(&mut nonce);
        let ct = self
            .cipher
            .encrypt(&XNonce::from(nonce), Payload { msg: plain, aad })
            .map_err(|_| MemoryError::Storage("encryption failed".into()))?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        Ok(out)
    }

    fn open_blob(&self, blob: &[u8], aad: &[u8]) -> Result<Vec<u8>, MemoryError> {
        if blob.len() < 24 {
            return Err(MemoryError::Storage("corrupt record".into()));
        }
        let (nonce, ct) = blob.split_at(24);
        let nonce: [u8; 24] = nonce
            .try_into()
            .map_err(|_| MemoryError::Storage("corrupt record".into()))?;
        self.cipher
            .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
            .map_err(|_| MemoryError::Storage("record failed authentication".into()))
    }

    fn load(&mut self) -> Result<(), MemoryError> {
        let mut stmt = self
            .db
            .prepare("SELECT id, domain, kind, confidence, never_share, created_at, text, source FROM memories")
            .map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, Vec<u8>>(6)?,
                    r.get::<_, Vec<u8>>(7)?,
                ))
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        drop(stmt);
        for (id, domain, kind, confidence, never, created, text, source) in rows {
            let uid = u64::try_from(id)
                .map_err(|_| MemoryError::Storage("invalid negative memory id".into()))?;
            let created_at = u64::try_from(created)
                .map_err(|_| MemoryError::Storage("invalid negative timestamp".into()))?;
            let text = self.open_blob(&text, format!("mem:{id}:text").as_bytes())?;
            let source = self.open_blob(&source, format!("mem:{id}:source").as_bytes())?;
            self.store.restore(Memory {
                id: MemoryId(uid),
                domain: parse_domain(&domain)?,
                kind: parse_kind(&kind)?,
                text: String::from_utf8(text).map_err(err)?,
                source: String::from_utf8(source).map_err(err)?,
                confidence: confidence as f32,
                never_share_with: parse_agents(&never)?,
                created_at,
            });
        }
        Ok(())
    }

    pub fn remember(&mut self, new: NewMemory) -> Result<MemoryId, MemoryError> {
        let id = self.store.remember(new)?;
        let m = self.store.get(Reader::User, id)?.clone();
        let text = match self.seal(m.text.as_bytes(), format!("mem:{}:text", id.0).as_bytes()) {
            Ok(b) => b,
            Err(e) => {
                let _ = self.store.forget(Reader::User, id);
                return Err(e);
            }
        };
        let source = match self.seal(
            m.source.as_bytes(),
            format!("mem:{}:source", id.0).as_bytes(),
        ) {
            Ok(b) => b,
            Err(e) => {
                let _ = self.store.forget(Reader::User, id);
                return Err(e);
            }
        };
        let res = self.db.execute(
            "INSERT INTO memories (id, domain, kind, confidence, never_share, created_at, text, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.0 as i64,
                domain_str(m.domain),
                kind_str(m.kind),
                f64::from(m.confidence),
                agents_str(&m.never_share_with),
                m.created_at as i64,
                text,
                source
            ],
        );
        if let Err(e) = res {
            let _ = self.store.forget(Reader::User, id);
            return Err(err(e));
        }
        if let Err(e) = self.sync_sealed() {
            let _ = self
                .db
                .execute("DELETE FROM memories WHERE id = ?1", params![id.0 as i64]);
            let _ = self.store.forget(Reader::User, id);
            return Err(e);
        }
        Ok(id)
    }

    /// The user corrects a record's text. The old meaning vector no longer
    /// matches, so it is removed (it is rebuilt on the next recall).
    pub fn correct(&mut self, by: Reader, id: MemoryId, text: &str) -> Result<(), MemoryError> {
        let prev = self.store.get(Reader::User, id).ok().cloned();
        let old_row: Option<(Vec<u8>, f64)> = self
            .db
            .query_row(
                "SELECT text, confidence FROM memories WHERE id = ?1",
                params![id.0 as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(err)?;
        let old_vec: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT v FROM kv WHERE k = ?1",
                params![vector_key(id)],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        self.store.correct(by, id, text)?;
        let m = self.store.get(Reader::User, id)?.clone();
        let blob = match self.seal(m.text.as_bytes(), format!("mem:{}:text", id.0).as_bytes()) {
            Ok(b) => b,
            Err(e) => {
                if let Some(old) = prev {
                    let _ = self.store.forget(Reader::User, id);
                    self.store.restore(old);
                }
                return Err(e);
            }
        };
        if let Err(e) = self
            .db
            .execute(
                "UPDATE memories SET text = ?1, confidence = ?2 WHERE id = ?3",
                params![blob, f64::from(m.confidence), id.0 as i64],
            )
            .map_err(err)
            .and_then(|_| {
                self.db
                    .execute("DELETE FROM kv WHERE k = ?1", params![vector_key(id)])
                    .map_err(err)?;
                self.sync_sealed()
            })
        {
            if let Some((old_text, old_conf)) = old_row {
                let _ = self.db.execute(
                    "UPDATE memories SET text = ?1, confidence = ?2 WHERE id = ?3",
                    params![old_text, old_conf, id.0 as i64],
                );
            }
            if let Some(v) = old_vec {
                let _ = self.db.execute(
                    "INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)",
                    params![vector_key(id), v],
                );
            }
            if let Some(old) = prev {
                let _ = self.store.forget(Reader::User, id);
                self.store.restore(old);
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn share(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        let prev = self.store.get(Reader::User, id).ok().cloned();
        self.store.share(by, id)?;
        if let Err(e) = self
            .db
            .execute(
                "UPDATE memories SET domain = ?1 WHERE id = ?2",
                params![domain_str(Domain::Collective), id.0 as i64],
            )
            .map_err(err)
            .and_then(|_| self.sync_sealed())
        {
            if let Some(old) = prev {
                let _ = self.db.execute(
                    "UPDATE memories SET domain = ?1 WHERE id = ?2",
                    params![domain_str(old.domain), id.0 as i64],
                );
                let _ = self.store.forget(Reader::User, id);
                self.store.restore(old);
            }
            return Err(e);
        }
        Ok(())
    }

    /// Deletes the row (with SQLite secure_delete) and every derived index entry.
    pub fn forget(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        let prev = self.store.get(Reader::User, id).ok().cloned();
        let old_row: Option<(Vec<u8>, Vec<u8>)> = self
            .db
            .query_row(
                "SELECT text, source FROM memories WHERE id = ?1",
                params![id.0 as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(err)?;
        let old_vec: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT v FROM kv WHERE k = ?1",
                params![vector_key(id)],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        self.store.forget(by, id)?;
        if let Err(e) = self
            .db
            .execute("DELETE FROM memories WHERE id = ?1", params![id.0 as i64])
            .map_err(err)
            .and_then(|_| {
                self.db
                    .execute("DELETE FROM kv WHERE k = ?1", params![vector_key(id)])
                    .map_err(err)?;
                self.sync_sealed()
            })
        {
            if let (Some(old), Some((txt, src))) = (prev, old_row) {
                let _ = self.db.execute(
                    "INSERT OR REPLACE INTO memories (id, domain, kind, confidence, never_share, created_at, text, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        old.id.0 as i64,
                        domain_str(old.domain),
                        kind_str(old.kind),
                        f64::from(old.confidence),
                        agents_str(&old.never_share_with),
                        old.created_at as i64,
                        txt,
                        src
                    ],
                );
                self.store.restore(old);
            }
            if let Some(v) = old_vec {
                let _ = self.db.execute(
                    "INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)",
                    params![vector_key(id), v],
                );
            }
            return Err(e);
        }
        Ok(())
    }

    /// Stores the embedding of a record, encrypted like everything else.
    pub fn put_vector(&mut self, id: MemoryId, v: &[f32]) -> Result<(), MemoryError> {
        let mut bytes = Vec::with_capacity(v.len() * 4);
        for x in v {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        let key = vector_key(id);
        let blob = self.seal(&bytes, format!("kv:{key}").as_bytes())?;
        self.put_kv_blob(&key, &blob)
    }

    /// Stores several embeddings with one save of the file. Vectors are rebuilt
    /// on demand, so a failed save is only reported, not rolled back.
    pub fn put_vectors(&mut self, items: &[(MemoryId, Vec<f32>)]) -> Result<(), MemoryError> {
        if items.is_empty() {
            return Ok(());
        }
        for (id, v) in items {
            let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            let key = vector_key(*id);
            let blob = self.seal(&bytes, format!("kv:{key}").as_bytes())?;
            self.db
                .prepare_cached("INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)")
                .map_err(err)?
                .execute(params![key, blob])
                .map_err(err)?;
        }
        self.sync_sealed()
    }

    fn put_kv_blob(&mut self, key: &str, blob: &[u8]) -> Result<(), MemoryError> {
        let prev: Option<Vec<u8>> = {
            let mut q = self
                .db
                .prepare_cached("SELECT v FROM kv WHERE k = ?1")
                .map_err(err)?;
            q.query_row(params![key], |r| r.get(0))
                .optional()
                .map_err(err)?
        };
        let mut stmt = self
            .db
            .prepare_cached(
                "INSERT INTO kv (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            )
            .map_err(err)?;
        stmt.execute(params![key, blob]).map_err(err)?;
        drop(stmt);
        if let Err(e) = self.sync_sealed() {
            match prev {
                Some(old) => {
                    let _ = self.db.execute(
                        "INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)",
                        params![key, old],
                    );
                }
                None => {
                    let _ = self.db.execute("DELETE FROM kv WHERE k = ?1", params![key]);
                }
            }
            return Err(e);
        }
        Ok(())
    }

    /// The stored embedding of a record, if any.
    pub fn vector(&self, id: MemoryId) -> Result<Option<Vec<f32>>, MemoryError> {
        let key = vector_key(id);
        let mut stmt = self
            .db
            .prepare_cached("SELECT v FROM kv WHERE k = ?1")
            .map_err(err)?;
        let blob: Option<Vec<u8>> = stmt
            .query_row(params![key], |r| r.get(0))
            .optional()
            .map_err(err)?;
        let Some(b) = blob else { return Ok(None) };
        let plain = self.open_blob(&b, format!("kv:{key}").as_bytes())?;
        if plain.len() % 4 != 0 {
            return Err(MemoryError::Storage("corrupt vector".into()));
        }
        Ok(Some(
            plain
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect(),
        ))
    }

    pub fn get(&self, reader: Reader, id: MemoryId) -> Result<&Memory, MemoryError> {
        self.store.get(reader, id)
    }
    pub fn search(&self, reader: Reader, query: &str) -> Vec<&Memory> {
        self.store.search(reader, query)
    }
    pub fn context_for(&self, reader: Reader) -> Vec<&str> {
        self.store.context_for(reader)
    }
    pub fn recent(&self, reader: Reader, limit: usize) -> Vec<&Memory> {
        self.store.recent(reader, limit)
    }
    pub fn len(&self) -> usize {
        self.store.len()
    }
    pub fn is_empty(&self) -> bool {
        self.store.is_empty()
    }

    /// Encrypted key/value storage for small app state (e.g. the focus list).
    pub fn put(&mut self, key: &str, value: &str) -> Result<(), MemoryError> {
        // Nothing changed: no need to encrypt and save the whole file again.
        if matches!(self.get_value(key), Ok(Some(old)) if old == value) {
            return Ok(());
        }
        let blob = self.seal(value.as_bytes(), format!("kv:{key}").as_bytes())?;
        self.put_kv_blob(key, &blob)
    }

    pub fn get_value(&self, key: &str) -> Result<Option<String>, MemoryError> {
        let mut stmt = self
            .db
            .prepare_cached("SELECT v FROM kv WHERE k = ?1")
            .map_err(err)?;
        let blob: Option<Vec<u8>> = stmt
            .query_row(params![key], |r| r.get(0))
            .optional()
            .map_err(err)?;
        match blob {
            None => Ok(None),
            Some(b) => {
                let plain = self.open_blob(&b, format!("kv:{key}").as_bytes())?;
                Ok(Some(String::from_utf8(plain).map_err(err)?))
            }
        }
    }
}

#[cfg(windows)]
impl Drop for PersistentMemory {
    fn drop(&mut self) {
        if let Some(ref seal_path) = self.seal_path {
            restrict_private_file(seal_path);
        }
    }
}

fn vector_key(id: MemoryId) -> String {
    format!("vec:v1:{}", id.0)
}

fn domain_str(d: Domain) -> &'static str {
    match d {
        Domain::Private(AgentId::Nexo) => "private:nexo",
        Domain::Collective => "collective",
    }
}
fn parse_domain(s: &str) -> Result<Domain, MemoryError> {
    Ok(match s {
        "private:nexo" | "private:sharee" | "private:core" => Domain::Private(AgentId::Nexo),
        "collective" => Domain::Collective,
        _ => return Err(MemoryError::Storage(format!("unknown domain {s}"))),
    })
}
fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Episodic => "episodic",
        Kind::Semantic => "semantic",
        Kind::Procedural => "procedural",
        Kind::Preference => "preference",
        Kind::Prospective => "prospective",
        Kind::Reflective => "reflective",
    }
}
fn parse_kind(s: &str) -> Result<Kind, MemoryError> {
    Ok(match s {
        "episodic" => Kind::Episodic,
        "semantic" => Kind::Semantic,
        "procedural" => Kind::Procedural,
        "preference" => Kind::Preference,
        "prospective" => Kind::Prospective,
        "reflective" => Kind::Reflective,
        _ => return Err(MemoryError::Storage(format!("unknown kind {s}"))),
    })
}
fn agents_str(set: &BTreeSet<AgentId>) -> String {
    set.iter()
        .map(|a| match a {
            AgentId::Nexo => "nexo",
        })
        .collect::<Vec<_>>()
        .join(",")
}
fn parse_agents(s: &str) -> Result<BTreeSet<AgentId>, MemoryError> {
    s.split(',')
        .filter(|x| !x.is_empty())
        .map(|x| match x {
            "nexo" | "sharee" | "core" => Ok(AgentId::Nexo),
            _ => Err(MemoryError::Storage(format!("unknown agent {x}"))),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEXO: Reader = Reader::Agent(AgentId::Nexo);

    fn new(domain: Domain, text: &str, never: &[AgentId]) -> NewMemory {
        NewMemory {
            domain,
            kind: Kind::Episodic,
            text: text.into(),
            source: "chat".into(),
            confidence: 0.8,
            never_share_with: never.iter().copied().collect(),
        }
    }

    fn tmp() -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "nexonic-mem-{}-{}.db",
            std::process::id(),
            rand::random::<u64>()
        ));
        p
    }

    #[test]
    fn survives_reopen_with_isolation_intact() {
        let path = tmp();
        let key = generate_key();
        let id = {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            m.remember(new(Domain::Collective, "prefers dark theme", &[]))
                .unwrap();
            m.remember(new(
                Domain::Private(AgentId::Nexo),
                "salary talk",
                &[AgentId::Nexo],
            ))
            .unwrap()
        };
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m.get(NEXO, id), Err(MemoryError::Forbidden));
        assert!(m.search(NEXO, "salary").is_empty());
        assert_eq!(m.search(NEXO, "dark").len(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn plaintext_never_reaches_disk() {
        let path = tmp();
        let key = generate_key();
        {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            m.remember(new(Domain::Collective, "ZEBRA-SECRET-PHRASE", &[]))
                .unwrap();
            m.put("focus", "[\"ZEBRA-TASK\"]").unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();
        let hay = String::from_utf8_lossy(&bytes);
        assert!(!hay.contains("ZEBRA"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wrong_key_is_refused() {
        let path = tmp();
        {
            let mut m = PersistentMemory::open(&path, &generate_key()).unwrap();
            m.remember(new(Domain::Collective, "x y", &[])).unwrap();
        }
        assert!(matches!(
            PersistentMemory::open(&path, &generate_key()),
            Err(MemoryError::Storage(_))
        ));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn forget_removes_row() {
        let key = generate_key();
        let mut m = PersistentMemory::open_in_memory(&key).unwrap();
        let id = m
            .remember(new(Domain::Private(AgentId::Nexo), "old note", &[]))
            .unwrap();
        m.forget(Reader::User, id).unwrap();
        let n: i64 =
            m.db.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get(0))
                .unwrap();
        assert_eq!(n, 0);
        assert!(m.is_empty());
    }

    #[test]
    fn vectors_round_trip_and_go_with_the_record() {
        let key = generate_key();
        let mut m = PersistentMemory::open_in_memory(&key).unwrap();
        let id = m
            .remember(new(Domain::Private(AgentId::Nexo), "likes green tea", &[]))
            .unwrap();
        assert_eq!(m.vector(id).unwrap(), None);
        m.put_vector(id, &[0.25, -1.5, 3.0]).unwrap();
        assert_eq!(m.vector(id).unwrap(), Some(vec![0.25, -1.5, 3.0]));
        m.forget(Reader::User, id).unwrap();
        assert_eq!(m.vector(id).unwrap(), None);
        let n: i64 =
            m.db.query_row("SELECT COUNT(*) FROM kv", [], |r| r.get(0))
                .unwrap();
        assert_eq!(n, 0, "no vector left behind");
    }

    #[test]
    fn corrections_are_stored_encrypted_and_survive_reopening() {
        let key = generate_key();
        let path =
            std::env::temp_dir().join(format!("nexonic-correct-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            let id = m
                .remember(new(Domain::Collective, "meeting on Monday", &[]))
                .unwrap();
            m.put_vector(id, &[1.0, 0.0]).unwrap();
            m.correct(Reader::User, id, "meeting on Tuesday").unwrap();
            assert_eq!(m.vector(id).unwrap(), None, "stale vector removed");
            id
        };
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.get(Reader::User, id).unwrap().text, "meeting on Tuesday");
        let raw: Vec<u8> =
            m.db.query_row(
                "SELECT text FROM memories WHERE id = ?1",
                params![id.0 as i64],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            !raw.windows(7).any(|w| w == b"Tuesday"),
            "text is encrypted on disk"
        );
        drop(m);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn kv_round_trip_and_swap_protection() {
        let key = generate_key();
        let mut m = PersistentMemory::open_in_memory(&key).unwrap();
        m.put("a", "alpha").unwrap();
        m.put("b", "beta").unwrap();
        assert_eq!(m.get_value("a").unwrap().as_deref(), Some("alpha"));
        // moving b's ciphertext under key a must fail authentication
        m.db.execute(
            "UPDATE kv SET v = (SELECT v FROM kv WHERE k = 'b') WHERE k = 'a'",
            [],
        )
        .unwrap();
        assert!(m.get_value("a").is_err());
        assert_eq!(m.get_value("missing").unwrap(), None);
    }

    #[test]
    fn share_persists() {
        let path = tmp();
        let key = generate_key();
        let id = {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            let id = m
                .remember(new(Domain::Private(AgentId::Nexo), "rust tip", &[]))
                .unwrap();
            m.share(NEXO, id).unwrap();
            id
        };
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.get(NEXO, id).unwrap().domain, Domain::Collective);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_save_that_was_cut_off_is_finished_on_the_next_start() {
        let path = tmp();
        let key = generate_key();
        let newest = {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            m.put("focus", "saved before the crash").unwrap();
            std::fs::read(&path).unwrap()
        };
        // Crash while the file itself was being rewritten: it is empty or half there.
        for broken in [&b""[..], &newest[..newest.len() / 2]] {
            std::fs::write(journal_path(&path), &newest).unwrap();
            std::fs::write(&path, broken).unwrap();
            let m = PersistentMemory::open(&path, &key).unwrap();
            assert_eq!(
                m.get_value("focus").unwrap().as_deref(),
                Some("saved before the crash")
            );
            assert!(std::fs::read(journal_path(&path)).unwrap().is_empty());
        }
        // Crash while the copy was being written: the file itself is still whole.
        std::fs::write(journal_path(&path), &newest[..newest.len() / 2]).unwrap();
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert!(m.get_value("focus").unwrap().is_some());
        // The copy does not let a wrong key in.
        std::fs::write(journal_path(&path), &newest).unwrap();
        assert!(PersistentMemory::open(&path, &generate_key()).is_err());
        let _ = std::fs::remove_file(journal_path(&path));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn writing_in_place_leaves_no_copy_behind() {
        let path = tmp();
        write_in_place(&path, b"one").unwrap();
        write_in_place(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert!(std::fs::read(journal_path(&path)).unwrap().is_empty());
        let _ = std::fs::remove_file(journal_path(&path));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn several_vectors_are_saved_together() {
        let path = tmp();
        let key = generate_key();
        {
            let mut m = PersistentMemory::open(&path, &key).unwrap();
            m.put_vectors(&[(MemoryId(1), vec![0.5, 1.0]), (MemoryId(2), vec![-1.0])])
                .unwrap();
        }
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.vector(MemoryId(1)).unwrap(), Some(vec![0.5, 1.0]));
        assert_eq!(m.vector(MemoryId(2)).unwrap(), Some(vec![-1.0]));
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn database_file_uses_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmp();
        let key = generate_key();
        let _m = PersistentMemory::open(&path, &key).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sealed_database_file_hides_sqlite_schema_and_migrates_legacy_files() {
        let path = tmp();
        let key = generate_key();
        // Seed a legacy unsealed-header SQLite file using the old schema + ciphertext blobs.
        {
            let legacy_db = Connection::open(&path).unwrap();
            legacy_db.execute_batch(SCHEMA).unwrap();
            let cipher = XChaCha20Poly1305::new((&(*key)).into());
            let mut n_chk = [0u8; 24];
            let mut n_txt = [0u8; 24];
            let mut n_src = [0u8; 24];
            rand::rng().fill_bytes(&mut n_chk);
            rand::rng().fill_bytes(&mut n_txt);
            rand::rng().fill_bytes(&mut n_src);
            let seal_legacy = |plain: &[u8], aad: &[u8], nonce: [u8; 24]| -> Vec<u8> {
                let ct = cipher
                    .encrypt(&XNonce::from(nonce), Payload { msg: plain, aad })
                    .unwrap();
                [&nonce[..], &ct[..]].concat()
            };
            legacy_db
                .execute(
                    "INSERT INTO kv (k, v) VALUES (?1, ?2)",
                    params![
                        "__key_check__",
                        seal_legacy(b"nexonic-key-v1", b"kv:__key_check__", n_chk)
                    ],
                )
                .unwrap();
            legacy_db
                .execute(
                    "INSERT INTO memories (id, domain, kind, confidence, never_share, created_at, text, source)
                     VALUES (1, 'collective', 'semantic', 0.9, '', 1700000000, ?1, ?2)",
                    params![
                        seal_legacy(b"legacy secret phrase", b"mem:1:text", n_txt),
                        seal_legacy(b"import", b"mem:1:source", n_src)
                    ],
                )
                .unwrap();
        }
        assert!(std::fs::read(&path).unwrap().starts_with(SQLITE_HEADER));

        // Opening migrates it immediately to an NXDBV1 sealed envelope.
        {
            let m = PersistentMemory::open(&path, &key).unwrap();
            assert_eq!(m.len(), 1);
            assert_eq!(
                m.get(NEXO, MemoryId(1)).unwrap().text,
                "legacy secret phrase"
            );
        }
        let sealed_raw = std::fs::read(&path).unwrap();
        assert!(sealed_raw.starts_with(SEALED_DB_MAGIC));
        assert!(!sealed_raw
            .windows(SQLITE_HEADER.len())
            .any(|w| w == SQLITE_HEADER));
        assert!(!sealed_raw.windows(8).any(|w| w == b"memories"));

        // Re-opening the sealed file still loads everything accurately.
        let reopened = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(reopened.len(), 1);
        assert_eq!(
            reopened.get(NEXO, MemoryId(1)).unwrap().text,
            "legacy secret phrase"
        );
        let _ = std::fs::remove_file(&path);
    }
}
