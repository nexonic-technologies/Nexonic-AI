<p align="center"><img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="128" alt="Nexonic AI"></p>

# Nexonic AI

<p align="center">
  <a href="https://github.com/nexonic-technologies"><img src="https://img.shields.io/github/followers/nexonic-technologies?label=Follow%20Nexonic&style=social" alt="Follow Nexonic Technologies on GitHub"></a>
  <a href="https://github.com/nexonic-technologies/Nexonic-AI"><img src="https://img.shields.io/github/stars/nexonic-technologies/Nexonic-AI?style=social" alt="Star Nexonic AI on GitHub"></a>
</p>

**Autonomous Intelligence. Encrypted Local Memory. Built Around You.**

Nexonic AI is a privacy-first personal AI assistant built by [Nexonic Technologies](https://nexonictechnologies.com/). **Nexo** (the sole persona; customizable label in Settings) is its one and only assistant: a single, capable intelligence that talks, remembers, sees (with permission), speaks, and acts on your computer with your confirmation. Everything is self-contained inside the app with no external apps or Ollama required: it runs on the built-in **on-device model** (`Qwen3.5 2B` via `llama.cpp`: bundled on macOS Apple Silicon, one-time SHA-256 verified download elsewhere) or **your own API key** from the provider you choose, keeps memory encrypted on the device, and builds for **macOS, Windows, Linux, and Android (`M65`)** with automatic signed updates on desktop.

See the [Master Plan](docs/MASTER_PLAN.md) for goals and roadmap.

---

## Architecture & Capabilities

| Layer | Technology | What is implemented today |
|---|---|---|
| **Desktop Shell** | Tauri 2 + Rust core + React 19 + TypeScript | Multi-screen workstation (`01`–`19`), Floating Ambient window (`⌘⇧Space`), menu-bar runtime & scheduled routines |
| **Nexo Presence** | Three.js `WebGL` + reactive shaders | Centered animated 3D `NeuralCore` orb with synapse tethers & heartbeat, fluid silk wave `StageBackdrop`, interactive 6 cognitive nodes, `Overview` card drawer, Nexonic brand theme (navy, indigo→violet, signal orange) in Dark & Light plus 4 alternate palettes, interactive motion layer (3D tilt, magnetic controls, page transitions, cursor aurora) and an interactive synapse background on every page |
| **Local Intelligence** | Embedded `llama.cpp` (Metal on Apple Silicon, CPU on Windows/Linux) + `multilingual-E5-small` | `Qwen3.5 2B Q4_K_M` bundled on Mac (`298 ms` load, `89.2 ms` TTFT, `~56.8 tok/s` on M5 16 GB) or verified in-app download on Windows/Linux (`M59`), dynamic per-turn KV sizing, semantic vector memory recall (Mac) |
| **Cloud Model Router** | OpenRouter (free-tier default) + your own key from other providers | Strict `allow_paid = false` default, `429` cooldown rotation, vision image routing, OS credential vault storage |
| **Offline Human Voice** | Supertonic 3 CPU ONNX (`~404 MB` on-demand pack) + Speech Prep | Cross-platform offline human voice (`M4` default for Nexo) in English & Pakistani Urdu (Devanagari phonetics) at `~566 MB` RSS; optional ElevenLabs & OpenAI TTS |
| **Memory & Confidentiality** | Encrypted SQLite (`XChaCha20-Poly1305`) + `WAL` | Strict domain separation (`Private(Nexo)`, `Collective`), `never_share_with` user confidentiality isolation, corrections & consolidation |
| **Awareness & Computer Control** | Native macOS helpers (`nexonic-see`, `nexonic-listen`) + cross-platform Rust fallback | On-demand window OCR & selected text (macOS), Spotlight or bounded home-folder search, pure-Rust `.pdf`/`.docx`/`.odt`/UTF-8/HTML/RTF reading across all OSes, SSRF-guarded websites, single photo camera capture, Custom Rules & Auto-review preflight, and Agent mode that works in your apps step by step while you watch, with its own pointer to explain things |
| **Goals & Connections** | `goals.rs`, `triggers.rs`, `ideas.rs`, `reminders.rs`, `inbox.rs`, `calendars.rs`, `web.rs`, MCP | Long goals that run for days and ask before they act, work that starts by itself when an email, file or page change comes in, ideas for what it could do, reminders by asking, your inbox and calendars (read-only), Nexo's own browser with its own sign-ins, one-click apps such as Notion, Linear and Atlassian |
| **Phone & Nexo Home** | `remote.rs`, `home.rs`, `crates/relay` | Tasks and approvals from your phone, encrypted end to end, on your network or anywhere through your own relay; or simply through your own Telegram bot; a spare computer or server as [Nexo Home](docs/NEXO_HOME.md) |
| **Evolution & Licensing** | On-device reflection, skills, LoRA curation, `Ed25519` | Pending fact/routine/style/skill approvals, confidential-filtered ChatML/JSONL export, AGPL-3.0 Community base with offline signed `NX1` licences |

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
npm test                   # Frontend E2E, IPC contract, workflow & packaging checks
npm run eval               # Quantitative 5-pillar evaluation scorecard
cargo fmt --all --check    # Rust workspace formatting check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace     # Rust unit + cross-crate E2E integration suites
scripts/verify-dmg.sh      # macOS .app & mounted .dmg deep codesign/SHA-256 verification
```

---

## Repository Layout

```text
apps/desktop/    Tauri 2 desktop app (React + Three.js UI, Rust IPC backend, E2E tests)
crates/          Independent Rust crates (permissions, memory-engine, model-router, relay)
packages/        Shared UI design tokens (@nexonic/design-system)
services/        Native macOS Swift helpers (see, listen)
scripts/         DMG verifier, evaluation runner, model converters, owner-policy & git hooks
docs/            Design system, coverage matrix, milestones, status, evaluation & Windows roadmap
```

---

## Documentation Index

- [Implementation Status](docs/IMPLEMENTATION_STATUS.md) — component-by-component engineering tracker
- [Milestones](docs/MILESTONES.md) — delivery log (`M01`–`M119`)
- [Research & Architecture](docs/RESEARCH_AND_ARCHITECTURE.md) — system decisions and security boundaries
- [Master Plan](docs/MASTER_PLAN.md) — vision, goals and roadmap for Nexo
- [Design System](docs/DESIGN_SYSTEM.md) & [Design Coverage Matrix](docs/DESIGN_COVERAGE_MATRIX.md) — tokens, motion rules, and all 19 screens
- [Evaluation Framework](docs/EVALUATION.md) — 5-pillar automated metrics & M5 hardware benchmarks
- [Cross-Platform Roadmap](docs/WINDOWS_ROADMAP.md) — Windows 10/11 & Linux parity plan and low-RAM (`4–8 GB`) targets
- [Nexo Home](docs/NEXO_HOME.md) — always on, and reachable from your phone anywhere
- [Known Limitations](docs/KNOWN_LIMITATIONS.md) — honest operational limits & signing status
- [Release Notes](docs/RELEASE_NOTES.md) & [Security Policy](SECURITY.md)

---

## License

Nexonic AI is licensed under the [GNU Affero General Public License v3.0](LICENSE) (**AGPL-3.0-only**). Commercial Pro/Team/Enterprise offline `NX1` licences and commercial distributions are available from [Nexonic Technologies](https://nexonictechnologies.com/).

### Bundled & Optional Models

- **Local Reasoning:** [Qwen3.5 2B](https://huggingface.co/Qwen/Qwen3.5-2B) (`Apache-2.0`, Q4_K_M GGUF) via `llama.cpp` (`MIT`). Downloaded & SHA-256 verified during release builds in CI.
- **Semantic Memory Recall:** `multilingual-E5-small` (`MIT`, Q8_0 GGUF) converted cleanly from pinned revision and SHA-256 verified in CI.
- **Offline Human Voice:** `Supertonic 3` ONNX model weights (`OpenRAIL-M`, optional `~404 MB` in-app download) executed locally via open-source `ort` runtime (`Apache-2.0`/`MIT`) on CPU across macOS, Windows, and Linux.

---

<p align="center"><sub>Made by <a href="https://nexonictechnologies.com">Nexonic Technologies</a> · <a href="https://github.com/nexonic-technologies"><b>Follow us on GitHub</b></a> for new releases · <a href="https://github.com/nexonic-technologies/Nexonic-AI">⭐ Star Nexonic AI</a> if it helps you</sub></p>
