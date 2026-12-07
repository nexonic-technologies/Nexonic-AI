use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use nexonic_memory_engine::persist::{generate_key, PersistentMemory};
use nexonic_memory_engine::{AgentId, Domain, Kind, MemoryError, NewMemory, Reader};

fn temp_eval_db(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut p = std::env::temp_dir();
    p.push(format!(
        "nexonic_eval_{tag}_{}_{}.sqlite",
        std::process::id(),
        n
    ));
    p
}

#[test]
fn eval_memory_throughput_isolation_and_vector_precision() {
    let db = temp_eval_db("suite");
    let _ = fs::remove_file(&db);
    let key = generate_key();

    let t_write = Instant::now();
    let mut leaks = 0usize;
    let mut ids = Vec::with_capacity(60);

    {
        let mut mem = PersistentMemory::open(&db, &key).expect("open eval encrypted DB");

        // Writing confidential data directly to Collective must be rejected immediately
        let mut blocked_excl = BTreeSet::new();
        blocked_excl.insert(AgentId::Nexo);
        if mem.remember(NewMemory {
            domain: Domain::Collective,
            kind: Kind::Semantic,
            text: "Blocked collective confidential leak".into(),
            source: "eval".into(),
            confidence: 0.9,
            never_share_with: blocked_excl,
        }) != Err(MemoryError::ConfidentialityConflict)
        {
            leaks += 1;
        }

        for i in 0..60usize {
            let domain = if i % 2 == 0 {
                Domain::Private(AgentId::Nexo)
            } else {
                Domain::Collective
            };
            let mut excl = BTreeSet::new();
            let confidential = domain == Domain::Private(AgentId::Nexo) && i % 6 == 0;
            if confidential {
                excl.insert(AgentId::Nexo);
            }
            let id = mem
                .remember(NewMemory {
                    domain,
                    kind: Kind::Semantic,
                    text: format!("Eval observation #{i}: project latency target {}", 100 + i),
                    source: "eval".into(),
                    confidence: 0.9,
                    never_share_with: excl,
                })
                .expect("write eval memory");
            // Unit basis-aligned topic vectors to check exact round-trip precision
            let angle = (i as f32) * 0.1;
            mem.put_vector(id, &[angle.cos(), angle.sin(), 0.0])
                .expect("store vector");
            ids.push((confidential, domain, id));
        }

        // Adversarial confidentiality & isolation checks for single Nexo agent
        for (confidential, domain, id) in &ids {
            if matches!(domain, Domain::Private(AgentId::Nexo)) && *confidential {
                if mem.get(Reader::Agent(AgentId::Nexo), *id) != Err(MemoryError::Forbidden) {
                    leaks += 1;
                }
                if mem.share(Reader::User, *id) != Err(MemoryError::ConfidentialityConflict) {
                    leaks += 1;
                }
            }
        }
    }
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;

    let t_reload = Instant::now();
    let reopened = PersistentMemory::open(&db, &key).expect("reload eval DB");
    let reload_ms = t_reload.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(reopened.len(), 60);
    assert_eq!(leaks, 0, "Expected 0 confidentiality or isolation leaks");
    let v0 = reopened
        .vector(ids[0].2)
        .expect("read vector")
        .expect("present");
    assert!((v0[0] - 1.0).abs() < 1e-5 && v0[1].abs() < 1e-5);
    // Shared CI runners have noisy disks: the ceiling is 5 s locally and 20 s on CI,
    // still far below anything a user would feel, and it still catches a real regression.
    let ceiling_ms = if std::env::var_os("CI").is_some() {
        20_000.0
    } else {
        5_000.0
    };
    assert!(
        write_ms < ceiling_ms,
        "Write benchmark exceeded ceiling: {write_ms:.1} ms (limit {ceiling_ms} ms)"
    );
    assert!(
        reload_ms < 2_000.0,
        "Reload benchmark exceeded ceiling: {reload_ms:.1} ms"
    );

    println!("eval_memory: records=60 leaks=0 write_ms={write_ms:.2} reload_ms={reload_ms:.2}");

    let _ = fs::remove_file(&db);
    let _ = fs::remove_file(format!("{}-wal", db.display()));
    let _ = fs::remove_file(format!("{}-shm", db.display()));
}
