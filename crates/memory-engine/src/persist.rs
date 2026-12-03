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

pub struct PersistentMemory {
    db: Connection,
    cipher: XChaCha20Poly1305,
    store: MemoryStore,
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

impl PersistentMemory {
    /// Opens (or creates) the database at `path` and loads it with `key`.
    /// Enforces owner-only file permissions (`0600` on Unix) on the database
    /// and its WAL/SHM files. A wrong key is detected on open and refused.
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, MemoryError> {
        let db = Connection::open(path).map_err(err)?;
        let me = Self::init(db, key)?;
        restrict_private_file(path);
        if let Some(s) = path.to_str() {
            restrict_private_file(Path::new(&format!("{s}-wal")));
            restrict_private_file(Path::new(&format!("{s}-shm")));
        }
        Ok(me)
    }

    /// In-memory database, for tests.
    pub fn open_in_memory(key: &[u8; 32]) -> Result<Self, MemoryError> {
        Self::init(Connection::open_in_memory().map_err(err)?, key)
    }

    fn init(db: Connection, key: &[u8; 32]) -> Result<Self, MemoryError> {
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
        };
        me.check_key()?;
        me.load()?;
        Ok(me)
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
            let text = self.open_blob(&text, format!("mem:{id}:text").as_bytes())?;
            let source = self.open_blob(&source, format!("mem:{id}:source").as_bytes())?;
            self.store.restore(Memory {
                id: MemoryId(id as u64),
                domain: parse_domain(&domain)?,
                kind: parse_kind(&kind)?,
                text: String::from_utf8(text).map_err(err)?,
                source: String::from_utf8(source).map_err(err)?,
                confidence: confidence as f32,
                never_share_with: parse_agents(&never)?,
                created_at: created as u64,
            });
        }
        Ok(())
    }

    pub fn remember(&mut self, new: NewMemory) -> Result<MemoryId, MemoryError> {
        let id = self.store.remember(new)?;
        let m = self.store.get(Reader::User, id)?.clone();
        let text = self.seal(m.text.as_bytes(), format!("mem:{}:text", id.0).as_bytes())?;
        let source = self.seal(
            m.source.as_bytes(),
            format!("mem:{}:source", id.0).as_bytes(),
        )?;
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
            // keep memory and disk consistent
            let _ = self.store.forget(Reader::User, id);
            return Err(err(e));
        }
        Ok(id)
    }

    /// The user corrects a record's text. The old meaning vector no longer
    /// matches, so it is removed (it is rebuilt on the next recall).
    pub fn correct(&mut self, by: Reader, id: MemoryId, text: &str) -> Result<(), MemoryError> {
        self.store.correct(by, id, text)?;
        let m = self.store.get(Reader::User, id)?.clone();
        let blob = self.seal(m.text.as_bytes(), format!("mem:{}:text", id.0).as_bytes())?;
        self.db
            .execute(
                "UPDATE memories SET text = ?1, confidence = ?2 WHERE id = ?3",
                params![blob, f64::from(m.confidence), id.0 as i64],
            )
            .map_err(err)?;
        self.db
            .execute("DELETE FROM kv WHERE k = ?1", params![vector_key(id)])
            .map_err(err)?;
        Ok(())
    }

    pub fn share(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        self.store.share(by, id)?;
        self.db
            .execute(
                "UPDATE memories SET domain = ?1 WHERE id = ?2",
                params![domain_str(Domain::Collective), id.0 as i64],
            )
            .map_err(err)?;
        Ok(())
    }

    /// Deletes the row (with SQLite secure_delete) and every derived index entry.
    pub fn forget(&mut self, by: Reader, id: MemoryId) -> Result<(), MemoryError> {
        self.store.forget(by, id)?;
        self.db
            .execute("DELETE FROM memories WHERE id = ?1", params![id.0 as i64])
            .map_err(err)?;
        // Derived data goes with the record: its embedding can reveal content.
        self.db
            .execute("DELETE FROM kv WHERE k = ?1", params![vector_key(id)])
            .map_err(err)?;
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
        let mut stmt = self
            .db
            .prepare_cached(
                "INSERT INTO kv (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            )
            .map_err(err)?;
        stmt.execute(params![key, blob]).map_err(err)?;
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
        let blob = self.seal(value.as_bytes(), format!("kv:{key}").as_bytes())?;
        let mut stmt = self
            .db
            .prepare_cached(
                "INSERT INTO kv (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            )
            .map_err(err)?;
        stmt.execute(params![key, blob]).map_err(err)?;
        Ok(())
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

fn vector_key(id: MemoryId) -> String {
    format!("vec:v1:{}", id.0)
}

fn domain_str(d: Domain) -> &'static str {
    match d {
        Domain::Private(AgentId::Sharee) => "private:sharee",
        Domain::Collective => "collective",
    }
}
fn parse_domain(s: &str) -> Result<Domain, MemoryError> {
    Ok(match s {
        "private:sharee" | "private:core" => Domain::Private(AgentId::Sharee),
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
            AgentId::Sharee => "sharee",
        })
        .collect::<Vec<_>>()
        .join(",")
}
fn parse_agents(s: &str) -> Result<BTreeSet<AgentId>, MemoryError> {
    s.split(',')
        .filter(|x| !x.is_empty())
        .map(|x| match x {
            "sharee" | "core" => Ok(AgentId::Sharee),
            _ => Err(MemoryError::Storage(format!("unknown agent {x}"))),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAREE: Reader = Reader::Agent(AgentId::Sharee);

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
                Domain::Private(AgentId::Sharee),
                "salary talk",
                &[AgentId::Sharee],
            ))
            .unwrap()
        };
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m.get(SHAREE, id), Err(MemoryError::Forbidden));
        assert!(m.search(SHAREE, "salary").is_empty());
        assert_eq!(m.search(SHAREE, "dark").len(), 1);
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
            .remember(new(Domain::Private(AgentId::Sharee), "old note", &[]))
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
            .remember(new(
                Domain::Private(AgentId::Sharee),
                "likes green tea",
                &[],
            ))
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
                .remember(new(Domain::Private(AgentId::Sharee), "rust tip", &[]))
                .unwrap();
            m.share(SHAREE, id).unwrap();
            id
        };
        let m = PersistentMemory::open(&path, &key).unwrap();
        assert_eq!(m.get(SHAREE, id).unwrap().domain, Domain::Collective);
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
}
