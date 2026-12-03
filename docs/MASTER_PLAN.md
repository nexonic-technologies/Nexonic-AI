# Master Plan — Sharee by Nexonic AI

**One assistant. Every job. Any computer. Your choice of brain.**

Sharee is the single, primary AI assistant of Nexonic AI: the real brain and mind at the core of the app. There are no other agents or personas: every capability (conversation, memory, voice, screen awareness, computer control, routines, learning) belongs to it. **Sharee is the default name**: each user can rename their assistant in Settings → Workspace & profile → Assistant name (for example "Nova" or "Jarvis"), and it then answers to that name and uses it for itself everywhere. The internal agent id stays `Sharee`, so memory, voice and settings carry over unchanged.

## The brain: real, never a demo

| Stage | What actually happens | Where |
|---|---|---|
| Perceive | Your words (typed or spoken and transcribed on the device), plus anything you explicitly share: screen, selection, file, website, camera photo | `listen.rs`, `see.rs`, `context.rs` |
| Remember | Encrypted on-device memory; relevant notes recalled by meaning (E5 embeddings) and added to the prompt | `nexonic-memory-engine`, `recall.rs` |
| Think | A real language model writes every reply: the on-device model (Qwen3.5 2B via llama.cpp: bundled in the Mac app, a one-time verified download on Windows and Linux) or your own API key (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter), with automatic fallback; Ollama and LM Studio are planned | `brain.rs`, `nexonic-model-router` |
| Decide | It decides when an action would help and proposes 1–8 concrete steps (`ACTION:` lines: open app, URL, file or folder, type, press, click, wait) | `custom.rs`, `conversation.ts` |
| Act | Nothing runs until you approve; Emergency Stop halts everything; every capability is permission-gated and audited | `computer.rs`, `nexonic-permissions` |
| Learn | With your consent: lasting facts, routines, speaking style and reusable skills, each proposed for your approval | `learn.rs`, `skills.rs`, `personalize.rs` |

There is no demo data, mock reply or simulated progress anywhere in the app: empty states say so honestly, the core animates only from real state (voice levels, thinking, speaking, actions awaiting approval), and test doubles exist only inside automated tests. Without a model chosen, the assistant says it needs a brain rather than pretending.

## Goals

| Goal | What it means | How we measure it |
|---|---|---|
| **Most capable** | Sharee plans, remembers, sees (with permission), speaks, acts on the computer with confirmation, and learns the user's preferences. | Evaluation suite (`docs/EVALUATION.md`), task success on multi-step workflows, recall accuracy. |
| **Easy to use** | Voice-first and type-anywhere; one obvious next action on every screen; sensible defaults; no setup required to start talking. | Time from first launch to first useful answer; onboarding completion; zero dead-end screens. |
| **Runs on any device** | **macOS first** (Apple Silicon, built and tested on a MacBook Pro M5), then **Android** and **Windows**, then Linux; from 4 GB laptops and phones to Apple Silicon workstations. Features degrade gracefully, never break. | CI builds and tests per platform; RAM tiers in `docs/WINDOWS_ROADMAP.md`. |
| **API or local model** | Works fully offline with the on-device `Qwen3.5 2B` model (bundled on Mac; one-time verified download on Windows and Linux via `M59`; Ollama / LM Studio planned) **or** with the user's own API key (OpenAI, Anthropic, Google Gemini, DeepSeek, OpenRouter). Automatic fallback between them. | `nexonic-model-router` routing tests; offline-only test runs. |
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
| G | Interactive brand UI and assistant identity: motion layer (M51), brand theme + synapse background (M52), core orb + heartbeat (M53), renameable assistant (M54), orb–ring tethers (M55) | Done (released in v0.2.0 except M54–M55; Mac hardware pass pending) |
| H | **Mac release first:** finish and verify everything on Apple Silicon (MacBook Pro M5): real-hardware UI pass, signed in-app auto-update (done, M58), Apple notarization (needs a Developer ID), performance baselines | **Now** |
| H2 | **Android:** Tauri 2 APK builds with embedded `llama.cpp` + BYOK router + encrypted SQLite + private mobile vault (`M65`), launched on `arm64-v8a` emulator, plus phone-portrait responsive UI & OS-aware hardware chip (`M66`); next: Android native voice/mic helpers & Play release signing | **In progress** |
| H3 | **Windows:** installer builds in CI with secret storage and auto-update (done, M57–M58); on-device brain by download (M59); RAM-tiered KV caps + cross-platform search & text/HTML/RTF/`.docx`/`.odt` extraction + NTFS owner-only ACLs (`M64`, `M67`); next: voice input, Windows OCR/UI Automation, PDF, Authenticode signing — see `docs/WINDOWS_ROADMAP.md` | In progress |
| H4 | **Linux:** deb + AppImage builds with Secret Service and auto-update (done, M57–M58); on-device brain by download (M59); RAM-tiered KV caps + cross-platform search & text/HTML/RTF/`.docx`/`.odt` extraction (`M64`, `M67`); next: voice input, screen reading, PDF | In progress |
| I | **Brain choice made effortless:** one-screen setup for local vs API, guided local model download, inline model presets, auto-activation on first setup, per-provider test, automatic fallback preview, and OpenRouter free-only cost guardrails | **Done (M61)** |
| J | **Stronger brain:** visible step-by-step reasoning for complex asks & multi-step `PLAN:` self-checks (`M62`), permission-gated `TOOL:` execution beyond ACTION lines (files, folders, web, calendar), outcome-informed prompt memory (`outcomes.log`), and scheduled routines with approval (`M63`) | **Done (M62–M63)** |
| K | Hardening & release: signed builds on all OSes, auto-update, encrypted-at-rest SQLCipher, accessibility audit | Planned |
