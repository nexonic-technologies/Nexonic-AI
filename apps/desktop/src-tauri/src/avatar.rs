//! Custom avatars (Settings → Avatars): the user replaces Sharee's or Nexa's
//! idle video with their own clip.
//!
//! The clip is made outside the app (Google Flow, following the in-app guide).
//! The app keeps it in its own data folder, and the bundled helper
//! `nexonic-avatar` (services/avatar, Apple Vision) checks it, cuts the person
//! out on the Mac and packs it like the bundled clips. "Restore default"
//! deletes the user's clip. Nothing is uploaded anywhere.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeBody, Request, Response};
use tauri::{AppHandle, Manager};

/// Largest clip accepted (an 8-second 1080p clip is ~10–40 MB).
const MAX_BYTES: usize = 300 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FaceBox {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
}

/// A prepared custom clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarMeta {
    pub face: FaceBox,
    pub warnings: Vec<String>,
    pub seconds: f64,
    pub created_at: u64,
}

/// One character's own clips: `idle` loops, `chat` turns to the partner,
/// `talk` loops while they speak.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct AgentClips {
    pub idle: Option<AvatarMeta>,
    pub chat: Option<AvatarMeta>,
    pub talk: Option<AvatarMeta>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarStatus {
    /// The helper is in this build.
    pub available: bool,
    pub sharee: AgentClips,
    pub nexa: AgentClips,
}

/// "idle", "chat" or "talk"; anything else is refused.
pub fn clip_kind(kind: &str) -> Result<&'static str, String> {
    match kind.to_ascii_lowercase().as_str() {
        "idle" => Ok("idle"),
        "chat" => Ok("chat"),
        "talk" => Ok("talk"),
        _ => Err(format!("unknown clip: {kind}")),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AvatarEvent {
    Progress { value: f64 },
    Done { meta: AvatarMeta },
    Error { message: String },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum HelperLine {
    Progress {
        value: f64,
    },
    Done {
        face: FaceBox,
        seconds: f64,
        warnings: Vec<String>,
    },
    Error {
        message: String,
    },
}

/// Reads one helper line into an event (`created_at` stamps a finished clip).
pub fn parse_line(line: &str, created_at: u64) -> Option<AvatarEvent> {
    match serde_json::from_str::<HelperLine>(line.trim()).ok()? {
        HelperLine::Progress { value } => Some(AvatarEvent::Progress {
            value: value.clamp(0.0, 1.0),
        }),
        HelperLine::Done {
            face,
            seconds,
            warnings,
        } => {
            let sane = (0.0..=1.0).contains(&face.cx)
                && (0.0..=1.0).contains(&face.cy)
                && face.w > 0.02
                && face.w <= 1.0;
            Some(if sane {
                AvatarEvent::Done {
                    meta: AvatarMeta {
                        face,
                        warnings,
                        seconds,
                        created_at,
                    },
                }
            } else {
                AvatarEvent::Error {
                    message: "The face could not be measured in this clip.".into(),
                }
            })
        }
        HelperLine::Error { message } => Some(AvatarEvent::Error { message }),
    }
}

/// "sharee" or "nexa"; anything else is refused.
pub fn agent_dir_name(agent: &str) -> Result<&'static str, String> {
    match agent.to_ascii_lowercase().as_str() {
        "sharee" => Ok("sharee"),
        "nexa" => Ok("nexa"),
        _ => Err(format!("unknown agent: {agent}")),
    }
}

/// Accepted upload types, by file extension.
pub fn upload_ext(ext: &str) -> Result<&'static str, String> {
    match ext.to_ascii_lowercase().trim_start_matches('.') {
        "mp4" => Ok("mp4"),
        "mov" => Ok("mov"),
        "m4v" => Ok("m4v"),
        _ => Err("Use an MP4 or MOV video.".into()),
    }
}

fn root(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("avatars"))
}

fn dir(app: &AppHandle, agent: &str) -> Result<PathBuf, String> {
    Ok(root(app)?.join(agent_dir_name(agent)?))
}

fn helper_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEXONIC_AVATAR_HELPER") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let p = app
        .path()
        .resource_dir()
        .ok()?
        .join("helpers/nexonic-avatar");
    p.is_file().then_some(p)
}

fn read_meta(dir: &Path, kind: &str) -> Option<AvatarMeta> {
    if !dir.join(format!("{kind}.mp4")).is_file() {
        return None;
    }
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    // The first version kept the idle clip's details in meta.json.
    let json = read(&format!("{kind}.json")).or_else(|| {
        if kind == "idle" {
            read("meta.json")
        } else {
            None
        }
    })?;
    serde_json::from_str(&json).ok()
}

fn read_clips(dir: &Path) -> AgentClips {
    AgentClips {
        idle: read_meta(dir, "idle"),
        chat: read_meta(dir, "chat"),
        talk: read_meta(dir, "talk"),
    }
}

#[tauri::command]
pub fn avatar_status(app: AppHandle) -> Result<AvatarStatus, String> {
    Ok(AvatarStatus {
        available: cfg!(target_os = "macos") && helper_path(&app).is_some(),
        sharee: read_clips(&dir(&app, "sharee")?),
        nexa: read_clips(&dir(&app, "nexa")?),
    })
}

/// Receives the clip's bytes (raw body; headers `x-agent`, `x-ext`).
#[tauri::command]
pub fn avatar_upload(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let header = |k: &str| {
        request
            .headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    let d = dir(&app, &header("x-agent"))?;
    let ext = upload_ext(&header("x-ext"))?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the video's bytes".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("The video must be smaller than 300 MB.".into());
    }
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    for old in ["upload.mp4", "upload.mov", "upload.m4v"] {
        let _ = std::fs::remove_file(d.join(old));
    }
    std::fs::write(d.join(format!("upload.{ext}")), bytes).map_err(|e| e.to_string())
}

/// Checks, cuts out and packs the uploaded clip; progress streams to `on_event`.
/// The current clip is replaced only when the new one is ready.
#[tauri::command]
pub async fn avatar_prepare(
    app: AppHandle,
    agent: String,
    kind: String,
    on_event: Channel<AvatarEvent>,
) -> Result<AvatarMeta, String> {
    let d = dir(&app, &agent)?;
    let kind = clip_kind(&kind)?;
    let helper = helper_path(&app)
        .ok_or("Custom avatars are not included in this build (development build). Release builds ship them inside the app.")?;
    let upload = ["mp4", "mov", "m4v"]
        .iter()
        .map(|e| d.join(format!("upload.{e}")))
        .find(|p| p.is_file())
        .ok_or("Choose a video first.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let out = d.join(format!("{kind}.next.mp4"));
        let mut child = Command::new(helper)
            .arg("prepare")
            .arg(&upload)
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("The avatar helper could not start: {e}"))?;
        let stdout = child.stdout.take().ok_or("no helper output")?;
        let mut result: Result<AvatarMeta, String> =
            Err("The avatar helper stopped without an answer.".into());
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Some(event) = parse_line(&line, crate::now_secs()) {
                match &event {
                    AvatarEvent::Done { meta } => result = Ok(meta.clone()),
                    AvatarEvent::Error { message } => result = Err(message.clone()),
                    AvatarEvent::Progress { .. } => {}
                }
                let _ = on_event.send(event);
            }
        }
        let _ = child.wait();
        let _ = std::fs::remove_file(&upload);
        match result {
            Ok(meta) => {
                std::fs::rename(&out, d.join(format!("{kind}.mp4"))).map_err(|e| e.to_string())?;
                let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
                std::fs::write(d.join(format!("{kind}.json")), json).map_err(|e| e.to_string())?;
                if kind == "idle" {
                    let _ = std::fs::remove_file(d.join("meta.json"));
                }
                Ok(meta)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The prepared clip's bytes, for the interface to play.
#[tauri::command]
pub fn avatar_clip(app: AppHandle, agent: String, kind: String) -> Result<Response, String> {
    let p = dir(&app, &agent)?.join(format!("{}.mp4", clip_kind(&kind)?));
    std::fs::read(p)
        .map(Response::new)
        .map_err(|_| "no custom clip".into())
}

/// Removes one of the user's clips (`kind`), or all of them for this
/// character (no `kind`: back to the original videos).
#[tauri::command]
pub fn avatar_restore(app: AppHandle, agent: String, kind: Option<String>) -> Result<(), String> {
    let d = dir(&app, &agent)?;
    match kind.as_deref().filter(|k| !k.is_empty()) {
        Some(k) => {
            let k = clip_kind(k)?;
            for f in [format!("{k}.mp4"), format!("{k}.json")] {
                let _ = std::fs::remove_file(d.join(f));
            }
            if k == "idle" {
                let _ = std::fs::remove_file(d.join("meta.json"));
            }
        }
        None => {
            if d.exists() {
                std::fs::remove_dir_all(d).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_lines_become_events() {
        assert_eq!(
            parse_line(r#"{"type":"progress","value":0.5}"#, 1),
            Some(AvatarEvent::Progress { value: 0.5 })
        );
        assert_eq!(
            parse_line(r#"{"type":"progress","value":3}"#, 1),
            Some(AvatarEvent::Progress { value: 1.0 })
        );
        let done = parse_line(
            r#"{"type":"done","face":{"cx":0.51,"cy":0.31,"w":0.53},"frames":192,"seconds":8.0,"warnings":["loop"]}"#,
            7,
        );
        assert_eq!(
            done,
            Some(AvatarEvent::Done {
                meta: AvatarMeta {
                    face: FaceBox {
                        cx: 0.51,
                        cy: 0.31,
                        w: 0.53
                    },
                    warnings: vec!["loop".into()],
                    seconds: 8.0,
                    created_at: 7
                }
            })
        );
        assert_eq!(
            parse_line(r#"{"type":"error","message":"No face","code":"face"}"#, 1),
            Some(AvatarEvent::Error {
                message: "No face".into()
            })
        );
        assert_eq!(parse_line("noise", 1), None);
    }

    #[test]
    fn impossible_face_boxes_are_refused() {
        let e = parse_line(
            r#"{"type":"done","face":{"cx":2,"cy":0.3,"w":0.5},"frames":1,"seconds":8,"warnings":[]}"#,
            1,
        );
        assert!(matches!(e, Some(AvatarEvent::Error { .. })));
    }

    #[test]
    fn clips_are_read_per_kind_and_the_first_format_still_works() {
        let d = std::env::temp_dir().join(format!("nx-avatar-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let meta =
            r#"{"face":{"cx":0.5,"cy":0.3,"w":0.5},"warnings":[],"seconds":8.0,"createdAt":1}"#;
        // First format: idle.mp4 + meta.json.
        std::fs::write(d.join("idle.mp4"), b"x").unwrap();
        std::fs::write(d.join("meta.json"), meta).unwrap();
        // Per kind: talk.mp4 + talk.json; chat.json without its video does not count.
        std::fs::write(d.join("talk.mp4"), b"x").unwrap();
        std::fs::write(d.join("talk.json"), meta).unwrap();
        std::fs::write(d.join("chat.json"), meta).unwrap();
        let c = read_clips(&d);
        assert!(c.idle.is_some());
        assert!(c.talk.is_some());
        assert!(c.chat.is_none());
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(clip_kind("Talk"), Ok("talk"));
        assert!(clip_kind("../idle").is_err());
    }

    #[test]
    fn only_known_agents_and_video_types() {
        assert_eq!(agent_dir_name("Sharee"), Ok("sharee"));
        assert!(agent_dir_name("../x").is_err());
        assert_eq!(upload_ext("MOV"), Ok("mov"));
        assert!(upload_ext("exe").is_err());
    }
}
