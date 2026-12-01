use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use nexonic_ai_desktop_lib::{detect_system, AppState};
use nexonic_memory_engine::persist::generate_key;
use nexonic_permissions::{
    Actor, Capability, Decision, DenyReason, PermissionError, Permissions, Scope,
};

fn temp_path(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut p = std::env::temp_dir();
    p.push(format!(
        "nexonic_desktop_e2e_{tag}_{}_{}.sqlite",
        std::process::id(),
        n
    ));
    p
}

#[test]
fn desktop_app_state_boots_detects_hardware_and_enforces_permission_lifecycle() {
    let db = temp_path("appstate");
    let _ = fs::remove_file(&db);
    let key = generate_key();

    let state = AppState::open_persistent(&db, &key).expect("open AppState on disk");
    assert!(state.is_persistent());
    assert_eq!(state.db_path(), Some(db.as_path()));
    assert_eq!(state.storage_error(), None);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&db).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let sys = detect_system();
    assert!(!sys.chip.is_empty());
    assert!(sys.cpu_cores > 0);
    assert!(sys.memory_bytes > 0);
    assert!(!sys.app_version.is_empty());

    // Permission lifecycle: off by default -> self-grant refused -> scoped user grant -> emergency stop -> user resume
    let mut perms = Permissions::new();
    let agent = Actor::Agent("Sharee".into());
    assert_eq!(
        perms.check(
            &agent,
            Capability::FilesAndFolders,
            Some("/Users/test/notes.md")
        ),
        Decision::Denied(DenyReason::NotGranted)
    );

    assert_eq!(
        perms.grant(&agent, Capability::FilesAndFolders, Scope::Any),
        Err(PermissionError::NotAuthorized(agent.clone()))
    );

    let mut allowed = BTreeSet::new();
    allowed.insert("/Users/test".to_string());
    perms
        .grant(
            &Actor::User,
            Capability::FilesAndFolders,
            Scope::Only(allowed),
        )
        .unwrap();
    assert_eq!(
        perms.check(
            &agent,
            Capability::FilesAndFolders,
            Some("/Users/test/notes.md")
        ),
        Decision::Allowed
    );
    assert_eq!(
        perms.check(&agent, Capability::FilesAndFolders, Some("/etc/passwd")),
        Decision::Denied(DenyReason::OutOfScope)
    );

    perms.emergency_stop();
    assert!(perms.is_stopped());
    assert_eq!(
        perms.check(
            &agent,
            Capability::FilesAndFolders,
            Some("/Users/test/notes.md")
        ),
        Decision::Denied(DenyReason::EmergencyStopActive)
    );
    assert_eq!(
        perms.resume(&agent),
        Err(PermissionError::NotAuthorized(agent.clone()))
    );

    perms.resume(&Actor::User).unwrap();
    assert!(!perms.is_stopped());
    // Grants remain cleared after resume until explicitly re-granted by user
    assert_eq!(
        perms.check(
            &agent,
            Capability::FilesAndFolders,
            Some("/Users/test/notes.md")
        ),
        Decision::Denied(DenyReason::NotGranted)
    );

    drop(state);
    let _ = fs::remove_file(&db);
    let _ = fs::remove_file(format!("{}-wal", db.display()));
    let _ = fs::remove_file(format!("{}-shm", db.display()));
}
