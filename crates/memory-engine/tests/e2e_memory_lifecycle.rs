use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use nexonic_memory_engine::persist::{generate_key, PersistentMemory};
use nexonic_memory_engine::{AgentId, Domain, Kind, MemoryError, NewMemory, Reader};

fn temp_db(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut p = std::env::temp_dir();
    p.push(format!(
        "nexonic_e2e_{tag}_{}_{}.sqlite",
        std::process::id(),
        n
    ));
    p
}

#[test]
fn encrypted_persistent_memory_enforces_isolation_confidentiality_vectors_and_reopen() {
    let path = temp_db("lifecycle");
    let _ = fs::remove_file(&path);
    let key = generate_key();
    let wrong_key = generate_key();

    let (sharee_id, confidential_id, shared_id);
    {
        let mut mem = PersistentMemory::open(&path, &key).expect("open encrypted store");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "SQLite file must enforce 0600 permissions");
        }

        sharee_id = mem
            .remember(NewMemory {
                domain: Domain::Private(AgentId::Sharee),
                kind: Kind::Semantic,
                text: "User prefers calm morning standups".into(),
                source: "e2e".into(),
                confidence: 0.92,
                never_share_with: BTreeSet::new(),
            })
            .unwrap();

        let mut exclude = BTreeSet::new();
        exclude.insert(AgentId::Sharee);
        confidential_id = mem
            .remember(NewMemory {
                domain: Domain::Private(AgentId::Nexa),
                kind: Kind::Semantic,
                text: "Private surprise gift note for Sharee".into(),
                source: "e2e".into(),
                confidence: 0.95,
                never_share_with: exclude,
            })
            .unwrap();

        shared_id = mem
            .remember(NewMemory {
                domain: Domain::Collective,
                kind: Kind::Preference,
                text: "Workspace launch target is Q4".into(),
                source: "e2e".into(),
                confidence: 0.9,
                never_share_with: BTreeSet::new(),
            })
            .unwrap();

        // Embeddings persist alongside encrypted memories and clear cleanly on user correction
        mem.put_vector(shared_id, &[0.25, 0.5, 0.75]).unwrap();
        assert_eq!(mem.vector(shared_id).unwrap(), Some(vec![0.25, 0.5, 0.75]));

        // Confidential memory can never be promoted into Collective domain
        assert_eq!(
            mem.share(Reader::User, confidential_id),
            Err(MemoryError::ConfidentialityConflict)
        );

        // Agents cannot read each other's private or excluded memories
        assert_eq!(
            mem.get(Reader::Agent(AgentId::Nexa), sharee_id),
            Err(MemoryError::Forbidden)
        );
        assert_eq!(
            mem.get(Reader::Agent(AgentId::Sharee), confidential_id),
            Err(MemoryError::Forbidden)
        );
        assert!(mem
            .context_for(Reader::Agent(AgentId::Sharee))
            .iter()
            .all(|s| !s.contains("surprise")));

        mem.put("focus", r#"[{"id":"t1","text":"Run E2E","done":true}]"#)
            .unwrap();
    }

    // Wrong key must be refused immediately without corrupting disk state
    assert!(PersistentMemory::open(&path, &wrong_key).is_err());

    // Reopening with the real key restores every record, vector, and kv state cleanly
    {
        let mut reopened = PersistentMemory::open(&path, &key).expect("reopen with real key");
        assert_eq!(reopened.len(), 3);
        assert_eq!(
            reopened.vector(shared_id).unwrap(),
            Some(vec![0.25, 0.5, 0.75])
        );
        assert!(reopened
            .get_value("focus")
            .unwrap()
            .unwrap()
            .contains("Run E2E"));

        reopened
            .correct(Reader::User, shared_id, "Workspace launch target is 1 Dec")
            .unwrap();
        assert_eq!(
            reopened.vector(shared_id).unwrap(),
            None,
            "correction must invalidate stale embedding"
        );
        assert_eq!(
            reopened.get(Reader::User, shared_id).unwrap().text,
            "Workspace launch target is 1 Dec"
        );

        reopened.forget(Reader::User, sharee_id).unwrap();
        assert_eq!(
            reopened.get(Reader::User, sharee_id),
            Err(MemoryError::Forbidden)
        );
    }

    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(format!("{}-wal", path.display()));
    let _ = fs::remove_file(format!("{}-shm", path.display()));
}
