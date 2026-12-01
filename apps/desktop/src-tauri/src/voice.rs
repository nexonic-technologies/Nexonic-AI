//! Lifelike human voices for Sharee and Nexa: on-device Supertonic 3 (cross-platform CPU ONNX)
//! plus optional ElevenLabs (Eleven v4 Turbo) or OpenAI text-to-speech.
//!
//! Only the reply's text is sent when a cloud engine is selected; with the
//! on-device engine, synthesis happens completely locally on Windows and macOS
//! with ~560 MB peak RAM and zero network calls once weights (~404 MB) are present.
//!
//! The interface plays the audio, so the waveform and the talking clip follow
//! the real sound.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager};

use crate::keychain;
use crate::supertonic::{self, LocalVoiceProgress, VoiceState};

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
pub struct LocalEngineStatus {
    pub available: bool,
    pub downloaded: bool,
    pub downloading: bool,
    pub estimated_bytes: u64,
    pub reason: Option<String>,
    pub voices: Vec<VoiceOption>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub local: LocalEngineStatus,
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

fn build_voice_status(app: &AppHandle) -> VoiceStatus {
    let key_status = |provider: &str, voices: Vec<VoiceOption>| {
        let ok = has_key(provider);
        EngineStatus {
            available: ok,
            reason: (!ok).then(|| "Add your API key to use these voices.".to_string()),
            voices,
        }
    };
    let downloaded = supertonic::find_ready_dir(app).is_some();
    let downloading = app
        .try_state::<VoiceState>()
        .is_some_and(|s| s.downloading.load(Ordering::SeqCst));
    let local_voices = supertonic::PRESET_VOICES
        .iter()
        .map(|(id, label)| VoiceOption {
            id: (*id).into(),
            label: (*label).into(),
        })
        .collect();
    VoiceStatus {
        local: LocalEngineStatus {
            available: downloaded,
            downloaded,
            downloading,
            estimated_bytes: supertonic::estimated_bytes(),
            reason: (!downloaded).then(|| {
                "Download the compact on-device voice pack (~404 MB) to speak offline.".into()
            }),
            voices: local_voices,
        },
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

#[tauri::command]
pub fn voice_status(app: AppHandle) -> VoiceStatus {
    build_voice_status(&app)
}

#[tauri::command]
pub async fn voice_setup_local(
    app: AppHandle,
    on_event: Channel<LocalVoiceProgress>,
) -> Result<VoiceStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<VoiceState>();
        supertonic::download_model(&app, &state, &on_event)?;
        Ok(build_voice_status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn voice_remove_local(app: AppHandle) -> Result<VoiceStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<VoiceState>();
        supertonic::remove_managed_model(&app, &state)?;
        Ok(build_voice_status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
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
    Ok(build_voice_status(&app))
}

#[tauri::command]
pub fn voice_clear_key(app: AppHandle, provider: String) -> Result<VoiceStatus, String> {
    if provider != ELEVENLABS {
        return Err(
            "Only the ElevenLabs key is managed here; the OpenAI key is in Intelligence.".into(),
        );
    }
    keychain::delete_provider_key(&provider)?;
    Ok(build_voice_status(&app))
}

/// One sentence, spoken: WAV (on-device) or MP3 (cloud) bytes from the chosen engine.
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
            "local" => {
                let state = app.state::<VoiceState>();
                supertonic::synthesize(&app, &state, &voice, &agent, &text, speed)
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
    fn voices_are_known() {
        assert!(OPENAI_VOICES.iter().any(|(id, _)| *id == "ash"));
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
