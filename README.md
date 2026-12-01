# Nexonic AI

**Two Minds. One Collective Intelligence. Built Around You.**

Nexonic AI is a privacy-first personal intelligence desktop environment built by [Nexonic Technologies](https://nexonictechnologies.com/). It pairs two independent digital minds—**Sharee** (calm, structured) and **Nexa** (warm, perceptive)—with isolated private memories, a shared Collective Intelligence layer, local inference, offline human voices, and strict user-gated permissions.

---

## Architecture & Core Capabilities

| Layer | Technology | What is implemented today |
|---|---|---|
| **Desktop Shell** | Tauri 2 + Rust core + React 19 + TypeScript | Multi-screen workstation (`01`–`20`), Floating Ambient window (`⌘⇧Space`), menu-bar runtime & scheduled routines |
| **Visual Presence** | Three.js `WebGL` + LivePortrait atlas / MP4 video clips | Animated 3D `NeuralCore`, fluid silk wave `StageBackdrop`, interactive 6 cognitive nodes, `Overview` card drawer, Dark & Light themes, 4 accent palettes |
| **Local Intelligence** | Embedded `llama.cpp` (Metal on Apple Silicon) + `multilingual-E5-small` | Bundled `Qwen3.5 2B Q4_K_M` (`298 ms` load, `89.2 ms` TTFT, `~56.8 tok/s` on M5 16 GB), dynamic per-turn KV sizing, semantic vector memory recall |
| **Cloud Model Router** | OpenRouter (free-tier default) + BYOK (`OpenAI`, `Anthropic`, `DeepSeek`) | Strict `allow_paid = false` default, `429` cooldown rotation, vision image routing, Keychain credential storage |
| **Offline Human Voice** | Supertonic 3 CPU ONNX (`~404 MB` on-demand pack) + Speech Prep | Cross-platform offline human voices (`M4` Sharee, `F1` Nexa) in English & Pakistani Urdu (Devanagari phonetics) at `~566 MB` RSS; optional ElevenLabs & OpenAI TTS |
| **Memory & Confidentiality** | Encrypted SQLite (`XChaCha20-Poly1305`) + `WAL` | Strict domain separation (`Private(Sharee)`, `Private(Nexa)`, `Collective`), `never_share_with` isolation, corrections & consolidation |
| **Awareness & Computer Control** | Swift native helpers (`nexonic-see`, `nexonic-listen`, `nexonic-avatar`) | On-demand window OCR, selected text, Spotlight/document reading, SSRF-guarded websites, single photo camera capture, user-confirmed 1–8 step workflows |
| **Evolution & Licensing** | On-device reflection, skills, LoRA curation, `Ed25519` | Pending skill & mutual-lesson approvals, confidential-filtered ChatML/JSONL export, AGPL-3.0 Community base with offline signed `NX1` licences |

---

## Quick Start (Development)

```sh
git clone https://github.com/nexonic-technologies/Nexonic-AI.git
cd Nexonic-AI
git config core.hooksPath scripts/hooks   # owner-only commits + secret scans
npm ci
npm run dev                               # launches Tauri macOS desktop shell + Vite HMR
```

### Verification & Evaluation Commands

```sh
npm run typecheck          # TypeScript checks across packages & desktop app
npm run build:web          # Production Vite build (chunk-split index, vendor-react, vendor-three)
npm test                   # M46/M47 frontend E2E, IPC contract, workflow & packaging checks
npm run eval               # M48 quantitative evaluation scorecard
cargo fmt --all --check    # Rust workspace formatting check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace     # Rust unit + cross-crate E2E integration suites
scripts/verify-dmg.sh      # M47 macOS .app & mounted .dmg deep codesign/SHA-256 verification
```

---

## Repository Layout

```text
apps/desktop/    Tauri 2 desktop app (React + Three.js UI, Rust IPC backend, E2E tests)
crates/          Independent Rust crates (permissions, memory-engine, model-router)
packages/        Shared UI design tokens (@nexonic/design-system)
services/        Native macOS Swift helpers (see, listen, avatar) & presence pipelines
scripts/         DMG verifier, evaluation runner, model converters, owner-policy & git hooks
docs/            Design system, coverage matrix, milestones, status, evaluation & Windows roadmap
```

---

## Documentation Index

- [Implementation Status](docs/IMPLEMENTATION_STATUS.md) — component-by-component engineering tracker
- [Milestones](docs/MILESTONES.md) — Phase A–F delivery log (`M01`–`M50`)
- [Research & Architecture](docs/RESEARCH_AND_ARCHITECTURE.md) — system decisions and security boundaries
- [Design System](docs/DESIGN_SYSTEM.md) & [Design Coverage Matrix](docs/DESIGN_COVERAGE_MATRIX.md) — tokens, motion rules, and all 20 screens
- [Evaluation Framework](docs/EVALUATION.md) — 5-pillar automated metrics & M5 hardware benchmarks
- [Windows Roadmap](docs/WINDOWS_ROADMAP.md) — architecture & low-RAM (`4–8 GB`) Windows delivery plan
- [Known Limitations](docs/KNOWN_LIMITATIONS.md) — honest operational limits & signing status
- [Release Notes](docs/RELEASE_NOTES.md) & [Security Policy](SECURITY.md)

---

## License

Nexonic AI is licensed under the [GNU Affero General Public License v3.0](LICENSE) (**AGPL-3.0-only**). Commercial Pro/Team/Enterprise offline `NX1` licences and commercial distributions are available from [Nexonic Technologies](https://nexonictechnologies.com/). Character artwork in `apps/desktop/src/assets/characters/` is © Nexonic Technologies and is not covered by the AGPL.

### Bundled & Optional Models

- **Local Reasoning:** [Qwen3.5 2B](https://huggingface.co/Qwen/Qwen.5-2B) (`Apache-2.0`, Q4_K_M GGUF) via `llama.cpp` (`MIT`). Downloaded & SHA-256 verified during release builds in CI.
- **Semantic Memory Recall:** `multilingual-E5-small` (`MIT`, Q8_0 GGUF) converted cleanly from pinned revision and SHA-256 verified in CI.
- **Offline Human Voice:** `Supertonic 3` ONNX model weights (`OpenRAIL-M`, optional `~404 MB` in-app download) executed locally via open-source `ort` runtime (`Apache-2.0`/`MIT`) on CPU across macOS and Windows.
