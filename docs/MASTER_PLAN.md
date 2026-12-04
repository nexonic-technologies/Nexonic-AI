# Master Plan — Nexo by Nexonic AI

**One assistant. Every job. Any computer. Your choice of brain.**

**Nexo** is the sole, primary AI assistant and persona of Nexonic AI: the real brain and mind at the core of the app. There are no other agents, bots, or user-facing personas: every capability (conversation, memory, voice, screen awareness, computer control, proactive monitoring, workflows, learning) belongs strictly to **Nexo**. Each user can still customize their display label in Settings → Workspace & profile → Assistant name (`Nexo` by default), while Nexo's core identity, memory domain, voice, and settings remain unified.

## The brain: real, never a demo

| Stage | What actually happens | Where |
|---|---|---|
| Perceive | Your words (typed or spoken and transcribed on the device), plus anything you explicitly share: screen, selection, file, website, camera photo | `listen.rs`, `see.rs`, `context.rs` |
| Remember | Encrypted on-device memory (`Private(Nexo)` + `Collective`), semantic recall by meaning (E5 embeddings), outcome history, plus optional resettable per-project workspaces and proactive background notes across authorized streams | `nexonic-memory-engine`, `recall.rs`, `tools.rs` |
| Think | A real language model writes every reply with adaptive `<think>` reasoning: the built-in on-device model (`Qwen3.5 2B` via `llama.cpp`: bundled in the Mac app, one-time SHA-256 download on Windows/Linux, embedded on Android) or your own API key (`OpenAI`, `Anthropic`, `Google Gemini`, `DeepSeek`, `OpenRouter`) with automatic fallback; Ollama and LM Studio are planned | `brain.rs`, `nexonic-model-router` |
| Decide | Evaluates goals and proposes 1–8 concrete `ACTION:` steps or `TOOL:` calls (`read_file`, `list_folder`, `fetch_web`, `calendar`, sandboxed scripts/browser), checked by **Auto-review** against your **Custom Rules** | `custom.rs`, `tools.rs`, `conversation.ts` |
| Act | Background monitoring stays strictly **read-only**; every mutating, external, credentialed, or high-impact step honours your 4-tier authority rules and requires confirmation when gated; **Emergency Stop** halts everything; sandboxed execution isolates untrusted scripts/web workflows | `computer.rs`, `nexonic-permissions`, `background.rs` |
| Execute Parallel Work | Nexo stays the **one and only assistant and persona** while breaking large multi-part goals into bounded, least-privilege background tasks (file reading, web research, code checks, scheduled watchers) and merging progress cleanly in **Activity View** | Phase L runtime (`background.rs` / coordinator) |
| Learn | With your consent: lasting facts, event-driven triggers, routines, speaking style and reusable skills, each proposed for your approval | `learn.rs`, `skills.rs`, `personalize.rs` |

There is no demo data, mock reply or simulated progress anywhere in the app: empty states say so honestly, the core animates only from real state (voice levels, thinking, speaking, actions awaiting approval), and test doubles exist only inside automated tests. Without a model chosen, the assistant says it needs a brain rather than pretending.

## Goals

| Goal | What it means | How we measure it |
|---|---|---|
| **Most capable** | Nexo plans, remembers, sees (with permission), speaks, acts on the computer with confirmation, runs always-on read-only monitoring & background workflows, and learns the user's preferences. | Evaluation suite (`docs/EVALUATION.md`), task success on multi-step workflows, recall accuracy. |
| **Easy to use** | Voice-first and type-anywhere; one obvious next action on every screen; sensible defaults; no setup required to start talking. | Time from first launch to first useful answer; onboarding completion; zero dead-end screens. |
| **Runs on any device** | **macOS first** (Apple Silicon, built and tested on a MacBook Pro M5), then **Android** and **Windows**, then Linux; from 4 GB laptops and phones to Apple Silicon workstations. Features degrade gracefully, never break. | CI builds and tests per platform; RAM tiers in `docs/WINDOWS_ROADMAP.md`. |
| **API or local model** | Works fully offline with the on-device `Qwen3.5 2B` model (bundled on Mac; one-time verified download on Windows and Linux via `M59`; Ollama / LM Studio planned) **or** with the user's own API key (OpenAI, Anthropic, Google Gemini, DeepSeek, OpenRouter). Automatic fallback between them. | `nexonic-model-router` routing tests; offline-only test runs. |
| **Private by default** | Memory encrypted on the device; nothing leaves the computer unless the user chooses a cloud model; every sensitive capability is permission-gated and auditable. | Permission audit log, secret scans, memory isolation tests. |

## Product principles

1. **One Nexo only.** A single identity, persona, voice, and memory across every window and device surface — never multiple competing bots or exposed sub-agents.
2. **Real, never simulated.** No fake progress, timers or mock data presented as real. Unbuilt features are labelled honestly.
3. **User in control.** Actions on the computer need confirmation; Emergency Stop always works; **Auto-review + Custom Rules** enforce hard non-overridable safety gates; memories can be reviewed, corrected, exported and forgotten.
4. **Brand-consistent, calm and alive.** Nexonic Technologies palette (navy, indigo→violet, signal orange), interactive but restrained motion that respects Reduce Motion (see `docs/DESIGN_SYSTEM.md`).
5. **Mac first, then everywhere.** Ship a polished Mac build before porting. **Cross-platform core, native edges:** Shared Rust + React for everything possible; thin per-OS helpers for microphone, screen and accessibility.
6. **Zero extra installs required.** Every customer can run Nexo out of the box with the built-in offline model (`Qwen3.5 2B`) or their own API key — no Ollama, Docker, or external companion app required; optional cloud/messaging connectors are strictly opt-in.

## Always-On Autonomous Architecture (OpenAI Dots Parity — Phase L)

To deliver every capability of modern always-on personal assistants (such as **OpenAI Dots**) while keeping Nexonic AI **local-first, encrypted on-device, offline-capable, single-persona (`Nexo` only), and free of mandatory subscriptions**, Nexo handles ongoing digital work directly inside the core app:

| Capability | Design in Nexonic AI (`Nexo`) | Advantage vs. Cloud-Only Agents |
|---|---|---|
| **1. Always-On Background Worker & Event Triggers** | Persistent background runner (`background.rs`) monitors **schedules AND real events** (folder/file changes, RSS/web diffs, deadline countdowns, calendar/inbox alerts) and executes multi-day goals in the background, waking the user only at decision points or completion. | Runs directly on the user's own device (desktop tray daemon / mobile background work) with optional cloud API mode, zero mandatory VM rental. |
| **2. Strictly Read-Only Research vs. Gated Writes** | Background triggers and proactive research loops operate in a **strict read-only sandbox** (reading approved folders, emails, calendars, feeds). Sending messages, editing files, running purchases/refunds, or deploying code transitions to explicit write-gated workflows. | Enforced locally in Rust (`nexonic-permissions`) rather than trusting remote server-side filters alone. |
| **3. Custom Rules & Preflight Auto-Review** | Users define natural-language and per-tool **Custom Rules** with 4 authority tiers: *(1) Run automatically*, *(2) Run when pre-authorized in goal prompt*, *(3) Ask before acting*, *(4) Never allow / hand back to user*. A deterministic + model **Auto-review** preflight checks every tool/action against Custom Rules before execution. Hard safety invariants (credential edits, destructive deletes, financial transactions) can **never** be relaxed by rules. | Rules live encrypted on-device (`nexonic-memory-engine`) and obey global Emergency Stop instantly. |
| **4. Sandboxed Code/Script & Headless Visual Browser (`CUA`)** | Dedicated isolated sandbox workspace (temp/worktree file scope, bounded CPU/RAM/network SSRF guards) plus an integrated headless + visual **Browser / Computer-Using (`CUA`)** mode capable of reading DOMs cleanly and performing screenshot-guided click/type/scroll web workflows without touching personal browser cookies unless explicitly authorized. | Uses local isolated browser/runtime containers on demand rather than shipping user browsing history to third-party VMs. |
| **5. Layered & Scoped Persistent Memory** | Three clean memory layers: **(a)** Core Nexo memory (`Private(Nexo)` + `Collective` + `multilingual-E5-small` semantic recall + `outcomes.log`), **(b)** Proactive stream observations caught during background read-only scans (surfaceable & editable), and **(c)** **Scoped project/goal memory spaces** that can be reset or deleted independently without disturbing core Nexo memory. | Stored in encrypted local SQLite (`XChaCha20-Poly1305` → SQLCipher in Phase K) with `never_share_with` isolation. |
| **6. Parallel Background Tasks Under One Persona** | Without ever introducing separate agents or personas to the user, **Nexo** can split heavy multi-part goals into bounded internal parallel task workers (research, codebase/document inspection, headless browser checks, scheduled watchers) that inherit strictly equal-or-narrower permissions (`never` self-escalating) and unify every result under **Nexo**. | Parallel speed with pure single-assistant (`Nexo`) simplicity. |
| **7. Live Activity View & Instant Control** | Dedicated **Activity View** panel & notification tray feed showing running background tasks, active schedules/triggers, live tool steps, pending approvals, and sign-in handoffs — with 1-click **Pause**, **Redirect**, **Inspect Trace**, or **Emergency Stop**. | Full local telemetry observability without external cloud log retention. |
| **8. Zero-Exposure Credential Vault & Auth Handoff** | Uses the existing OS vault (`keyring` → Keychain / Credential Manager / Secret Service / mobile private vault) plus scoped **autofill/1Password CLI or browser-handoff prompts** so login passwords and OAuth tokens are injected directly at runtime and **never enter LLM context or prompt weights**. | API keys and site logins stay on-device inside OS hardware-backed keystores. |
| **9. Optional Omnichannel & App Connectors (Opt-In)** | Core offline desktop/mobile app works with **zero extra accounts**, while users can optionally connect **Email & Calendar** (IMAP/SMTP, CalDAV, Gmail/Outlook OAuth), **Team Chat** (Slack, Microsoft Teams, webhook notifications with explicit workspace/channel allowlists), **Docs & Code** (local repos, GitHub, Google Drive), and **Cloud API providers / Desktop↔Mobile alerts** in Settings. | Completely optional; offline built-in `Qwen3.5 2B` requires zero third-party SaaS accounts. |

## Roadmap

| Phase | Focus | Status |
|---|---|---|
| A–E | Foundation, presence, voice, perception, memory, proactivity, learning (M01–M39) | Done (macOS) |
| F | Single-assistant consolidation around Nexo; design coverage (M41–M49) | Done |
| G | Interactive brand UI and assistant identity: motion layer (M51), brand theme + synapse background (M52), core orb + heartbeat (M53), customizable assistant label (M54), orb–ring tethers (M55) | Done (released in v0.2.0 except M54–M55; Mac hardware pass pending) |
| H | **Mac release first:** finish and verify everything on Apple Silicon (MacBook Pro M5): real-hardware UI pass, signed in-app auto-update (done, M58), Apple notarization (needs a Developer ID), performance baselines | **Now** |
| H2 | **Android:** Tauri 2 APK builds with embedded `llama.cpp` + BYOK router + encrypted SQLite + private mobile vault (`M65`), launched on `arm64-v8a` emulator, plus phone-portrait responsive UI & OS-aware hardware chip (`M66`); next: Android native voice/mic helpers & Play release signing | **In progress** |
| H3 | **Windows:** installer builds in CI with secret storage and auto-update (done, M57–M58); on-device brain by download (M59); RAM-tiered KV caps + cross-platform search & text/HTML/RTF/`.docx`/`.odt` extraction + NTFS owner-only ACLs (`M64`, `M67`); next: voice input, Windows OCR/UI Automation, PDF, Authenticode signing — see `docs/WINDOWS_ROADMAP.md` | In progress |
| H4 | **Linux:** deb + AppImage builds with Secret Service and auto-update (done, M57–M58); on-device brain by download (M59); RAM-tiered KV caps + cross-platform search & text/HTML/RTF/`.docx`/`.odt` extraction (`M64`, `M67`); next: voice input, screen reading, PDF | In progress |
| I | **Brain choice made effortless:** one-screen setup for local vs API, guided local model download, inline model presets, auto-activation on first setup, per-provider test, automatic fallback preview, and OpenRouter free-only cost guardrails | **Done (M61)** |
| J | **Stronger brain:** visible step-by-step reasoning for complex asks & multi-step `PLAN:` self-checks (`M62`), permission-gated `TOOL:` execution beyond ACTION lines (files, folders, web, calendar), outcome-informed prompt memory (`outcomes.log`), and scheduled routines with approval (`M63`) | **Done (M62–M63)** |
| K | Hardening & release: signed builds on all OSes, auto-update, encrypted-at-rest SQLCipher, accessibility audit | Planned |
| L | **Always-On Autonomous Assistant (`Nexo` — Dots Parity):** (**M68**) Full rename to **Nexo** + Cross-platform pure-Rust PDF + **Custom Rules & Auto-review authority tiers** + **Read-only background research guard**; (**M69**) **Activity View** live timeline + **event-driven triggers & persistent background watcher**; (**M70**) **Scoped/resettable project memory spaces** + proactive stream notes + bounded **parallel task workers under One Nexo**; (**M71**) **Sandboxed Browser / Visual CUA runner** + zero-exposure credential/1Password autofill handoff; (**M72**) **Opt-in Connectors & Omnichannel Relay** (Email/Calendar/Slack/Teams/GitHub/Drive + desktop↔mobile check-in sync) | **Planned (Starting M68)** |
