//! M39: Local fine-tuning & LoRA adapter integration.
//!
//! Keeps personalization strictly on the user's Mac:
//! 1. Curates training pairs from user-approved Styles, Learned facts, enabled
//!    Skills, enabled Mutual lessons, and non-confidential memories (records with
//!    `never_share_with` are strictly excluded and counted as skipped).
//! 2. Exports `dataset.txt` (ChatML) and `dataset.jsonl` inside app data.
//! 3. Detects local `llama-finetune` support to train an adapted `.gguf` on Mac,
//!    or lets the user attach a locally trained `.gguf` LoRA adapter inside home
//!    and toggle it directly into `crates/model-router/src/local.rs`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use nexonic_memory_engine::persist::PersistentMemory;
use nexonic_memory_engine::{Domain, Kind, Reader};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::custom::{style_note, PERSONALITY_KEY};
use crate::learn::{load_kv, store_kv, Learned, LEARNED_KEY};
use crate::mutual::{MutualLesson, MUTUAL_ACTIVE_KEY};
use crate::skills::{Skill, SKILLS_ACTIVE_KEY};
use crate::AppState;

const META_KEY: &str = "finetune.meta";
const MIN_SAMPLES: usize = 4;

static TRAINING_BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FineTuneMeta {
    pub adapter_enabled: bool,
    pub custom_model_path: Option<String>,
    pub lora_path: Option<String>,
    pub last_trained_at: Option<u64>,
    pub last_error: Option<String>,
    pub last_log_tail: Option<String>,
    pub run_state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetBreakdown {
    pub styles: usize,
    pub facts: usize,
    pub skills: usize,
    pub mutual: usize,
    pub memories: usize,
    pub total: usize,
    pub skipped_confidential: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingExample {
    pub source: String,
    pub system: String,
    pub user: String,
    pub assistant: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FineTuneStatus {
    pub base_model_installed: bool,
    pub base_model_path: Option<String>,
    pub trainer_available: bool,
    pub trainer_path: Option<String>,
    pub trainer_note: String,
    pub dataset_ready: bool,
    pub dataset_path: Option<String>,
    pub dataset_jsonl_path: Option<String>,
    pub breakdown: DatasetBreakdown,
    pub preview: Vec<TrainingExample>,
    pub adapter_exists: bool,
    pub active_model_label: Option<String>,
    pub adapter_size_bytes: u64,
    pub adapter_enabled: bool,
    pub run_state: String,
    pub last_trained_at: Option<u64>,
    pub last_error: Option<String>,
    pub last_log_tail: Option<String>,
}

/// Optional tuned model or LoRA adapter loaded by `brain::local_reply`.
pub struct ModelOverride {
    pub tuned_model: Option<PathBuf>,
    pub lora_adapter: Option<PathBuf>,
}

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn finetune_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Could not locate app data directory: {e}"))?
        .join("finetune");
    Ok(dir)
}

fn load_meta(mem: &PersistentMemory) -> FineTuneMeta {
    let mut m: FineTuneMeta = load_kv(mem, META_KEY);
    if m.run_state.is_empty() {
        m.run_state = "idle".into();
    }
    m
}

fn store_meta(mem: &mut PersistentMemory, meta: &FineTuneMeta) -> Result<(), String> {
    store_kv(mem, META_KEY, meta)
}

/// Locates `llama-finetune` if installed on this Mac (Homebrew or PATH).
pub fn detect_trainer() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("/opt/homebrew/bin/llama-finetune"),
        PathBuf::from("/usr/local/bin/llama-finetune"),
    ];
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join("llama-finetune");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Curates non-confidential training examples from user-approved vault items.
pub fn curate_examples(mem: &PersistentMemory) -> (Vec<TrainingExample>, DatasetBreakdown) {
    let mut examples = Vec::new();
    let mut bd = DatasetBreakdown::default();

    // 1. Personality Studio settings per agent.
    if let Some(raw_style) = mem.get_value(PERSONALITY_KEY).ok().flatten() {
        for agent in ["Sharee", "Nexa"] {
            if let Some(note) = style_note(&raw_style, agent) {
                bd.styles += 1;
                examples.push(TrainingExample {
                    source: "personality".into(),
                    system: format!(
                        "You are {agent}, adapting cleanly to the user's preferred communication style."
                    ),
                    user: format!("How should you respond to me right now, {agent}?"),
                    assistant: clean_text(&note),
                });
            }
        }
    }

    // 2. Approved learned facts (M35/M36).
    let learned: Vec<Learned> = load_kv(mem, LEARNED_KEY);
    for item in learned.iter().rev().take(15) {
        let fact = clean_text(&item.text);
        if fact.is_empty() {
            continue;
        }
        bd.facts += 1;
        examples.push(TrainingExample {
            source: "learned".into(),
            system: "You remember approved personal preferences and habits on this Mac.".into(),
            user: "What should you keep in mind about how I like to work?".into(),
            assistant: fact,
        });
    }

    // 3. Enabled acquired skills (M37).
    let skills: Vec<Skill> = load_kv(mem, SKILLS_ACTIVE_KEY);
    for skill in skills.iter().rev().filter(|s| s.enabled).take(12) {
        let triggers = if skill.triggers.is_empty() {
            "general questions".to_string()
        } else {
            skill.triggers.join(", ")
        };
        bd.skills += 1;
        examples.push(TrainingExample {
            source: "skill".into(),
            system: format!(
                "Apply user-approved skill \"{}\" ({}) when helping.",
                skill.name, skill.agent
            ),
            user: format!("Help me using {} for {triggers}.", skill.name),
            assistant: clean_text(&skill.steps),
        });
    }

    // 4. Enabled mutual lessons between Sharee and Nexa (M38).
    let mutual: Vec<MutualLesson> = load_kv(mem, MUTUAL_ACTIVE_KEY);
    for m in mutual.iter().rev().filter(|l| l.enabled).take(8) {
        bd.mutual += 1;
        examples.push(TrainingExample {
            source: "mutual".into(),
            system: format!(
                "Carry forward this strength learned between Sharee and Nexa (target: {}).",
                m.to_agent
            ),
            user: "Coordinate Sharee and Nexa's strengths in your reply.".into(),
            assistant: clean_text(&m.insight),
        });
    }

    // 5. Shared / reflective non-confidential memories only.
    for mem_item in mem.recent(Reader::User, 120) {
        if !mem_item.never_share_with.is_empty() {
            bd.skipped_confidential += 1;
            continue;
        }
        let eligible = mem_item.domain == Domain::Collective || mem_item.kind == Kind::Reflective;
        if !eligible {
            continue;
        }
        let txt = clean_text(&mem_item.text);
        if txt.len() < 12 {
            continue;
        }
        bd.memories += 1;
        examples.push(TrainingExample {
            source: "memory".into(),
            system: "Recall shared non-confidential memory notes naturally.".into(),
            user: "Use my relevant background context without reciting it verbatim.".into(),
            assistant: txt,
        });
        if bd.memories >= 20 {
            break;
        }
    }

    bd.total = examples.len();
    (examples, bd)
}

/// Formats examples in ChatML text ready for `llama-finetune -f dataset.txt`.
pub fn format_chatml_dataset(examples: &[TrainingExample]) -> String {
    examples
        .iter()
        .map(|ex| {
            format!(
                "<|im_start|>system\n{}<|im_end|>\n<|im_start|>user\n{}<|im_end|>\n<|im_start|>assistant\n{}<|im_end|>",
                ex.system, ex.user, ex.assistant
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[derive(Serialize)]
struct JsonlMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct JsonlRow<'a> {
    messages: [JsonlMessage<'a>; 3],
}

/// Formats examples in standard JSONL (`{"messages":[...]}`) for external MLX/GGUF tools.
pub fn format_jsonl_dataset(examples: &[TrainingExample]) -> Result<String, String> {
    let mut lines = Vec::with_capacity(examples.len());
    for ex in examples {
        let row = JsonlRow {
            messages: [
                JsonlMessage {
                    role: "system",
                    content: &ex.system,
                },
                JsonlMessage {
                    role: "user",
                    content: &ex.user,
                },
                JsonlMessage {
                    role: "assistant",
                    content: &ex.assistant,
                },
            ],
        };
        lines.push(serde_json::to_string(&row).map_err(|e| e.to_string())?);
    }
    Ok(lines.join("\n"))
}

/// Validates and attaches a user-supplied `.gguf` LoRA adapter inside the home directory.
pub fn validate_adapter_path(raw: &str, home: &Path) -> Result<PathBuf, String> {
    let p = crate::computer::home_path(raw, home, Some(false))?;
    let is_gguf = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
    if !is_gguf {
        return Err("LoRA adapter must be a .gguf file.".into());
    }
    Ok(p)
}

/// Active fine-tuned GGUF or LoRA adapter resolved during local model startup.
pub fn active_override(app: &AppHandle) -> ModelOverride {
    let state = app.state::<AppState>();
    let meta = state
        .memory
        .lock()
        .ok()
        .map(|m| load_meta(&m))
        .unwrap_or_default();
    if !meta.adapter_enabled {
        return ModelOverride {
            tuned_model: None,
            lora_adapter: None,
        };
    }
    let tuned = meta
        .custom_model_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let lora = meta
        .lora_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    ModelOverride {
        tuned_model: tuned,
        lora_adapter: lora,
    }
}

fn status_from(app: &AppHandle, state: &AppState) -> FineTuneStatus {
    let base = crate::brain::find_model(app);
    let trainer = detect_trainer();
    let dir = finetune_dir(app).ok();
    let txt_path = dir.as_ref().map(|d| d.join("dataset.txt"));
    let jsonl_path = dir.as_ref().map(|d| d.join("dataset.jsonl"));
    let dataset_ready = txt_path.as_ref().is_some_and(|p| p.is_file());

    let (meta, examples, breakdown) = state
        .memory
        .lock()
        .map(|m| {
            let meta = load_meta(&m);
            let (ex, bd) = curate_examples(&m);
            (meta, ex, bd)
        })
        .unwrap_or_default();

    let adapter_or_tuned = meta
        .lora_path
        .as_deref()
        .or(meta.custom_model_path.as_deref())
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let adapter_size_bytes = adapter_or_tuned
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0, |m| m.len());

    let trainer_note = if trainer.is_some() {
        if base.is_some() {
            "Local llama-finetune detected. Curate at least 4 training examples from your vault to write a private dataset or tune a GGUF on this Mac."
                .into()
        } else {
            "Local llama-finetune detected, but no bundled Qwen3.5 GGUF base model is present in this build."
                .into()
        }
    } else {
        "No llama-finetune binary found on PATH. You can still export curated JSONL/ChatML datasets or attach an external GGUF LoRA adapter."
            .into()
    };

    let active_model_label = adapter_or_tuned.as_ref().and_then(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_string())
    });

    FineTuneStatus {
        base_model_installed: base.is_some(),
        base_model_path: base.map(|p| p.to_string_lossy().into_owned()),
        trainer_available: trainer.is_some(),
        trainer_path: trainer.map(|p| p.to_string_lossy().into_owned()),
        trainer_note,
        dataset_ready,
        dataset_path: txt_path
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned()),
        dataset_jsonl_path: jsonl_path
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned()),
        breakdown,
        preview: examples.into_iter().take(3).collect(),
        adapter_exists: adapter_or_tuned.is_some(),
        active_model_label,
        adapter_size_bytes,
        adapter_enabled: meta.adapter_enabled && adapter_or_tuned.is_some(),
        run_state: if TRAINING_BUSY.load(Ordering::Relaxed) {
            "running".into()
        } else {
            meta.run_state
        },
        last_trained_at: meta.last_trained_at,
        last_error: meta.last_error,
        last_log_tail: meta.last_log_tail,
    }
}

#[tauri::command]
/// Returns honest local fine-tuning readiness, dataset counts, and adapter state.
pub fn finetune_status(app: AppHandle, state: State<'_, AppState>) -> FineTuneStatus {
    status_from(&app, &state)
}

#[tauri::command]
/// Curates and writes private `dataset.txt` and `dataset.jsonl` inside app data.
pub fn finetune_build_dataset(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<FineTuneStatus, String> {
    let examples = {
        let m = state.memory.lock().map_err(|e| e.to_string())?;
        curate_examples(&m).0
    };
    if examples.len() < MIN_SAMPLES {
        return Err(format!(
            "Need at least {MIN_SAMPLES} approved facts, skills, styles, or memories before preparing a dataset (currently {}).",
            examples.len()
        ));
    }
    let dir = finetune_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let chatml = format_chatml_dataset(&examples);
    let jsonl = format_jsonl_dataset(&examples)?;
    crate::hardening::write_private_file(&dir.join("dataset.txt"), chatml.as_bytes())?;
    crate::hardening::write_private_file(&dir.join("dataset.jsonl"), jsonl.as_bytes())?;
    let _ = app.emit("finetune-changed", ());
    Ok(status_from(&app, &state))
}

#[tauri::command]
/// Starts local fine-tuning using `llama-finetune` on a background thread.
pub fn finetune_run(app: AppHandle, state: State<'_, AppState>) -> Result<FineTuneStatus, String> {
    if TRAINING_BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
        .is_err()
    {
        return Err("A local fine-tuning run is already in progress.".into());
    }
    let trainer = match detect_trainer() {
        Some(t) => t,
        None => {
            TRAINING_BUSY.store(false, Ordering::Relaxed);
            return Err("No local llama-finetune binary found on PATH.".into());
        }
    };
    let base_model = match crate::brain::find_model(&app) {
        Some(m) => m,
        None => {
            TRAINING_BUSY.store(false, Ordering::Relaxed);
            return Err("No base GGUF model installed in this build.".into());
        }
    };
    let dir = match finetune_dir(&app) {
        Ok(d) => d,
        Err(e) => {
            TRAINING_BUSY.store(false, Ordering::Relaxed);
            return Err(e);
        }
    };
    let ds = dir.join("dataset.txt");
    if !ds.is_file() {
        TRAINING_BUSY.store(false, Ordering::Relaxed);
        return Err("Prepare the training dataset first before running fine-tuning.".into());
    }
    let out_model = dir.join("nexonic-tuned.gguf");
    {
        let mut m = state.memory.lock().map_err(|e| {
            TRAINING_BUSY.store(false, Ordering::Relaxed);
            e.to_string()
        })?;
        let mut meta = load_meta(&m);
        meta.run_state = "running".into();
        meta.last_error = None;
        store_meta(&mut m, &meta).inspect_err(|_| {
            TRAINING_BUSY.store(false, Ordering::Relaxed);
        })?;
    }
    let _ = app.emit("finetune-changed", ());
    let status_now = status_from(&app, &state);

    std::thread::spawn(move || {
        let output = Command::new(&trainer)
            .arg("-m")
            .arg(&base_model)
            .arg("-f")
            .arg(&ds)
            .arg("-o")
            .arg(&out_model)
            .arg("-c")
            .arg("1024")
            .arg("--epochs")
            .arg("2")
            .arg("-opt")
            .arg("adamw")
            .arg("--val-split")
            .arg("0.1")
            .output();

        let st = app.state::<AppState>();
        let brain = app.state::<crate::brain::BrainState>();
        let now = crate::now_secs();
        {
            if let Ok(mut m) = st.memory.lock() {
                let mut meta = load_meta(&m);
                match output {
                    Ok(out) => {
                        let combined = format!(
                            "{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        );
                        let tail: Vec<&str> = combined.lines().rev().take(8).collect();
                        let tail_str = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
                        meta.last_log_tail = (!tail_str.trim().is_empty()).then_some(tail_str);
                        if out.status.success() && out_model.is_file() {
                            meta.run_state = "succeeded".into();
                            meta.custom_model_path = Some(out_model.to_string_lossy().into_owned());
                            meta.adapter_enabled = true;
                            meta.last_trained_at = Some(now);
                            meta.last_error = None;
                            crate::brain::reload_local(&brain);
                        } else {
                            meta.run_state = "failed".into();
                            let err_line = combined
                                .lines()
                                .rev()
                                .find(|l| !l.trim().is_empty())
                                .unwrap_or("llama-finetune exited with an error")
                                .to_string();
                            meta.last_error = Some(err_line);
                        }
                    }
                    Err(e) => {
                        meta.run_state = "failed".into();
                        meta.last_error = Some(format!("Failed to launch trainer: {e}"));
                    }
                }
                let _ = store_meta(&mut m, &meta);
            }
        }
        TRAINING_BUSY.store(false, Ordering::Relaxed);
        let _ = app.emit("finetune-changed", ());
    });

    Ok(status_now)
}

#[tauri::command]
/// Enables or disables using the fine-tuned GGUF / LoRA adapter in local replies.
pub fn finetune_set_active(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, crate::brain::BrainState>,
    enabled: bool,
) -> Result<FineTuneStatus, String> {
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        let mut meta = load_meta(&m);
        meta.adapter_enabled = enabled;
        store_meta(&mut m, &meta)?;
    }
    crate::brain::reload_local(&brain);
    let _ = app.emit("finetune-changed", ());
    Ok(status_from(&app, &state))
}

#[tauri::command]
/// Attaches a user-provided local `.gguf` LoRA adapter inside the home directory.
pub fn finetune_attach_adapter(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, crate::brain::BrainState>,
    path: String,
) -> Result<FineTuneStatus, String> {
    let home = PathBuf::from(std::env::var("HOME").map_err(|_| "no home folder")?);
    let valid = validate_adapter_path(&path, &home)?;
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        let mut meta = load_meta(&m);
        meta.lora_path = Some(valid.to_string_lossy().into_owned());
        meta.adapter_enabled = true;
        meta.last_error = None;
        store_meta(&mut m, &meta)?;
    }
    crate::brain::reload_local(&brain);
    let _ = app.emit("finetune-changed", ());
    Ok(status_from(&app, &state))
}

#[tauri::command]
/// Clears generated datasets, logs, and fine-tuned overrides cleanly.
pub fn finetune_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    brain: State<'_, crate::brain::BrainState>,
) -> Result<FineTuneStatus, String> {
    if TRAINING_BUSY.load(Ordering::Relaxed) {
        return Err("Wait for the active fine-tuning run to finish before clearing files.".into());
    }
    if let Ok(dir) = finetune_dir(&app) {
        if dir.is_dir() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    {
        let mut m = state.memory.lock().map_err(|e| e.to_string())?;
        store_meta(&mut m, &FineTuneMeta::default())?;
    }
    crate::brain::reload_local(&brain);
    let _ = app.emit("finetune-changed", ());
    Ok(status_from(&app, &state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexonic_memory_engine::{AgentId, NewMemory};
    use std::collections::BTreeSet;

    #[test]
    fn curate_examples_gathers_approved_data_and_skips_confidential() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();

        let learned = vec![Learned {
            id: "l1".into(),
            text: "The user builds Rust apps on macOS.".into(),
            at: 10,
        }];
        store_kv(&mut m, LEARNED_KEY, &learned).unwrap();

        let skills = vec![Skill {
            id: "s1".into(),
            name: "PR Audit".into(),
            agent: "both".into(),
            triggers: vec!["pr".into()],
            steps: "Check tests and clippy before pushing.".into(),
            source: "manual".into(),
            enabled: true,
            created_at: 20,
        }];
        store_kv(&mut m, SKILLS_ACTIVE_KEY, &skills).unwrap();

        let mutual = vec![MutualLesson {
            id: "m1".into(),
            from_agent: "Sharee".into(),
            to_agent: "Nexa".into(),
            insight: "Open answers concisely before warm follow-up.".into(),
            enabled: true,
            created_at: 30,
        }];
        store_kv(&mut m, MUTUAL_ACTIVE_KEY, &mutual).unwrap();

        let mut never = BTreeSet::new();
        never.insert(AgentId::Sharee);
        m.remember(NewMemory {
            domain: Domain::Private(AgentId::Nexa),
            kind: Kind::Semantic,
            text: "Confidential API key reminder".into(),
            source: "explicit".into(),
            confidence: 0.9,
            never_share_with: never,
        })
        .unwrap();
        m.remember(NewMemory {
            domain: Domain::Collective,
            kind: Kind::Semantic,
            text: "Shared project goal: release Nexonic AI smoothly.".into(),
            source: "conversation".into(),
            confidence: 0.9,
            never_share_with: BTreeSet::new(),
        })
        .unwrap();

        let (ex, bd) = curate_examples(&m);
        assert_eq!(bd.facts, 1);
        assert_eq!(bd.skills, 1);
        assert_eq!(bd.mutual, 1);
        assert_eq!(bd.memories, 1);
        assert_eq!(bd.skipped_confidential, 1);
        assert_eq!(bd.total, 4);
        assert!(!ex.iter().any(|e| e.assistant.contains("API key")));
    }

    #[test]
    fn format_chatml_and_jsonl_produce_valid_records() {
        let ex = vec![TrainingExample {
            source: "learned".into(),
            system: "Sys".into(),
            user: "Usr".into(),
            assistant: "Ast".into(),
        }];
        let txt = format_chatml_dataset(&ex);
        assert!(txt.contains("<|im_start|>system\nSys<|im_end|>"));
        assert!(txt.contains("<|im_start|>assistant\nAst<|im_end|>"));

        let jsonl = format_jsonl_dataset(&ex).unwrap();
        let v: serde_json::Value = serde_json::from_str(&jsonl).unwrap();
        assert_eq!(v["messages"][2]["content"], "Ast");
    }

    #[test]
    fn validate_adapter_path_checks_home_and_extension() {
        let home = std::env::temp_dir().join(format!("nx-ft-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let good = home.join("my-lora.gguf");
        let wrong_ext = home.join("weights.bin");
        std::fs::write(&good, b"gguf").unwrap();
        std::fs::write(&wrong_ext, b"bin").unwrap();

        assert!(validate_adapter_path(good.to_str().unwrap(), &home).is_ok());
        assert!(validate_adapter_path(wrong_ext.to_str().unwrap(), &home).is_err());
        assert!(validate_adapter_path("/etc/passwd", &home).is_err());
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn meta_roundtrip_and_trainer_probe_work() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut m = state.memory.lock().unwrap();
        let meta = FineTuneMeta {
            adapter_enabled: true,
            custom_model_path: None,
            lora_path: Some("/tmp/lora.gguf".into()),
            last_trained_at: Some(99),
            last_error: None,
            last_log_tail: None,
            run_state: "succeeded".into(),
        };
        store_meta(&mut m, &meta).unwrap();
        assert_eq!(load_meta(&m).lora_path.as_deref(), Some("/tmp/lora.gguf"));
        let _ = detect_trainer();
    }
}
