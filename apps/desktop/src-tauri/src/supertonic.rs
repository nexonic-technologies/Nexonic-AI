//! Cross-platform on-device human voice synthesis using Supertonic 3 (ONNX Runtime CPU).
//!
//! Runs identically on macOS (Apple Silicon & Intel), Windows (4 GB+ RAM laptops),
//! and Linux using pure CPU ONNX inference (~560 MB peak RSS, ~404 MB on disk).
//! Weights (`supertone-oss-archive/supertonic-3`, OpenRAIL-M) are downloaded on
//! demand into the app's data directory so the installer stays compact.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::AppHandle;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::collections::HashMap;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::fs::{self, File};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::io::{BufReader, Read, Write};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::path::Path;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::atomic::Ordering;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::Mutex;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use ort::environment::Environment;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use ort::session::builder::GraphOptimizationLevel;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use ort::session::Session;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use ort::value::Tensor;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use serde::Deserialize;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::Manager;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use unicode_normalization::UnicodeNormalization;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::speech_prep::prepare_for_supertonic;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HF_BASE: &str = "https://huggingface.co/supertone-oss-archive/supertonic-3/resolve/main";
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const DEFAULT_TOTAL_STEPS: usize = 12;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const SILENCE_BETWEEN_CHUNKS_SECS: f32 = 0.22;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const CONVERSATION_BASE_SPEED: f32 = 0.96;
const ESTIMATED_TOTAL_BYTES: u64 = 401_000_000;

/// Preset Supertonic 3 voices ordered with Sharee (`M4`) default first.
pub const PRESET_VOICES: &[(&str, &str)] = &[
    ("M4", "Default · young, calm & gentle (M4)"),
    ("M3", "Warm & poised (M3)"),
    ("M1", "Clear & balanced (M1)"),
    ("M5", "Relaxed & soft (M5)"),
    ("M2", "Steady baritone (M2)"),
    ("F1", "Soft & gentle (F1)"),
    ("F3", "Warm & graceful (F3)"),
    ("F4", "Bright & warm (F4)"),
    ("F2", "Light & calm (F2)"),
    ("F5", "Poised & gentle (F5)"),
];

#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
pub const DEFAULT_CORE_VOICE: &str = "M4";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const REQUIRED_MODEL_FILES: &[&str] = &[
    "onnx/tts.json",
    "onnx/unicode_indexer.json",
    "onnx/duration_predictor.onnx",
    "onnx/text_encoder.onnx",
    "onnx/vector_estimator.onnx",
    "onnx/vocoder.onnx",
    "voice_styles/M4.json",
    "voice_styles/F1.json",
    "voice_styles/M3.json",
    "voice_styles/F3.json",
    "voice_styles/M1.json",
    "voice_styles/M2.json",
    "voice_styles/M5.json",
    "voice_styles/F2.json",
    "voice_styles/F4.json",
    "voice_styles/F5.json",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalVoiceProgress {
    pub stage: String,
    pub file: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

pub struct VoiceState {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) engine: Mutex<Option<SupertonicEngine>>,
    pub(crate) downloading: Arc<AtomicBool>,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            engine: Mutex::new(None),
            downloading: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Deserialize)]
struct TtsConfig {
    ae: AeConfig,
    ttl: TtlConfig,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Deserialize)]
struct AeConfig {
    sample_rate: u32,
    base_chunk_size: usize,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Deserialize)]
struct TtlConfig {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Deserialize)]
struct StyleFile {
    style_ttl: StyleComponent,
    style_dp: StyleComponent,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Deserialize)]
struct StyleComponent {
    data: Vec<Vec<Vec<f32>>>,
    dims: Vec<usize>,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone)]
struct VoiceStyle {
    ttl_dims: [usize; 3],
    ttl: Vec<f32>,
    dp_dims: [usize; 3],
    dp: Vec<f32>,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct SupertonicEngine {
    model_dir: PathBuf,
    _env: Environment,
    cfg: TtsConfig,
    indexer: Vec<i64>,
    dp: Session,
    text_enc: Session,
    vector_est: Session,
    vocoder: Session,
    styles: HashMap<String, VoiceStyle>,
    rng_state: u64,
}

#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
pub fn default_voice_for(_agent: &str) -> &'static str {
    DEFAULT_CORE_VOICE
}

#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
pub fn is_valid_voice_id(id: &str) -> bool {
    PRESET_VOICES.iter().any(|(v, _)| *v == id)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn managed_model_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("voice").join("supertonic-3"))
        .map_err(|e| format!("failed to locate app data folder: {e}"))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn candidate_dirs(app: &AppHandle) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(p) = std::env::var("NEXONIC_VOICE_DIR") {
        if !p.trim().is_empty() {
            dirs.push(PathBuf::from(p));
        }
    }
    if let Ok(d) = managed_model_dir(app) {
        dirs.push(d);
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let h = PathBuf::from(home);
        dirs.push(h.join(".cache").join("supertonic3"));
    }
    dirs
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn is_dir_ready(dir: &Path) -> bool {
    REQUIRED_MODEL_FILES.iter().all(|rel| {
        fs::metadata(dir.join(rel))
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn find_ready_dir(app: &AppHandle) -> Option<PathBuf> {
    candidate_dirs(app).into_iter().find(|d| is_dir_ready(d))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn find_ready_dir(_app: &AppHandle) -> Option<PathBuf> {
    None
}

pub fn estimated_bytes() -> u64 {
    ESTIMATED_TOTAL_BYTES
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn download_model(
    _app: &AppHandle,
    _state: &VoiceState,
    _on_event: &Channel<LocalVoiceProgress>,
) -> Result<PathBuf, String> {
    Err(
        "Offline Supertonic ONNX voice runs on desktop; use Android system speech or an API key."
            .into(),
    )
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn remove_managed_model(_app: &AppHandle, _state: &VoiceState) -> Result<(), String> {
    Ok(())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn synthesize(
    _app: &AppHandle,
    _state: &VoiceState,
    _voice: &str,
    _agent: &str,
    _text: &str,
    _speed: f32,
) -> Result<Vec<u8>, String> {
    Err(
        "Offline Supertonic ONNX voice runs on desktop; use Android system speech or an API key."
            .into(),
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn download_model(
    app: &AppHandle,
    state: &VoiceState,
    on_event: &Channel<LocalVoiceProgress>,
) -> Result<PathBuf, String> {
    if let Some(ready) = find_ready_dir(app) {
        let _ = on_event.send(LocalVoiceProgress {
            stage: "ready".into(),
            file: String::new(),
            done_bytes: ESTIMATED_TOTAL_BYTES,
            total_bytes: ESTIMATED_TOTAL_BYTES,
        });
        return Ok(ready);
    }

    if state
        .downloading
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("Offline voice download is already in progress.".into());
    }

    let result = download_all_files(app, on_event);
    state.downloading.store(false, Ordering::SeqCst);
    result
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn download_all_files(
    app: &AppHandle,
    on_event: &Channel<LocalVoiceProgress>,
) -> Result<PathBuf, String> {
    let target = managed_model_dir(app)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("could not initialise downloader: {e}"))?;

    let mut done_bytes = 0u64;
    for rel in REQUIRED_MODEL_FILES {
        let dest = target.join(rel);
        if let Ok(meta) = fs::metadata(&dest) {
            if meta.is_file() && meta.len() > 0 {
                done_bytes += meta.len();
                continue;
            }
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("could not create voice folder: {e}"))?;
        }
        let url = format!("{HF_BASE}/{rel}");
        let mut resp = client
            .get(&url)
            .send()
            .map_err(|e| format!("download failed for {rel}: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("download failed for {rel}: HTTP {}", resp.status()));
        }

        let part = dest.with_extension("part");
        let mut file =
            File::create(&part).map_err(|e| format!("could not write {}: {e}", part.display()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut last_emit = done_bytes;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| format!("error reading {rel}: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("disk write error for {rel}: {e}"))?;
            done_bytes += n as u64;
            if done_bytes.saturating_sub(last_emit) >= 256 * 1024 {
                last_emit = done_bytes;
                let _ = on_event.send(LocalVoiceProgress {
                    stage: "downloading".into(),
                    file: (*rel).into(),
                    done_bytes,
                    total_bytes: ESTIMATED_TOTAL_BYTES.max(done_bytes),
                });
            }
        }
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&part, &dest).map_err(|e| format!("could not save {rel}: {e}"))?;
    }

    let _ = on_event.send(LocalVoiceProgress {
        stage: "verifying".into(),
        file: String::new(),
        done_bytes: done_bytes.max(ESTIMATED_TOTAL_BYTES),
        total_bytes: done_bytes.max(ESTIMATED_TOTAL_BYTES),
    });

    if !is_dir_ready(&target) {
        return Err("Downloaded voice files look incomplete; try again.".into());
    }

    Ok(target)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn remove_managed_model(app: &AppHandle, state: &VoiceState) -> Result<(), String> {
    if let Ok(mut guard) = state.engine.lock() {
        *guard = None;
    }
    let dir = managed_model_dir(app)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("could not remove voice model: {e}"))?;
    }
    Ok(())
}

/// Synthesizes one sentence cleanly on CPU via Supertonic 3 and returns 44.1 kHz WAV bytes.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn synthesize(
    app: &AppHandle,
    state: &VoiceState,
    voice: &str,
    agent: &str,
    text: &str,
    speed: f32,
) -> Result<Vec<u8>, String> {
    let chosen_voice = if is_valid_voice_id(voice) {
        voice
    } else {
        default_voice_for(agent)
    };

    let (prepared, lang) = prepare_for_supertonic(text);
    if prepared.is_empty() {
        return Err("nothing to say".into());
    }

    let model_dir = find_ready_dir(app).ok_or_else(|| {
        "Offline human voice isn't downloaded yet. Click Download in Voice Studio.".to_string()
    })?;

    let mut guard = state.engine.lock().map_err(|e| e.to_string())?;
    let reload = !guard.as_ref().is_some_and(|eng| eng.model_dir == model_dir);
    if reload {
        *guard = Some(SupertonicEngine::load(&model_dir)?);
    }
    let engine = guard.as_mut().ok_or("voice engine failed to initialise")?;

    let eff_speed = (speed.clamp(0.8, 1.2) * CONVERSATION_BASE_SPEED).clamp(0.75, 1.25);
    engine.synthesize_wav(
        &prepared,
        lang,
        chosen_voice,
        DEFAULT_TOTAL_STEPS,
        eff_speed,
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl SupertonicEngine {
    pub fn load(model_dir: &Path) -> Result<Self, String> {
        let onnx_dir = model_dir.join("onnx");
        let cfg: TtsConfig = read_json(&onnx_dir.join("tts.json"))?;
        let indexer: Vec<i64> = read_json(&onnx_dir.join("unicode_indexer.json"))?;

        let env = ort::init()
            .with_name("nexonic-voice")
            .build()
            .map_err(|e| format!("ONNX runtime init failed: {e}"))?;

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);

        let load_session = |file: &str| -> Result<Session, String> {
            let mut builder = Session::builder(&env)
                .map_err(|e| format!("session builder failed: {e}"))?
                .with_optimization_level(GraphOptimizationLevel::All)
                .map_err(|e| format!("session optimization setup failed: {e}"))?
                .with_inter_threads(1)
                .map_err(|e| format!("session inter-thread setup failed: {e}"))?
                .with_intra_threads(threads)
                .map_err(|e| format!("session thread setup failed: {e}"))?;
            builder
                .commit_from_file(onnx_dir.join(file))
                .map_err(|e| format!("failed to load {file}: {e}"))
        };

        let dp = load_session("duration_predictor.onnx")?;
        let text_enc = load_session("text_encoder.onnx")?;
        let vector_est = load_session("vector_estimator.onnx")?;
        let vocoder = load_session("vocoder.onnx")?;

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64 ^ 0x9E37_79B9_7F4A_7C15)
            .unwrap_or(0x517C_C1B7_2722_0A95);

        Ok(Self {
            model_dir: model_dir.to_path_buf(),
            _env: env,
            cfg,
            indexer,
            dp,
            text_enc,
            vector_est,
            vocoder,
            styles: HashMap::new(),
            rng_state: if seed == 0 { 1 } else { seed },
        })
    }

    pub fn synthesize_wav(
        &mut self,
        text: &str,
        lang: &str,
        voice: &str,
        steps: usize,
        speed: f32,
    ) -> Result<Vec<u8>, String> {
        let style = self.voice_style(voice)?.clone();
        let chunks = chunk_text(text, 280);
        let silence_samples =
            (SILENCE_BETWEEN_CHUNKS_SECS * self.cfg.ae.sample_rate as f32) as usize;
        let mut full_pcm = Vec::new();

        for (idx, chunk) in chunks.iter().enumerate() {
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (wav, dur_sec) = self.infer_one(trimmed, lang, &style, steps, speed)?;
            let expected =
                ((dur_sec * self.cfg.ae.sample_rate as f32).round() as usize).min(wav.len());
            if idx > 0 && !full_pcm.is_empty() {
                full_pcm.resize(full_pcm.len() + silence_samples, 0.0);
            }
            full_pcm.extend_from_slice(&wav[..expected]);
        }

        if full_pcm.is_empty() {
            return Err("synthesized audio was empty".into());
        }
        apply_soft_edges(&mut full_pcm, self.cfg.ae.sample_rate);
        Ok(encode_wav(&full_pcm, self.cfg.ae.sample_rate))
    }

    fn voice_style(&mut self, voice: &str) -> Result<&VoiceStyle, String> {
        if !self.styles.contains_key(voice) {
            let path = self
                .model_dir
                .join("voice_styles")
                .join(format!("{voice}.json"));
            let raw: StyleFile = read_json(&path)?;
            let parsed = VoiceStyle::from_file(raw)?;
            self.styles.insert(voice.to_string(), parsed);
        }
        self.styles
            .get(voice)
            .ok_or_else(|| format!("missing voice style: {voice}"))
    }

    fn infer_one(
        &mut self,
        text: &str,
        lang: &str,
        style: &VoiceStyle,
        steps: usize,
        speed: f32,
    ) -> Result<(Vec<f32>, f32), String> {
        let ids = encode_text_ids(text, lang, &self.indexer);
        if ids.is_empty() {
            return Err("text contained no speakable characters".into());
        }
        let len = ids.len();
        let mask_vec = vec![1.0_f32; len];

        let text_ids_t = Tensor::from_array(([1usize, len], ids)).map_err(|e| e.to_string())?;
        let text_mask_t =
            Tensor::from_array(([1usize, 1usize, len], mask_vec)).map_err(|e| e.to_string())?;
        let style_dp_t =
            Tensor::from_array((style.dp_dims, style.dp.clone())).map_err(|e| e.to_string())?;
        let style_ttl_t =
            Tensor::from_array((style.ttl_dims, style.ttl.clone())).map_err(|e| e.to_string())?;

        // 1) Duration predictor
        let duration = {
            let dp_out = self
                .dp
                .run(ort::inputs![
                    "text_ids" => &text_ids_t,
                    "style_dp" => &style_dp_t,
                    "text_mask" => &text_mask_t,
                ])
                .map_err(|e| format!("duration predictor failed: {e}"))?;
            let (_, dur_slice) = dp_out["duration"]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("duration output error: {e}"))?;
            (dur_slice.first().copied().unwrap_or(1.0) / speed).clamp(0.15, 60.0)
        };

        // 2) Text encoder
        let (emb_dims, emb_vec) = {
            let enc_out = self
                .text_enc
                .run(ort::inputs![
                    "text_ids" => &text_ids_t,
                    "style_ttl" => &style_ttl_t,
                    "text_mask" => &text_mask_t,
                ])
                .map_err(|e| format!("text encoder failed: {e}"))?;
            let (emb_shape, emb_data) = enc_out["text_emb"]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("text embedding error: {e}"))?;
            (
                [
                    emb_shape[0] as usize,
                    emb_shape[1] as usize,
                    emb_shape[2] as usize,
                ],
                emb_data.to_vec(),
            )
        };
        let text_emb_t = Tensor::from_array((emb_dims, emb_vec)).map_err(|e| e.to_string())?;

        // 3) Noisy latent + flow matching steps
        let chunk_size = self.cfg.ae.base_chunk_size * self.cfg.ttl.chunk_compress_factor;
        let wav_len = (duration * self.cfg.ae.sample_rate as f32).ceil() as usize;
        let latent_len = wav_len.div_ceil(chunk_size).max(1);
        let latent_dim = self.cfg.ttl.latent_dim * self.cfg.ttl.chunk_compress_factor;
        let mut xt = self.sample_gaussian(latent_dim * latent_len);
        let xt_dims = [1usize, latent_dim, latent_len];
        let latent_mask_t =
            Tensor::from_array(([1usize, 1usize, latent_len], vec![1.0_f32; latent_len]))
                .map_err(|e| e.to_string())?;
        let total_step_t =
            Tensor::from_array(([1usize], vec![steps as f32])).map_err(|e| e.to_string())?;

        for step in 0..steps {
            let xt_t = Tensor::from_array((xt_dims, xt)).map_err(|e| e.to_string())?;
            let step_t =
                Tensor::from_array(([1usize], vec![step as f32])).map_err(|e| e.to_string())?;
            let est_out = self
                .vector_est
                .run(ort::inputs![
                    "noisy_latent" => &xt_t,
                    "text_emb" => &text_emb_t,
                    "style_ttl" => &style_ttl_t,
                    "latent_mask" => &latent_mask_t,
                    "text_mask" => &text_mask_t,
                    "current_step" => &step_t,
                    "total_step" => &total_step_t,
                ])
                .map_err(|e| format!("flow step {step} failed: {e}"))?;
            let (_, denoised) = est_out["denoised_latent"]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("denoised output error: {e}"))?;
            xt = denoised.to_vec();
        }

        // 4) Vocoder waveform decode
        let final_t = Tensor::from_array((xt_dims, xt)).map_err(|e| e.to_string())?;
        let voc_out = self
            .vocoder
            .run(ort::inputs!["latent" => &final_t])
            .map_err(|e| format!("vocoder failed: {e}"))?;
        let (_, wav_slice) = voc_out["wav_tts"]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("vocoder output error: {e}"))?;

        Ok((wav_slice.to_vec(), duration))
    }

    fn next_uniform(&mut self) -> f32 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        // Strictly (0, 1] so ln() never sees 0.
        ((z >> 40) as f32 + 1.0) / ((1u64 << 24) as f32 + 1.0)
    }

    fn sample_gaussian(&mut self, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        let two_pi = std::f32::consts::TAU;
        while out.len() < n {
            let u1 = self.next_uniform().max(1e-7);
            let u2 = self.next_uniform();
            let mag = (-2.0 * u1.ln()).sqrt();
            out.push(mag * (two_pi * u2).cos());
            if out.len() < n {
                out.push(mag * (two_pi * u2).sin());
            }
        }
        out
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl VoiceStyle {
    fn from_file(raw: StyleFile) -> Result<Self, String> {
        if raw.style_ttl.dims.len() < 3 || raw.style_dp.dims.len() < 3 {
            return Err("invalid voice style dimensions".into());
        }
        let ttl_dims = [1usize, raw.style_ttl.dims[1], raw.style_ttl.dims[2]];
        let dp_dims = [1usize, raw.style_dp.dims[1], raw.style_dp.dims[2]];
        let ttl: Vec<f32> = raw
            .style_ttl
            .data
            .into_iter()
            .take(1)
            .flat_map(|m| m.into_iter().flat_map(|row| row.into_iter()))
            .collect();
        let dp: Vec<f32> = raw
            .style_dp
            .data
            .into_iter()
            .take(1)
            .flat_map(|m| m.into_iter().flat_map(|row| row.into_iter()))
            .collect();
        if ttl.len() != ttl_dims[1] * ttl_dims[2] || dp.len() != dp_dims[1] * dp_dims[2] {
            return Err("voice style vector length mismatch".into());
        }
        Ok(Self {
            ttl_dims,
            ttl,
            dp_dims,
            dp,
        })
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let file = File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .map_err(|e| format!("could not parse {}: {e}", path.display()))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn encode_text_ids(text: &str, lang: &str, indexer: &[i64]) -> Vec<i64> {
    let normalized: String = text.nfkd().collect();
    let wrapped = format!("<{lang}>{}</{lang}>", normalized.trim());
    wrapped
        .chars()
        .filter_map(|c| {
            let code = c as usize;
            indexer.get(code).copied().filter(|&id| id >= 0)
        })
        .collect()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn chunk_text(text: &str, max_len: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_len {
        return vec![trimmed.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    for word in trimmed.split_whitespace() {
        let next_len = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };
        if next_len > max_len && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn apply_soft_edges(samples: &mut [f32], sample_rate: u32) {
    let fade_in = ((sample_rate as usize) * 5 / 1000).min(samples.len() / 4);
    let fade_out = ((sample_rate as usize) * 15 / 1000).min(samples.len() / 4);
    for (i, s) in samples.iter_mut().take(fade_in).enumerate() {
        *s *= i as f32 / fade_in as f32;
    }
    let total = samples.len();
    for i in 0..fade_out {
        samples[total - 1 - i] *= i as f32 / fade_out as f32;
    }
}

#[cfg(any(test, not(any(target_os = "android", target_os = "ios"))))]
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let clamped = (s * 0.96).clamp(-0.99, 0.99);
        let q = (clamped * i16::MAX as f32).round() as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_voice_validation_match_young_gentle_presets() {
        assert_eq!(default_voice_for("Sharee"), "M4");
        assert!(is_valid_voice_id("M4"));
        assert!(is_valid_voice_id("F1"));
        assert!(!is_valid_voice_id("robot"));
    }

    #[test]
    fn wav_header_and_payload_size_are_exact() {
        let wav = encode_wav(&[0.0, 0.5, -0.5], 44_100);
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn local_synthesis_smoke_test_if_cached() {
        let home = match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h),
            None => return,
        };
        let cache = home.join(".cache").join("supertonic3");
        if !is_dir_ready(&cache) {
            return;
        }
        let mut eng = SupertonicEngine::load(&cache).expect("load local supertonic3");
        let (en_txt, en_lang) = prepare_for_supertonic("Hey there, take your time.");
        let wav = eng
            .synthesize_wav(&en_txt, en_lang, "M4", DEFAULT_TOTAL_STEPS, 0.96)
            .expect("synthesize english");
        assert!(wav.len() > 20_000);
        assert_eq!(&wav[0..4], b"RIFF");

        let (ur_txt, ur_lang) = prepare_for_supertonic("جی بالکل، آپ بے فکر رہیں۔");
        let wav_ur = eng
            .synthesize_wav(&ur_txt, ur_lang, "F1", DEFAULT_TOTAL_STEPS, 0.96)
            .expect("synthesize urdu");
        assert!(wav_ur.len() > 20_000);
        assert_eq!(&wav_ur[0..4], b"RIFF");
    }
}
