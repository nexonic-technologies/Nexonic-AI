# Milestones

Roadmap and completed milestones for Nexonic AI (`Core` single-agent architecture).

## Phase A — Foundation & Permissions
- **M01–M05:** Workspace layout (Rust crates + Tauri 2 + React/Vite), `nexonic-permissions` capability gate, dual-domain memory schema (`Private(Core)` and `Collective`), and `nexonic-model-router` local/cloud routing.

## Phase B — Core Presence, Voice & Perception
- **M08 — Core presence:** Unified 3D `NeuralCore` stage with orbiting `--core` and `--core-glow` telemetry bands, live `CORE` status pill, and single-agent sidebar/dashboard chrome.
- **M10 — Offline voice:** Bundled Supertonic 3 ONNX synthesis (`M4` preset) driving acoustic envelope telemetry on `Core`.
- **M11 — Speech input:** Native macOS `nexonic-listen` helper + local `whisper.cpp` transcription.
- **M12 — Screen awareness:** Permission-gated `nexonic-see` window & Vision OCR capture.
- **M14 — Ambient window:** Floating compact `Core` assistant (`?ambient=1`) with live context attachment pills and direct action execution.
- **M16 — Context actions:** Safe app launch, clipboard helpers, and file/folder context workflows gated by explicit permission prompts.

## Phase C — Cognitive Engine & Memory
- **M20–M21 — Core cognitive engine:** Streaming local/cloud reasoning in `brain.rs`, structured recall in `recall.rs`, and unified single-agent memory search/export.
- **M25 — Guardrails:** Explicit `never_share_with` filtering, permission audit logs, and transparent policy controls.

## Phase D & E — Adaptation & Proactivity
- **M34 — Proactive advice & check-ins:** Focus-aware nudges and scheduled reminders triggered by `proactive.rs`.
- **M35–M39 — Adaptive learning & routines:** Single-agent feedback loop (`learn.rs`, `personalize.rs`) tuning `Core`'s tone, formatting, and recurring automations without multi-agent cross-talk.

## Phase F — Polish & Single-Agent Architecture
- **M41–M45 — Centered Core dashboard:** Removed multi-character portrait assets, clips, avatars modal, and mutual-learning overhead; centered `NeuralCore` on the primary stage with clean `CORE` telemetry controls.
- **M46 — 19 design coverage screens:** Realigned [DESIGN_COVERAGE_MATRIX.md](./DESIGN_COVERAGE_MATRIX.md) and desktop screens `01`–`19` (`Core Studio`, `Personality`, `Memory`, `Observability`, etc.) to `Core`.
- **M48–M49 — Single-agent consolidation:** Clean Rust, TypeScript, helper, CI, and documentation alignment around `Core` as the sole autonomous intelligence.
