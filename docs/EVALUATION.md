# Nexonic AI Evaluation Framework (M48)

Nexonic AI evaluates releases across deterministic, offline-verifiable quality dimensions (`npm run eval`, `npm test`, and Rust crate/desktop suites) plus optional on-device LLM/embedding hardware benchmarks.

## 1. Automated Evaluation Pillars

| Pillar | What is measured | Suite / Command | Acceptance Target |
|---|---|---|---|
| **Assistant Routing & Workflows** | Single Nexo routing (`responders`), isolated history (`historyFor`), and 1–8 step `ACTION:` workflow parsing | `npm run eval`, `npm test` | 100% golden dataset accuracy |
| **Voice Streaming & Hygiene** | URL/markdown stripping (`speakable`), English `. ! ?` & Urdu `۔ ؟` streaming splits (`takeSentences`), Devanagari Urdu prep (`speech_prep.rs`), legacy engine migration (`withDefaults`) | `npm run eval`, `apps/desktop/src-tauri/src/eval.rs` | 0 leaked markdown/URLs, 100% boundary match |
| **Routines Timing Accuracy** | Due vs missed triage and one-time reminder settlement (`check`, `settled`) | `npm run eval`, `npm test` | 3/3 deterministic schedule cases |
| **Memory Isolation & Performance** | 60-record `NXDBV1` sealed `XChaCha20-Poly1305` SQLite write & reload latency, private permissions (`0600` / NTFS DACL), vector precision, and 0 confidential leaks | `cargo test -p nexonic-memory-engine --test eval_suite -- --nocapture` | 0 leaks, write < 5 s, reload < 2 s |
| **Model Router & KV Budget** | Free-only OpenRouter pool gating (`allow_paid = false`), `429` cooldown rotation, loopback runtime SSRF guards, and dynamic KV turn sizing (`turn_context_size`) | `cargo test -p nexonic-model-router --features local --test eval_suite -- --nocapture` | 0 paid leaks, >= 75% short-turn KV savings vs 16K cap |
| **Frontend Bundle & Contract** | Production main chunk (`index-*.js <= 200 kB`), lazy `Screens-*.js` (`<= 100 kB`), 19-screen matrix parity, modal a11y, Phase G–L E2E checks, and 100% `ipc.ts` <-> `tauri::generate_handler!` coverage | `npm run eval`, `npm test` | Within budgets, 100% IPC coverage, 44+ frontend tests |

## 2. Recorded Apple Silicon Hardware Baselines (M44 / M5 16 GB)

- **Qwen3.5 2B Q4_K_M (Metal GPU):** `298 ms` model load, `89.2 ms` first token, `388 ms` total response (`~56.8 tok/s`) with dynamic per-turn KV sizing (`2K–4K` tokens for typical turns).
- **multilingual-E5-small Q8_0 (CPU):** `2.96 ms` average per text embedding (`384`-dim normalized).
- **Supertonic 3 TTS (CPU ONNX, 12 steps):** `0.47×–0.81×` real-time factor, `~566 MB` peak RSS, offline cross-platform (Windows & macOS).

## 3. Running Evaluations

```bash
# 1. Build web bundle and run full JS/IPC/budget scorecard
npm run build:web
npm run eval

# 2. Run Rust quantitative evaluation suites
cargo test -p nexonic-memory-engine --test eval_suite -- --nocapture
cargo test -p nexonic-model-router --features local --test eval_suite -- --nocapture
cargo test -p nexonic-ai-desktop --lib eval::tests -- --nocapture
```
