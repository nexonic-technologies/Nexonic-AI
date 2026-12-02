# Master Plan — Sharee by Nexonic AI

**One assistant. Every job. Any computer. Your choice of brain.**

Sharee is the single, primary AI assistant of Nexonic AI. There are no other agents or personas: every capability (conversation, memory, voice, screen awareness, computer control, routines, learning) belongs to Sharee.

## Goals

| Goal | What it means | How we measure it |
|---|---|---|
| **Most capable** | Sharee plans, remembers, sees (with permission), speaks, acts on the computer with confirmation, and learns the user's preferences. | Evaluation suite (`docs/EVALUATION.md`), task success on multi-step workflows, recall accuracy. |
| **Easy to use** | Voice-first and type-anywhere; one obvious next action on every screen; sensible defaults; no setup required to start talking. | Time from first launch to first useful answer; onboarding completion; zero dead-end screens. |
| **Runs on any device** | **macOS first** (Apple Silicon, built and tested on a MacBook Pro M5), then **Android** and **Windows**, then Linux; from 4 GB laptops and phones to Apple Silicon workstations. Features degrade gracefully, never break. | CI builds and tests per platform; RAM tiers in `docs/WINDOWS_ROADMAP.md`. |
| **API or local model** | Works fully offline with a bundled/local model (llama.cpp, Ollama, LM Studio) **or** with the user's own API key (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter). Automatic fallback between them. | `nexonic-model-router` routing tests; offline-only test runs. |
| **Private by default** | Memory encrypted on the device; nothing leaves the computer unless the user chooses a cloud model; every sensitive capability is permission-gated and auditable. | Permission audit log, secret scans, memory isolation tests. |

## Product principles

1. **One Sharee.** A single identity, voice and memory across every window and device surface.
2. **Real, never simulated.** No fake progress, timers or mock data presented as real. Unbuilt features are labelled honestly.
3. **User in control.** Actions on the computer need confirmation; Emergency Stop always works; memories can be reviewed, corrected, exported and forgotten.
4. **Brand-consistent, calm and alive.** Nexonic Technologies palette (navy, indigo→violet, signal orange), interactive but restrained motion that respects Reduce Motion (see `docs/DESIGN_SYSTEM.md`).
5. **Mac first, then everywhere.** Ship a polished Mac build before porting. **Cross-platform core, native edges:** Shared Rust + React for everything possible; thin per-OS helpers for microphone, screen and accessibility.

## Roadmap

| Phase | Focus | Status |
|---|---|---|
| A–E | Foundation, presence, voice, perception, memory, proactivity, learning (M01–M39) | Done (macOS) |
| F | Single-assistant consolidation around Sharee; design coverage (M41–M49) | Done |
| G | Interactive brand UI: motion layer (M51), Nexonic brand theme + synapse background + layout polish (M52) | Done (web preview verified; Mac hardware pass pending) |
| H | **Mac release first:** finish and verify everything on Apple Silicon (MacBook Pro M5): real-hardware UI pass, signed + notarized DMG, auto-update, performance baselines | **Now** |
| H2 | **Android:** Tauri 2 mobile build of the shared React UI + Rust core, on-device small model or API key, Android mic/notifications/accessibility helpers | Next |
| H3 | **Windows:** WebView2, WASAPI mic, Windows OCR/UI Automation, RAM-tiered local models, signed installer — see `docs/WINDOWS_ROADMAP.md` | Next |
| H4 | Linux (WebKitGTK, PipeWire, AT-SPI) | Later |
| I | **Brain choice made effortless:** one-screen setup for local vs API, guided local model download, automatic fallback and cost guardrails | Planned |
| J | **More capable Sharee:** longer multi-step plans, tool/skill marketplace, richer document & web understanding, scheduled autonomous routines with approvals | Planned |
| K | Hardening & release: signed builds on all OSes, auto-update, encrypted-at-rest SQLCipher, accessibility audit | Planned |
