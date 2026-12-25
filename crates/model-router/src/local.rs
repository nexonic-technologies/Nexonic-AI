//! The on-device brain: a GGUF model run by llama.cpp on its own thread.
//! On Apple Silicon every layer runs on the GPU through Metal.

use crate::{chatml_prompt_for, GenOptions, Message, RouterError, StopFlag, Utf8Stream};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;

const BATCH: usize = 512;

/// llama.cpp can be initialised once per process; every engine shares it.
static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();

pub(crate) fn backend() -> Result<&'static LlamaBackend, RouterError> {
    BACKEND
        .get_or_init(|| {
            LlamaBackend::init()
                .map(|mut b| {
                    b.void_logs();
                    b
                })
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| RouterError::LocalUnavailable(format!("llama.cpp: {e}")))
}

enum Event {
    Token(String),
    Done(Result<String, RouterError>),
}

struct Job {
    messages: Vec<Message>,
    opts: GenOptions,
    allow_thinking: bool,
    stop: Arc<StopFlag>,
    events: mpsc::Sender<Event>,
}

/// A loaded model, served by one worker thread. Requests run one at a time.
pub struct LocalEngine {
    jobs: mpsc::Sender<Job>,
    path: PathBuf,
    ctx_tokens: u32,
}

impl std::fmt::Debug for LocalEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalEngine")
            .field("path", &self.path)
            .field("ctx_tokens", &self.ctx_tokens)
            .finish()
    }
}

/// Starts the error of a conversation that does not fit; a shorter one may.
pub const TOO_LONG: &str = "conversation too long for the on-device model";
/// The least room an answer gets.
const MIN_ANSWER: usize = 400;

/// Context size allocated for a single turn: avoids reserving a 16K KV buffer
/// when the conversation fits in 2K–4K, while scaling seamlessly up to `max_ctx`.
pub fn turn_context_size(prompt_tokens: usize, max_new: usize, max_ctx: u32) -> u32 {
    let cap = max_ctx.max(512) as usize;
    let needed = prompt_tokens
        .saturating_add(max_new)
        .saturating_add(256)
        .next_power_of_two();
    needed.clamp(2_048.min(cap), cap) as u32
}

/// Context size that fits the Mac: smaller on 8 GB machines.
pub fn context_for_memory(memory_bytes: u64) -> u32 {
    const GB: u64 = 1024 * 1024 * 1024;
    if memory_bytes >= 16 * GB {
        16_384
    } else if memory_bytes >= 8 * GB {
        8_192
    } else {
        4_096
    }
}

/// Hardware-aware memory tier and safe KV context cap for offline models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryTier {
    pub label: &'static str,
    pub max_kv: u32,
    pub recommended_local: bool,
    pub note: &'static str,
}

/// Picks a safe KV cache ceiling and recommendation based on system RAM and
/// whether unified Apple Silicon GPU memory (`metal`) is available.
pub fn memory_tier(memory_bytes: u64, metal: bool) -> MemoryTier {
    const GB: u64 = 1024 * 1024 * 1024;
    if memory_bytes >= 16 * GB {
        MemoryTier {
            label: "16 GB+ · full local",
            max_kv: if metal { 16_384 } else { 8_192 },
            recommended_local: true,
            note: if metal {
                "Full 16K context fits comfortably in unified memory."
            } else {
                "8K context fits cleanly in CPU RAM on this computer."
            },
        }
    } else if memory_bytes >= 6 * GB {
        MemoryTier {
            label: "8 GB · balanced",
            max_kv: if metal { 8_192 } else { 4_096 },
            recommended_local: true,
            note: if metal {
                "8K context tuned for 8 GB unified memory."
            } else {
                "4K context keeps CPU memory headroom comfortable on 8 GB machines."
            },
        }
    } else {
        MemoryTier {
            label: "4 GB · compact",
            max_kv: 2_048,
            recommended_local: false,
            note: "Limited RAM (< 6 GB): uses a compact 2K local context; a free cloud key (OpenRouter Free / Gemini) runs smoother here.",
        }
    }
}

impl LocalEngine {
    /// Loads the model and starts the worker, with every layer on the GPU
    /// (`NEXONIC_GPU_LAYERS` overrides, e.g. 0 for CPU only).
    pub fn start(path: &Path, ctx_tokens: u32) -> Result<Self, RouterError> {
        Self::start_with_lora(path, ctx_tokens, None)
    }

    /// Loads the model (and optional GGUF LoRA adapter) with default GPU layers.
    pub fn start_with_lora(
        path: &Path,
        ctx_tokens: u32,
        lora_path: Option<&Path>,
    ) -> Result<Self, RouterError> {
        let gpu_layers = std::env::var("NEXONIC_GPU_LAYERS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1000);
        Self::start_with_options(path, ctx_tokens, gpu_layers, lora_path)
    }

    pub fn start_with(path: &Path, ctx_tokens: u32, gpu_layers: u32) -> Result<Self, RouterError> {
        Self::start_with_options(path, ctx_tokens, gpu_layers, None)
    }

    pub fn start_with_options(
        path: &Path,
        ctx_tokens: u32,
        gpu_layers: u32,
        lora_path: Option<&Path>,
    ) -> Result<Self, RouterError> {
        if !path.is_file() {
            return Err(RouterError::LocalUnavailable(format!(
                "model file not found at {}",
                path.display()
            )));
        }
        if let Some(lp) = lora_path {
            if !lp.is_file() {
                return Err(RouterError::LocalUnavailable(format!(
                    "LoRA adapter not found at {}",
                    lp.display()
                )));
            }
        }
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), RouterError>>();
        let model_path = path.to_path_buf();
        let lora_owned = lora_path.map(Path::to_path_buf);
        thread::Builder::new()
            .name("nexonic-local-model".into())
            .spawn(move || {
                worker(
                    &model_path,
                    lora_owned.as_deref(),
                    ctx_tokens,
                    gpu_layers,
                    &rx,
                    &ready_tx,
                )
            })
            .map_err(|e| RouterError::LocalUnavailable(format!("could not start worker: {e}")))?;
        ready_rx
            .recv()
            .map_err(|_| RouterError::LocalUnavailable("worker stopped while loading".into()))??;
        Ok(Self {
            jobs,
            path: path.to_path_buf(),
            ctx_tokens,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn context_tokens(&self) -> u32 {
        self.ctx_tokens
    }

    /// Streams a reply. Blocks until it is finished, stopped or failed.
    pub fn chat(
        &self,
        messages: Vec<Message>,
        opts: GenOptions,
        stop: Arc<StopFlag>,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, RouterError> {
        self.chat_with_thinking(messages, opts, false, stop, on_token)
    }

    /// Streams a reply, optionally leaving on-device `<think>` reasoning active.
    pub fn chat_with_thinking(
        &self,
        messages: Vec<Message>,
        opts: GenOptions,
        allow_thinking: bool,
        stop: Arc<StopFlag>,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, RouterError> {
        let (events, rx) = mpsc::channel();
        self.jobs
            .send(Job {
                messages,
                opts,
                allow_thinking,
                stop,
                events,
            })
            .map_err(|_| RouterError::LocalUnavailable("the model worker has stopped".into()))?;
        for ev in rx {
            match ev {
                Event::Token(t) => on_token(&t),
                Event::Done(result) => return result,
            }
        }
        Err(RouterError::LocalUnavailable(
            "the model worker has stopped".into(),
        ))
    }
}

fn worker(
    path: &Path,
    lora_path: Option<&Path>,
    ctx_tokens: u32,
    gpu_layers: u32,
    jobs: &mpsc::Receiver<Job>,
    ready: &mpsc::Sender<Result<(), RouterError>>,
) {
    let backend = match backend() {
        Ok(b) => b,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // llama.cpp caps this at the real layer count.
    let params = LlamaModelParams::default().with_n_gpu_layers(gpu_layers);
    let mut model = match LlamaModel::load_from_file(backend, path, &params) {
        Ok(m) => m,
        Err(e) => {
            let _ = ready.send(Err(RouterError::LocalUnavailable(format!(
                "could not load model: {e}"
            ))));
            return;
        }
    };
    let mut adapter = match lora_path {
        Some(lp) => match model.lora_adapter_init(lp) {
            Ok(ad) => Some(ad),
            Err(e) => {
                let _ = ready.send(Err(RouterError::LocalUnavailable(format!(
                    "could not load LoRA adapter: {e}"
                ))));
                return;
            }
        },
        None => None,
    };
    let _ = ready.send(Ok(()));
    for job in jobs {
        let events = job.events.clone();
        let result = generate(backend, &model, adapter.as_mut(), ctx_tokens, &job);
        let _ = events.send(Event::Done(result));
    }
}

fn generate(
    backend: &LlamaBackend,
    model: &LlamaModel,
    adapter: Option<&mut llama_cpp_2::model::LlamaLoraAdapter>,
    ctx_tokens: u32,
    job: &Job,
) -> Result<String, RouterError> {
    let fail = |what: &str, e: &dyn std::fmt::Display| {
        RouterError::LocalUnavailable(format!("{what}: {e}"))
    };
    let vocab = model.vocab();
    let prompt = chatml_prompt_for(&job.messages, job.allow_thinking);
    let tokens = vocab.tokenize(prompt.as_bytes(), false, true);
    let room = ctx_tokens as usize;
    // As much room as there is; an answer needs a few hundred tokens at least.
    let max_new = (job.opts.max_tokens as usize).min(room.saturating_sub(tokens.len() + 8));
    if tokens.is_empty() || max_new < (job.opts.max_tokens as usize).min(MIN_ANSWER) {
        return Err(RouterError::LocalUnavailable(format!(
            "{TOO_LONG} ({} tokens, limit {room})",
            tokens.len()
        )));
    }

    let turn_ctx = turn_context_size(tokens.len(), max_new, ctx_tokens);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8) as i32)
        .unwrap_or(4);
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(turn_ctx))
        .with_n_batch(BATCH as u32)
        .with_n_threads(threads)
        .with_n_threads_batch(threads);
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| fail("could not create context", &e))?;
    if let Some(ad) = adapter {
        ctx.lora_adapter_set(ad, 1.0)
            .map_err(|e| fail("could not attach LoRA adapter", &e))?;
    }

    let mut batch = LlamaBatch::new(BATCH, 1);
    let last = tokens.len() - 1;
    for (chunk_no, chunk) in tokens.chunks(BATCH).enumerate() {
        batch.clear();
        for (i, tok) in chunk.iter().enumerate() {
            let pos = chunk_no * BATCH + i;
            batch
                .add(*tok, pos as i32, &[0], pos == last)
                .map_err(|e| fail("batch", &e))?;
        }
        ctx.decode(&mut batch).map_err(|e| fail("prompt", &e))?;
        if job.stop.is_stopped() {
            return Err(RouterError::Cancelled);
        }
    }

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |d| d.subsec_nanos());
    // Qwen's recommended non-thinking settings.
    let mut sampler = LlamaSampler::chain_simple([
        LlamaSampler::top_k(20),
        LlamaSampler::top_p(0.8, 1),
        LlamaSampler::temp(job.opts.temperature),
        LlamaSampler::dist(seed),
    ]);

    let mut text = String::new();
    let mut emitted_len = 0usize;
    let mut utf8 = Utf8Stream::default();
    const IM_END: &str = "<|im_end|>";
    let mut finished = false;
    for pos in (tokens.len() as i32..).take(max_new) {
        if job.stop.is_stopped() {
            return Err(RouterError::Cancelled);
        }
        let tok = sampler.sample(&ctx, batch.n_tokens() - 1);
        if vocab.is_eog(tok) {
            finished = true;
            break;
        }
        let piece = utf8.push(&vocab.token_to_piece(tok, false, None));
        if !piece.is_empty() {
            text.push_str(&piece);
            if let Some(end_idx) = text.find(IM_END) {
                if end_idx > emitted_len {
                    let _ = job
                        .events
                        .send(Event::Token(text[emitted_len..end_idx].to_string()));
                    emitted_len = end_idx;
                }
                text.truncate(end_idx);
                finished = true;
                break;
            }
            // Hold back any incomplete `<|im_end|>` prefix at the tail until disambiguated.
            let tail = &text[emitted_len..];
            let mut hold = 0usize;
            for k in (1..IM_END.len()).rev() {
                if tail.ends_with(&IM_END[..k]) {
                    hold = k;
                    break;
                }
            }
            let flush_end = text.len() - hold;
            if flush_end > emitted_len {
                let _ = job
                    .events
                    .send(Event::Token(text[emitted_len..flush_end].to_string()));
                emitted_len = flush_end;
            }
        }
        batch.clear();
        batch
            .add(tok, pos, &[0], true)
            .map_err(|e| fail("batch", &e))?;
        ctx.decode(&mut batch).map_err(|e| fail("decode", &e))?;
    }
    if !finished {
        job.stop.mark_cut();
    }
    if emitted_len < text.len() && !text.contains(IM_END) {
        let _ = job
            .events
            .send(Event::Token(text[emitted_len..].to_string()));
    }
    let reply = text.trim().to_string();
    if reply.is_empty() {
        return Err(RouterError::LocalUnavailable(
            "the model returned an empty reply".into(),
        ));
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;

    #[test]
    fn context_follows_memory() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert_eq!(context_for_memory(4 * GB), 4_096);
        assert_eq!(context_for_memory(8 * GB), 8_192);
        assert_eq!(context_for_memory(24 * GB), 16_384);
    }

    #[test]
    fn memory_tier_caps_low_ram_and_cpu_hosts() {
        const GB: u64 = 1024 * 1024 * 1024;
        let low = memory_tier(4 * GB, false);
        assert_eq!(low.max_kv, 2_048);
        assert!(!low.recommended_local);

        let mid_cpu = memory_tier(8 * GB, false);
        assert_eq!(mid_cpu.max_kv, 4_096);
        assert!(mid_cpu.recommended_local);

        let mid_metal = memory_tier(8 * GB, true);
        assert_eq!(mid_metal.max_kv, 8_192);
        assert!(mid_metal.recommended_local);

        let high_cpu = memory_tier(16 * GB, false);
        assert_eq!(high_cpu.max_kv, 8_192);

        let high_metal = memory_tier(16 * GB, true);
        assert_eq!(high_metal.max_kv, 16_384);
    }

    #[test]
    fn turn_context_scales_with_conversation_length() {
        assert_eq!(turn_context_size(300, 700, 16_384), 2_048);
        assert_eq!(turn_context_size(1_800, 700, 16_384), 4_096);
        assert_eq!(turn_context_size(10_000, 700, 16_384), 16_384);
        assert_eq!(turn_context_size(2_000, 700, 4_096), 4_096);
    }

    #[test]
    fn missing_model_is_reported() {
        let err = LocalEngine::start(Path::new("/nonexistent/model.gguf"), 4096).unwrap_err();
        assert!(matches!(err, RouterError::LocalUnavailable(_)));
    }

    #[test]
    fn missing_lora_adapter_is_reported() {
        let fake_model =
            std::env::temp_dir().join(format!("nx-fake-m-{}.gguf", std::process::id()));
        std::fs::write(&fake_model, b"not a gguf").unwrap();
        let err = LocalEngine::start_with_lora(
            &fake_model,
            4096,
            Some(Path::new("/nonexistent/adapter.gguf")),
        )
        .unwrap_err();
        assert!(matches!(err, RouterError::LocalUnavailable(_)));
        std::fs::remove_file(fake_model).ok();
    }

    fn timed_run(gpu_layers: u32) {
        let path = std::env::var("NEXONIC_MODEL").expect("set NEXONIC_MODEL");
        let t0 = std::time::Instant::now();
        let engine =
            LocalEngine::start_with(Path::new(&path), 4096, gpu_layers).expect("model loads");
        let load = t0.elapsed();
        let mut streamed = String::new();
        let mut first: Option<std::time::Duration> = None;
        let mut pieces = 0u32;
        let t1 = std::time::Instant::now();
        let reply = engine
            .chat(
                vec![
                    Message::new(Role::System, "You are Nexo. Answer in two short sentences."),
                    Message::new(
                        Role::User,
                        "What is the capital of France, and one thing it is famous for?",
                    ),
                ],
                GenOptions {
                    max_tokens: 80,
                    temperature: 0.2,
                    ..Default::default()
                },
                Arc::new(StopFlag::default()),
                &mut |t| {
                    first.get_or_insert_with(|| t1.elapsed());
                    pieces += 1;
                    streamed.push_str(t);
                },
            )
            .expect("model replies");
        let total = t1.elapsed();
        let first = first.unwrap_or(total);
        let gen = total.saturating_sub(first).as_secs_f64().max(1e-3);
        println!(
            "gpu_layers={gpu_layers} load={load:?} first_token={first:?} total={total:?} pieces={pieces} ~{:.1} tok/s\nreply: {reply}",
            f64::from(pieces.saturating_sub(1)) / gen
        );
        assert!(reply.to_lowercase().contains("paris"), "{reply}");
        assert_eq!(streamed.trim(), reply);
        assert!(!reply.contains("<think>"));
    }

    /// Runs the real model. CI sets NEXONIC_MODEL to the bundled GGUF on the Mac runner.
    #[test]
    #[ignore = "needs the model file (set NEXONIC_MODEL)"]
    fn real_model_answers_gpu() {
        timed_run(1000);
    }

    #[test]
    #[ignore = "needs the model file (set NEXONIC_MODEL)"]
    fn real_model_answers_cpu() {
        timed_run(0);
    }
}
