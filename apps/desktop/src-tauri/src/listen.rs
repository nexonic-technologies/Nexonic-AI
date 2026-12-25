//! Listening: the user talks, Nexo gets the text.
//!
//! Speech is recognised on the Mac by the bundled helper `nexonic-listen`
//! (services/listen, Apple's Speech framework with on-device recognition only).
//! It runs only while the user has the microphone on, only when Microphone is
//! granted in the app's own permissions, and stops on the emergency stop. Audio
//! is never written to disk or sent anywhere; only the recognised text comes back.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin};
use std::sync::{Arc, Mutex};

use nexonic_permissions::{Actor, Capability, Decision};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::AppState;

/// One line from the helper, forwarded to the interface as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ListenEvent {
    Ready {
        locale: String,
    },
    /// Microphone input level, 0–1.
    Level {
        value: f32,
    },
    Partial {
        text: String,
    },
    Final {
        text: String,
    },
    Error {
        message: String,
        code: Option<String>,
    },
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenLocale {
    pub id: String,
    pub name: String,
    /// Recognised on this Mac; other languages are not offered.
    pub on_device: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenStatus {
    /// The helper is in this build and runs on this Mac.
    pub available: bool,
    /// Why listening is unavailable, in words for the user.
    pub reason: Option<String>,
    /// What the user should know about how it listens.
    #[serde(default)]
    pub note: Option<String>,
    /// macOS permission for speech recognition: authorized, denied, notDetermined, …
    pub speech: String,
    /// macOS permission for the microphone.
    pub microphone: String,
    pub locales: Vec<ListenLocale>,
    /// The user's preferred languages in macOS, most preferred first.
    pub preferred: Vec<String>,
}

#[cfg(any(test, not(any(target_os = "linux", target_os = "windows"))))]
#[derive(Deserialize)]
struct HelperStatus {
    speech: String,
    microphone: String,
    locales: Vec<ListenLocale>,
    preferred: Vec<String>,
}

/// Reads one output line of the helper; anything else is ignored.
pub fn parse_event(line: &str) -> Option<ListenEvent> {
    serde_json::from_str(line.trim()).ok()
}

/// The status line of `nexonic-listen status`.
#[cfg(any(test, not(any(target_os = "linux", target_os = "windows"))))]
pub fn parse_status(output: &str) -> Option<ListenStatus> {
    let line = output.lines().find(|l| l.contains("\"status\""))?;
    let s: HelperStatus = serde_json::from_str(line).ok()?;
    Some(ListenStatus {
        available: true,
        reason: None,
        note: None,
        speech: s.speech,
        microphone: s.microphone,
        locales: s.locales,
        preferred: s.preferred,
    })
}

/// Locale identifiers are short ASCII tags such as `en_US` or `ur-PK`.
pub fn valid_locale(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '@' || c == '=')
}

/// The running helper, while the user is talking.
#[derive(Default)]
pub struct ListenState {
    session: Arc<Mutex<Option<Session>>>,
}

struct Session {
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    id: u64,
    child: Child,
    input: ChildStdin,
}

impl ListenState {
    fn send(&self, command: &str) -> bool {
        #[cfg(target_os = "windows")]
        crate::listen_windows::stop();
        let Ok(mut guard) = self.session.lock() else {
            return false;
        };
        match guard.as_mut() {
            Some(s) => writeln!(s.input, "{command}").is_ok(),
            None => false,
        }
    }

    /// Ends listening at once (emergency stop, Microphone turned off, app closing).
    pub fn cancel(&self) {
        #[cfg(target_os = "windows")]
        crate::listen_windows::cancel();
        if let Ok(mut guard) = self.session.lock() {
            if let Some(mut s) = guard.take() {
                let _ = writeln!(s.input, "cancel");
                let _ = s.child.kill();
                let _ = s.child.wait();
            }
        }
    }
}

/// The bundled on-device listening helper (also used by the wake word).
pub(crate) fn helper(app: &AppHandle) -> Option<PathBuf> {
    helper_path(app)
}

fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEXONIC_LISTEN_HELPER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let p = app
        .path()
        .resource_dir()
        .ok()?
        .join("helpers/nexonic-listen");
    p.is_file().then_some(p)
}

fn unavailable(reason: &str) -> ListenStatus {
    ListenStatus {
        available: false,
        reason: Some(reason.into()),
        ..ListenStatus::default()
    }
}

fn mic_allowed(state: &AppState) -> Result<(), String> {
    let mut p = state.permissions.lock().map_err(|e| e.to_string())?;
    match p.check(&Actor::User, Capability::Microphone, None) {
        Decision::Allowed => Ok(()),
        Decision::Denied(_) if p.is_stopped() => {
            Err("Emergency stop is on. Resume in Awareness & System to use the microphone.".into())
        }
        Decision::Denied(_) => Err(
            "Microphone is off. Turn it on in Awareness & System to talk to your assistant.".into(),
        ),
    }
}

fn default_bridge_locales() -> Vec<ListenLocale> {
    vec![
        ListenLocale {
            id: "en-US".into(),
            name: "English (United States)".into(),
            on_device: true,
        },
        ListenLocale {
            id: "ur-PK".into(),
            name: "Urdu (Pakistan)".into(),
            on_device: true,
        },
    ]
}

#[cfg(target_os = "linux")]
fn has_cmd(bin: &str) -> bool {
    use std::process::{Command, Stdio};
    Command::new("which")
        .arg(bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[tauri::command]
pub async fn listen_status(app: AppHandle) -> ListenStatus {
    if cfg!(target_os = "android") {
        return ListenStatus {
            available: true,
            reason: None,
            note: None,
            speech: "bridge".into(),
            microphone: "prompt".into(),
            locales: default_bridge_locales(),
            preferred: vec!["en-US".into(), "ur-PK".into()],
        };
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(crate::listen_windows::status)
            .await
            .unwrap_or_else(|_| unavailable("Windows' speech recognition did not answer."))
    }
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        let audio_ok = has_cmd("parecord") || has_cmd("arecord") || has_cmd("pw-record");
        if !audio_ok {
            return unavailable(
                "Install PipeWire / PulseAudio / ALSA tools for Linux microphone capture.",
            );
        }
        unavailable("Talking is not part of Nexonic AI for Linux yet. Typing works everywhere.")
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let Some(helper) = helper_path(&app) else {
            return unavailable(
                "Listening is not included in this build (development build). Release builds ship it inside the app.",
            );
        };
        let out = tauri::async_runtime::spawn_blocking(move || {
            std::process::Command::new(helper).arg("status").output()
        })
        .await;
        match out {
            Ok(Ok(o)) => parse_status(&String::from_utf8_lossy(&o.stdout))
                .unwrap_or_else(|| unavailable("The listening helper did not answer.")),
            _ => unavailable("The listening helper could not start."),
        }
    }
}

/// Starts listening in `locale`. Events stream to `on_event` until `End`.
#[tauri::command]
pub async fn listen_start(
    app: AppHandle,
    state: State<'_, AppState>,
    listen: State<'_, ListenState>,
    locale: String,
    on_event: Channel<ListenEvent>,
) -> Result<(), String> {
    mic_allowed(&state)?;
    if !valid_locale(&locale) {
        return Err(format!("Unknown language: {locale}"));
    }
    #[cfg(target_os = "windows")]
    {
        let _ = &listen;
        crate::wake::pause(&app);
        crate::listen_windows::start(app, locale, on_event);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    start_helper(app, &listen, &locale, on_event)
}

/// The bundled helper of macOS listens and writes down what it hears.
#[cfg(not(target_os = "windows"))]
fn start_helper(
    app: AppHandle,
    listen: &ListenState,
    locale: &str,
    on_event: Channel<ListenEvent>,
) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let helper = helper_path(&app).ok_or("Listening is not included in this build.")?;
    listen.cancel();
    // M98: the wake word gives the microphone to this session and waits.
    crate::wake::pause(&app);

    let mut child = Command::new(helper)
        .args(["listen", locale])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The listening helper could not start: {e}"))?;
    let stdout = child.stdout.take().ok_or("no helper output")?;
    let input = child.stdin.take().ok_or("no helper input")?;
    let id = child.id() as u64;
    *listen.session.lock().map_err(|e| e.to_string())? = Some(Session { id, child, input });
    // Again, now that this session is known: the previous one may have ended (and
    // switched "Hey Nexo" back on) while this one was starting.
    crate::wake::pause(&app);

    let session = Arc::clone(&listen.session);
    let app_end = app.clone();
    std::thread::spawn(move || {
        let mut ended = false;
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Some(event) = parse_event(&line) {
                ended |= event == ListenEvent::End;
                let _ = on_event.send(event);
            }
        }
        if !ended {
            let _ = on_event.send(ListenEvent::End);
        }
        let mut replaced = false;
        if let Ok(mut guard) = session.lock() {
            if guard.as_ref().is_some_and(|s| s.id == id) {
                if let Some(mut s) = guard.take() {
                    let _ = s.child.wait();
                }
            }
            replaced = guard.is_some();
        }
        // Someone is already listening again: "Hey Nexo" stays off until that ends.
        if !replaced {
            crate::wake::resume(&app_end);
        }
    });
    Ok(())
}

/// The user finished talking: the helper sends the final text, then ends.
#[tauri::command]
pub fn listen_stop(listen: State<'_, ListenState>) {
    listen.send("stop");
}

/// Discards what was heard and ends listening.
#[tauri::command]
pub fn listen_cancel(listen: State<'_, ListenState>) {
    listen.cancel();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_events() {
        assert_eq!(
            parse_event(r#"{"type":"partial","text":"remember that"}"#),
            Some(ListenEvent::Partial {
                text: "remember that".into()
            })
        );
        assert_eq!(
            parse_event(r#"{"type":"final","text":"Remember that I fly on Monday."}"#),
            Some(ListenEvent::Final {
                text: "Remember that I fly on Monday.".into()
            })
        );
        assert_eq!(
            parse_event(r#"{"type":"level","value":0.42}"#),
            Some(ListenEvent::Level { value: 0.42 })
        );
        assert_eq!(
            parse_event(r#"{"type":"error","message":"no","code":"notOnDevice"}"#),
            Some(ListenEvent::Error {
                message: "no".into(),
                code: Some("notOnDevice".into())
            })
        );
        assert_eq!(parse_event(r#"{"type":"end"}"#), Some(ListenEvent::End));
        assert_eq!(parse_event("garbage"), None);
        assert_eq!(parse_event(r#"{"type":"unknown"}"#), None);
    }

    #[test]
    fn events_reach_the_interface_in_the_same_shape() {
        let json = serde_json::to_string(&ListenEvent::Partial { text: "hi".into() }).unwrap();
        assert_eq!(json, r#"{"type":"partial","text":"hi"}"#);
    }

    #[test]
    fn parses_status() {
        let out = r#"{"type":"status","speech":"notDetermined","microphone":"authorized","locales":[{"id":"en_US","name":"English (United States)","onDevice":true},{"id":"ur_PK","name":"Urdu (Pakistan)","onDevice":false}],"preferred":["en-PK","ur-PK"]}"#;
        let s = parse_status(out).unwrap();
        assert!(s.available);
        assert_eq!(s.speech, "notDetermined");
        assert_eq!(s.locales.len(), 2);
        assert!(s.locales[0].on_device);
        assert!(!s.locales[1].on_device);
        assert_eq!(s.preferred, vec!["en-PK", "ur-PK"]);
        assert!(parse_status("").is_none());
    }

    #[test]
    fn locale_ids_are_checked() {
        assert!(valid_locale("en_US"));
        assert!(valid_locale("ur-PK"));
        assert!(!valid_locale(""));
        assert!(!valid_locale("en US"));
        assert!(!valid_locale("../../etc"));
        assert!(!valid_locale(&"a".repeat(40)));
    }
}
