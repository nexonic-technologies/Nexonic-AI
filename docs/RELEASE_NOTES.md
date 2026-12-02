# Release Notes

## Unreleased — Core Single-Agent Architecture
- **One autonomous agent (`Core`):** Consolidated Nexonic AI around **Core** as the single primary intelligence across Rust (`nexonic-permissions`, `nexonic-memory-engine`, `brain.rs`, `recall.rs`, `proactive.rs`, `learn.rs`), React UI, and native helpers.
- **Redesigned live dashboard:** Centered the interactive 3D `NeuralCore` on the main stage with orbiting `--core` / `--core-glow` bands, added the live `CORE` telemetry pill, and updated the Ambient Assistant (`?ambient=1`) badge for `Core`.
- **Streamlined Voice & Personality:** Standardized offline Supertonic 3 ONNX voice synthesis on `Core`'s calibrated `M4` preset with OS fallback and unified personality/routine tuning.
- **Updated 19-screen matrix:** Rebuilt screen `02` as **Core Studio** and aligned screens `01`–`19` and [DESIGN_COVERAGE_MATRIX.md](./DESIGN_COVERAGE_MATRIX.md) with single-agent workflows.
- **Removed multi-character overhead:** Deleted legacy character portraits, video loops, live-face canvases, avatar modals/services, mutual-learning commands, and deprecated avatar CI workflows.
