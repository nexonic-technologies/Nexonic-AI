//! Natural voices for Sharee and Nexa.
//!
//! - **On this Mac (default):** Kokoro-82M (Apache-2.0) run by the bundled
//!   helper `nexonic-voice` (services/voice, sherpa-onnx). The model stays
//!   loaded; each sentence comes back as WAV audio. Nothing leaves the Mac.
//! - **Your own key (optional):** ElevenLabs or OpenAI text-to-speech for the
//!   most human sound. Only the reply's text is sent to the provider the user
//!   chose; keys live in the macOS Keychain (OpenAI reuses the brain's key).
//!
//! The interface plays the audio, so the waveform and the talking clip follow
//! the real sound.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine as _;
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager};

use crate::keychain;

/// Kokoro speaker IDs (model metadata), with a label for the interface.
pub const KOKORO_VOICES: &[(i32, &str, &str)] = &[
    (16, "am_michael", "Michael · warm, calm (US)"),
    (14, "am_fenrir", "Fenrir · deep (US)"),
    (15, "am_liam", "Liam · friendly (US)"),
    (13, "am_eric", "Eric · clear (US)"),
    (17, "am_onyx", "Onyx · low (US)"),
    (18, "am_puck", "Puck · lively (US)"),
    (11, "am_adam", "Adam (US)"),
    (26, "bm_george", "George · British"),
    (27, "bm_lewis", "Lewis · British"),
    (24, "bm_daniel", "Daniel · British"),
    (25, "bm_fable", "Fable · British"),
    (3, "af_heart", "Heart · warm (US)"),
    (2, "af_bella", "Bella · bright (US)"),
    (6, "af_nicole", "Nicole · soft (US)"),
    (9, "af_sarah", "Sarah (US)"),
    (7, "af_nova", "Nova (US)"),
    (4, "af_jessica", "Jessica (US)"),
    (8, "af_river", "River (US)"),
    (5, "af_kore", "Kore (US)"),
    (10, "af_sky", "Sky (US)"),
    (0, "af_alloy", "Alloy (US)"),
    (1, "af_aoede", "Aoede (US)"),
    (21, "bf_emma", "Emma · British"),
    (22, "bf_isabella", "Isabella · British"),
    (20, "bf_alice", "Alice · British"),
    (23, "bf_lily", "Lily · British"),
    (31, "hf_alpha", "Alpha · Hindi"),
    (32, "hf_beta", "Beta · Hindi"),
    (33, "hm_omega", "Omega · Hindi"),
    (34, "hm_psi", "Psi · Hindi"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub voices: Vec<VoiceOption>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub kokoro: EngineStatus,
    pub elevenlabs: EngineStatus,
    pub openai: EngineStatus,
}

/// OpenAI's built-in voices for gpt-4o-mini-tts.
pub const OPENAI_VOICES: &[(&str, &str)] = &[
    ("ash", "Ash · man, warm"),
    ("onyx", "Onyx · man, deep"),
    ("echo", "Echo · man"),
    ("verse", "Verse · man, expressive"),
    ("ballad", "Ballad · man, soft"),
    ("nova", "Nova · woman, bright"),
    ("shimmer", "Shimmer · woman, gentle"),
    ("coral", "Coral · woman, warm"),
    ("sage", "Sage · woman, calm"),
    ("alloy", "Alloy · neutral"),
];

const ELEVENLABS: &str = "elevenlabs";
const OPENAI: &str = "openai";

// ---------- Kokoro (on this Mac) ----------

struct Kokoro {
    child: Child,
    input: ChildStdin,
    answers: mpsc::Receiver<serde_json::Value>,
    next: u64,
}

/// The running Kokoro helper; started on first use and kept.
#[derive(Default)]
pub struct VoiceState(Mutex<Option<Kokoro>>);

fn resource(app: &AppHandle, env: &str, rel: &str) -> Option<PathBuf> {
    if let Ok(p) = std::env::var(env) {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    let p = app.path().resource_dir().ok()?.join(rel);
    p.exists().then_some(p)
}

fn kokoro_paths(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    if !cfg!(target_os = "macos") {
        return Err("Natural voices on this Mac need macOS.".into());
    }
    let helper = resource(app, "NEXONIC_VOICE_HELPER", "helpers/nexonic-voice");
    let model = resource(app, "NEXONIC_VOICE_MODEL", "voice/kokoro");
    match (helper, model) {
        (Some(h), Some(m)) if m.join("model.int8.onnx").is_file() => Ok((h, m)),
        _ => Err("Natural voices are not included in this build (development build). Release builds ship them inside the app.".into()),
    }
}

fn start_kokoro(app: &AppHandle) -> Result<Kokoro, String> {
    let (helper, model) = kokoro_paths(app)?;
    let mut child = Command::new(helper)
        .arg(model)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The voice helper could not start: {e}"))?;
    let stdout = child.stdout.take().ok_or("no voice output")?;
    let input = child.stdin.take().ok_or("no voice input")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    // The model takes a moment to load.
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(v) if v["type"] == "ready" => Ok(Kokoro {
            child,
            input,
            answers: rx,
            next: 1,
        }),
        Ok(v) => Err(v["message"]
            .as_str()
            .unwrap_or("The voice helper did not start.")
            .to_string()),
        Err(_) => Err("The voice helper did not start in time.".into()),
    }
}

/// Reads a helper answer: the WAV bytes, or its error.
pub fn parse_audio(v: &serde_json::Value, id: u64) -> Option<Result<Vec<u8>, String>> {
    if v["id"].as_u64() != Some(id) {
        return None;
    }
    Some(match v["type"].as_str() {
        Some("audio") => base64::engine::general_purpose::STANDARD
            .decode(v["wav"].as_str().unwrap_or(""))
            .map_err(|e| e.to_string())
            .and_then(|b| {
                if b.starts_with(b"RIFF") {
                    Ok(b)
                } else {
                    Err("not WAV audio".into())
                }
            }),
        _ => Err(v["message"]
            .as_str()
            .unwrap_or("The voice could not speak this.")
            .to_string()),
    })
}

fn kokoro_say(
    app: &AppHandle,
    state: &VoiceState,
    text: &str,
    voice: i32,
    speed: f32,
) -> Result<Vec<u8>, String> {
    if !KOKORO_VOICES.iter().any(|(id, _, _)| *id == voice) {
        return Err(format!("unknown voice {voice}"));
    }
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    // Restart the helper if it stopped.
    let alive = guard
        .as_mut()
        .is_some_and(|k| matches!(k.child.try_wait(), Ok(None)));
    if !alive {
        *guard = Some(start_kokoro(app)?);
    }
    let k = guard.as_mut().ok_or("voice helper unavailable")?;
    let id = k.next;
    k.next += 1;
    let ask = serde_json::json!({ "id": id, "text": text, "voice": voice, "speed": speed });
    if writeln!(k.input, "{ask}").is_err() {
        *guard = None;
        return Err("The voice helper stopped; it restarts with the next sentence.".into());
    }
    loop {
        match k.answers.recv_timeout(Duration::from_secs(60)) {
            Ok(v) => {
                if let Some(result) = parse_audio(&v, id) {
                    return result;
                }
            }
            Err(_) => {
                let _ = k.child.kill();
                *guard = None;
                return Err("The voice took too long to answer.".into());
            }
        }
    }
}

// ---------- Cloud voices (own key) ----------

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

fn cloud_error(provider: &str, status: reqwest::StatusCode, body: &str) -> String {
    let why = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v["detail"]["message"]
                .as_str()
                .or(v["error"]["message"].as_str())
                .or(v["detail"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    format!("{provider} answered {status}: {why}")
}

/// ElevenLabs voice IDs are short letters and digits.
pub fn valid_elevenlabs_voice(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Eleven v4 Turbo: the most human real-time ElevenLabs model (~100 ms, 90+
/// languages including Urdu). Flash v2.5 is the fallback if an account cannot
/// use it yet.
const ELEVEN_MODELS: [&str; 2] = ["eleven_v4_turbo", "eleven_flash_v2_5"];

/// The request body for one sentence. Urdu script is named so the model never
/// guesses Arabic or Persian; English and Roman Urdu are left to auto-detect.
pub fn elevenlabs_body(model: &str, text: &str, speed: f32) -> serde_json::Value {
    let mut body = serde_json::json!({
        "text": text,
        "model_id": model,
        "voice_settings": {
            "stability": 0.4,
            "similarity_boost": 0.8,
            "style": 0.2,
            "use_speaker_boost": true,
            "speed": speed.clamp(0.8, 1.2),
        },
    });
    if text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) && model != "eleven_flash_v2_5"
    {
        body["language_code"] = "ur".into();
    }
    body
}

fn elevenlabs_say(key: &str, voice: &str, text: &str, speed: f32) -> Result<Vec<u8>, String> {
    if !valid_elevenlabs_voice(voice) {
        return Err("Choose an ElevenLabs voice in Voice.".into());
    }
    let mut last = String::new();
    for model in ELEVEN_MODELS {
        let resp = client()?
            .post(format!(
                "https://api.elevenlabs.io/v1/text-to-speech/{voice}?output_format=mp3_44100_128"
            ))
            .header("xi-api-key", key)
            .json(&elevenlabs_body(model, text, speed))
            .send()
            .map_err(|e| format!("ElevenLabs could not be reached: {e}"))?;
        let status = resp.status();
        let bytes = resp.bytes().map_err(|e| e.to_string())?;
        if status.is_success() {
            return Ok(bytes.to_vec());
        }
        last = cloud_error("ElevenLabs", status, &String::from_utf8_lossy(&bytes));
        // Only a model the account cannot use is worth a second try.
        let body = String::from_utf8_lossy(&bytes).to_lowercase();
        if !(status.as_u16() == 400 || status.as_u16() == 403 || status.as_u16() == 422)
            || !body.contains("model")
        {
            break;
        }
    }
    Err(last)
}

fn openai_say(key: &str, voice: &str, text: &str, style: &str) -> Result<Vec<u8>, String> {
    if !OPENAI_VOICES.iter().any(|(id, _)| *id == voice) {
        return Err("Choose an OpenAI voice in Voice.".into());
    }
    let resp = client()?
        .post("https://api.openai.com/v1/audio/speech")
        .bearer_auth(key)
        .json(&serde_json::json!({
            "model": "gpt-4o-mini-tts",
            "voice": voice,
            "input": text,
            "instructions": style,
            "response_format": "mp3",
        }))
        .send()
        .map_err(|e| format!("OpenAI could not be reached: {e}"))?;
    let status = resp.status();
    let bytes = resp.bytes().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(cloud_error(
            "OpenAI",
            status,
            &String::from_utf8_lossy(&bytes),
        ));
    }
    Ok(bytes.to_vec())
}

/// How each of them speaks (OpenAI follows spoken-style instructions).
pub fn style_for(agent: &str) -> &'static str {
    if agent.eq_ignore_ascii_case("nexa") {
        "Speak like a real person in a relaxed conversation: warm, natural and expressive, with gentle enthusiasm. Not like an announcer."
    } else {
        "Speak like a real person in a relaxed conversation: calm, natural and confident, friendly and clear. Not like an announcer."
    }
}

// ---------- Commands ----------

fn has_key(provider: &str) -> bool {
    keychain::load_provider_key(provider)
        .ok()
        .flatten()
        .is_some()
}

#[tauri::command]
pub fn voice_status(app: AppHandle) -> VoiceStatus {
    let kokoro = match kokoro_paths(&app) {
        Ok(_) => EngineStatus {
            available: true,
            reason: None,
            voices: kokoro_options(),
        },
        Err(e) => EngineStatus {
            available: false,
            reason: Some(e),
            voices: kokoro_options(),
        },
    };
    let key_status = |provider: &str, voices: Vec<VoiceOption>| {
        let ok = has_key(provider);
        EngineStatus {
            available: ok,
            reason: (!ok).then(|| "Add your API key to use these voices.".to_string()),
            voices,
        }
    };
    VoiceStatus {
        kokoro,
        elevenlabs: key_status(ELEVENLABS, Vec::new()),
        openai: key_status(
            OPENAI,
            OPENAI_VOICES
                .iter()
                .map(|(id, l)| VoiceOption {
                    id: (*id).into(),
                    label: (*l).into(),
                })
                .collect(),
        ),
    }
}

fn kokoro_options() -> Vec<VoiceOption> {
    KOKORO_VOICES
        .iter()
        .map(|(id, _, label)| VoiceOption {
            id: id.to_string(),
            label: (*label).into(),
        })
        .collect()
}

/// The voices in the user's ElevenLabs library (needs their key).
#[tauri::command]
pub async fn voice_elevenlabs_voices() -> Result<Vec<VoiceOption>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let key =
            keychain::load_provider_key(ELEVENLABS)?.ok_or("Add your ElevenLabs key first.")?;
        let resp = client()?
            .get("https://api.elevenlabs.io/v1/voices")
            .header("xi-api-key", key.as_str())
            .send()
            .map_err(|e| format!("ElevenLabs could not be reached: {e}"))?;
        let status = resp.status();
        let body = resp.text().map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(cloud_error("ElevenLabs", status, &body));
        }
        let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        Ok(v["voices"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|x| {
                        let id = x["voice_id"].as_str()?;
                        let name = x["name"].as_str().unwrap_or(id);
                        let gender = x["labels"]["gender"].as_str().unwrap_or("");
                        let accent = x["labels"]["accent"].as_str().unwrap_or("");
                        let extra = [gender, accent]
                            .iter()
                            .filter(|s| !s.is_empty())
                            .copied()
                            .collect::<Vec<_>>()
                            .join(", ");
                        Some(VoiceOption {
                            id: id.into(),
                            label: if extra.is_empty() {
                                name.into()
                            } else {
                                format!("{name} · {extra}")
                            },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Saves the ElevenLabs key in the Keychain (OpenAI uses the brain's key).
#[tauri::command]
pub fn voice_save_key(
    app: AppHandle,
    provider: String,
    key: String,
) -> Result<VoiceStatus, String> {
    if provider != ELEVENLABS && provider != OPENAI {
        return Err(format!("unknown voice provider: {provider}"));
    }
    let key = zeroize::Zeroizing::new(key.trim().to_string());
    if key.len() < 8 || key.contains(char::is_whitespace) {
        return Err("that does not look like an API key".into());
    }
    keychain::save_provider_key(&provider, &key)?;
    Ok(voice_status(app))
}

#[tauri::command]
pub fn voice_clear_key(app: AppHandle, provider: String) -> Result<VoiceStatus, String> {
    if provider != ELEVENLABS {
        return Err(
            "Only the ElevenLabs key is managed here; the OpenAI key is in Intelligence.".into(),
        );
    }
    keychain::delete_provider_key(&provider)?;
    Ok(voice_status(app))
}

/// One sentence, spoken: WAV (on this Mac) or MP3 (cloud) bytes.
#[tauri::command]
pub async fn voice_say(
    app: AppHandle,
    engine: String,
    voice: String,
    agent: String,
    text: String,
    speed: f32,
) -> Result<Response, String> {
    let text: String = text.chars().take(1_000).collect();
    if text.trim().is_empty() {
        return Err("nothing to say".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        match engine.as_str() {
            "kokoro" => {
                let state = app.state::<VoiceState>();
                let voice: i32 = voice.parse().map_err(|_| "unknown voice".to_string())?;
                kokoro_say(&app, &state, &text, voice, speed.clamp(0.7, 1.4))
            }
            "elevenlabs" => {
                let key = keychain::load_provider_key(ELEVENLABS)?
                    .ok_or("Add your ElevenLabs key in Voice.")?;
                elevenlabs_say(&key, &voice, &text, speed)
            }
            "openai" => {
                let key = keychain::load_provider_key(OPENAI)?
                    .ok_or("Add your OpenAI key in Voice or Intelligence.")?;
                openai_say(&key, &voice, &text, style_for(&agent))
            }
            other => Err(format!("unknown voice engine: {other}")),
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_audio_is_matched_by_id_and_checked() {
        let wav = base64::engine::general_purpose::STANDARD.encode(b"RIFF....WAVE");
        let ok = serde_json::json!({"id": 3, "type": "audio", "wav": wav, "seconds": 1.0});
        assert_eq!(parse_audio(&ok, 3).unwrap().unwrap()[..4], *b"RIFF");
        assert!(parse_audio(&ok, 4).is_none());
        let bad = serde_json::json!({"id": 3, "type": "audio", "wav": base64::engine::general_purpose::STANDARD.encode(b"nope")});
        assert!(parse_audio(&bad, 3).unwrap().is_err());
        let err = serde_json::json!({"id": 3, "type": "error", "message": "nothing to say"});
        assert_eq!(parse_audio(&err, 3).unwrap().unwrap_err(), "nothing to say");
    }

    #[test]
    fn voices_are_known() {
        assert!(KOKORO_VOICES
            .iter()
            .any(|(id, name, _)| *id == 16 && *name == "am_michael"));
        assert!(KOKORO_VOICES
            .iter()
            .any(|(id, name, _)| *id == 3 && *name == "af_heart"));
        assert!(KOKORO_VOICES.iter().all(|(id, _, _)| (0..54).contains(id)));
        assert!(valid_elevenlabs_voice("21m00Tcm4TlvDq8ikWAM"));
        assert!(!valid_elevenlabs_voice("../voices"));
        assert!(style_for("Nexa").contains("enthusiasm"));
        let ur = elevenlabs_body("eleven_v4_turbo", "آپ کیسے ہیں؟", 1.5);
        assert_eq!(ur["language_code"], "ur");
        assert_eq!(ur["voice_settings"]["speed"], 1.2f32 as f64);
        let roman = elevenlabs_body("eleven_v4_turbo", "Kaise hain aap?", 1.0);
        assert!(roman.get("language_code").is_none());
    }
}
