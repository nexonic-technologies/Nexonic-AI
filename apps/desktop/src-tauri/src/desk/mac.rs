//! macOS: one `nexonic-see serve` process answers every step while Nexo works.
//!
//! Requests and answers are single JSON lines with an `id`. A request that was handed over is
//! never sent again (a click must not happen twice); only a helper that could not be reached is
//! started anew. When it has been idle for a few minutes it is ended.
// The conversation with the helper is plain Rust, so it is also tested on other systems.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const TIMEOUT: Duration = Duration::from_secs(25);
const IDLE: Duration = Duration::from_secs(180);

struct Live {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<String>,
    next: u64,
    used: Instant,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);

fn start(helper: &Path) -> Result<Live, String> {
    let mut child = Command::new(helper)
        .args(["serve", &std::process::id().to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The helper could not start: {e}"))?;
    let stdin = child.stdin.take().ok_or("no helper input")?;
    let stdout = child.stdout.take().ok_or("no helper output")?;
    let (tx, answers) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Ok(Live {
        child,
        stdin,
        answers,
        next: 0,
        used: Instant::now(),
    })
}

impl Live {
    /// Hands a request over. `Err` means the helper never got it.
    fn send(&mut self, args: &[&str]) -> Result<u64, String> {
        self.next += 1;
        self.used = Instant::now();
        let mut line = json!({"id": self.next, "args": args}).to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| e.to_string())?;
        Ok(self.next)
    }

    /// Waits for the answer with this id; late answers to earlier requests are skipped.
    fn answer(&mut self, id: u64, wait: Duration) -> Result<Value, String> {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.answers.recv_timeout(left) {
                Ok(line) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if v["id"].as_u64() == Some(id) {
                            return Ok(v);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err("The helper took too long.".into()),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("The helper stopped before it answered. Try again.".into())
                }
            }
        }
    }
}

fn ask_in(
    slot: &mut Option<Live>,
    helper: &Path,
    args: &[&str],
    wait: Duration,
) -> Result<Value, String> {
    let handed = match slot.as_mut().map(|l| l.send(args)) {
        Some(Ok(id)) => id,
        // Not running, or it ended while idle: nothing was handed over, so start it.
        _ => {
            *slot = Some(start(helper)?);
            slot.as_mut()
                .ok_or("no helper")?
                .send(args)
                .map_err(|e| format!("The helper could not be reached: {e}"))?
        }
    };
    let got = slot.as_mut().ok_or("no helper")?.answer(handed, wait);
    match got {
        Ok(v) if v["type"] == "error" => Err(v["message"]
            .as_str()
            .unwrap_or("It did not work.")
            .to_string()),
        Ok(v) => Ok(v),
        Err(e) => {
            // It hangs or is gone: the next request gets a fresh one.
            *slot = None;
            Err(e)
        }
    }
}

/// Ends the helper after a few quiet minutes.
pub fn rest() {
    if let Ok(mut l) = LIVE.try_lock() {
        if l.as_ref().is_some_and(|l| l.used.elapsed() > IDLE) {
            *l = None;
        }
    }
}

#[cfg(target_os = "macos")]
mod app {
    use super::*;
    use crate::desk::{Acted, Spot};
    use crate::see::Seen;
    use crate::sensors::ScreenUiSnapshot;
    use tauri::AppHandle;

    fn ask(app: &AppHandle, args: &[&str]) -> Result<Value, String> {
        let helper = crate::see::helper_path(app).ok_or(
            "Working with the screen is not included in this build (development build). Release builds ship it inside the app.",
        )?;
        let mut slot = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        ask_in(&mut slot, &helper, args, TIMEOUT)
    }

    pub fn act(app: &AppHandle, kind: &str, value: &str) -> Result<Acted, String> {
        let v = ask(app, &["act", kind, value])?;
        Ok(Acted {
            did: v["did"].as_str().unwrap_or("Done").to_string(),
            point: v["x"].as_f64().zip(v["y"].as_f64()),
        })
    }

    pub fn look(app: &AppHandle) -> Result<Seen, String> {
        let v = ask(app, &["look"])?;
        crate::see::check_preview(serde_json::from_value(v).map_err(|e| e.to_string())?)
    }

    pub fn ui(app: &AppHandle) -> Result<ScreenUiSnapshot, String> {
        serde_json::from_value(ask(app, &["screen_ui"])?).map_err(|e| e.to_string())
    }

    pub fn locate(app: &AppHandle, name: &str) -> Result<Spot, String> {
        serde_json::from_value(ask(app, &["locate", name])?).map_err(|e| e.to_string())
    }
}
#[cfg(target_os = "macos")]
pub use app::{act, locate, look, ui};

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in helper: answers with what it was asked, counts its starts, and can stop or hang.
    fn helper(name: &str, body: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nx-live-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("see.sh");
        std::fs::write(
            &p,
            format!(
                "#!/bin/bash\necho s >> \"{}/starts\"\n{body}\n",
                dir.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn starts(p: &Path) -> usize {
        std::fs::read_to_string(p.with_file_name("starts"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    const ECHO: &str = r#"while read -r l; do id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/'); echo "noise"; echo "{\"type\":\"act\",\"did\":\"ok $id\",\"id\":$id}"; done"#;

    #[test]
    fn one_helper_answers_many_steps() {
        let p = helper("many", ECHO);
        let mut slot = None;
        for n in 1..=5 {
            let v = ask_in(&mut slot, &p, &["act", "click", "Save"], TIMEOUT).unwrap();
            assert_eq!(v["did"], format!("ok {n}"));
        }
        assert_eq!(starts(&p), 1);
    }

    #[test]
    fn a_step_that_was_handed_over_is_never_sent_twice() {
        // Reads one request, then ends without answering.
        let p = helper("gone", "read -r l; echo \"$l\" >> \"$0.log\"; exit 0");
        let mut slot = None;
        assert!(ask_in(&mut slot, &p, &["act", "click", "Send"], TIMEOUT).is_err());
        let seen = std::fs::read_to_string(format!("{}.log", p.display())).unwrap();
        assert_eq!(seen.lines().count(), 1);
        assert_eq!(starts(&p), 1);
        assert!(slot.is_none(), "the next step starts a fresh helper");
    }

    #[test]
    fn a_hanging_helper_is_replaced_and_errors_are_in_words() {
        let p = helper("hang", "sleep 30");
        let mut slot = None;
        let e = ask_in(&mut slot, &p, &["look"], Duration::from_millis(200)).unwrap_err();
        assert!(e.contains("too long"), "{e}");
        let p = helper(
            "err",
            r#"while read -r l; do echo '{"type":"error","message":"Allow Nexonic AI","code":"axDenied","id":1}'; done"#,
        );
        assert_eq!(
            ask_in(&mut slot, &p, &["screen_ui"], TIMEOUT).unwrap_err(),
            "Allow Nexonic AI"
        );
        assert!(slot.is_some(), "a refused step does not end the helper");
    }
}
