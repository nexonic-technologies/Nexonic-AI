# Milestones

Roadmap and completed milestones for Nexonic AI (`Nexo` sole-persona architecture).

## Phase A — Foundation & Permissions
- **M01–M05:** Workspace layout (Rust crates + Tauri 2 + React/Vite), `nexonic-permissions` capability gate, dual-domain memory schema (`Private(Nexo)` and `Collective`), and `nexonic-model-router` local/cloud routing.

## Phase B — Nexo Presence, Voice & Perception
- **M08 — Nexo presence:** Unified 3D `NeuralCore` stage with orbiting `--core` and `--core-glow` telemetry bands, live `NEXO` status pill, and single-assistant sidebar/dashboard chrome.
- **M10 — Offline voice:** Bundled Supertonic 3 ONNX synthesis (`M4` preset) driving acoustic envelope telemetry on `Nexo`.
- **M11 — Speech input:** Native macOS `nexonic-listen` helper + local `whisper.cpp` transcription.
- **M12 — Screen awareness:** Permission-gated `nexonic-see` window & Vision OCR capture.
- **M14 — Ambient window:** Floating compact `Nexo` assistant (`?ambient=1`) with live context attachment pills and direct action execution.
- **M16 — Context actions:** Safe app launch, clipboard helpers, and file/folder context workflows gated by explicit permission prompts.

## Phase C — Cognitive Engine & Memory
- **M20–M21 — Nexo cognitive engine:** Streaming local/cloud reasoning in `brain.rs`, structured recall in `recall.rs`, and unified single-assistant memory search/export.
- **M25 — Guardrails:** Explicit `never_share_with` filtering, permission audit logs, and transparent policy controls.

## Phase D & E — Adaptation & Proactivity
- **M34 — Proactive advice & check-ins:** Focus-aware nudges and scheduled reminders triggered by `proactive.rs`.
- **M35–M39 — Adaptive learning & routines:** Single-assistant feedback loop (`learn.rs`, `personalize.rs`) tuning `Nexo`'s tone, formatting, and recurring automations without multi-agent cross-talk.

## Phase F — Polish & Single-Assistant Architecture
- **M41–M45 — Centered Nexo dashboard:** Removed multi-character portrait assets, clips, avatars modal, and mutual-learning overhead; centered `NeuralCore` on the primary stage with clean `NEXO` telemetry controls.
- **M46 — 19 design coverage screens:** Realigned [DESIGN_COVERAGE_MATRIX.md](./DESIGN_COVERAGE_MATRIX.md) and desktop screens `01`–`19` (`Nexo Studio`, `Personality`, `Memory`, `Observability`, etc.) to `Nexo`.
- **M48–M49 — Single-assistant consolidation:** Clean Rust, TypeScript, helper, CI, and documentation alignment around `Nexo` as the sole autonomous intelligence.

## Phase G — Interactive Brand UI & Assistant Identity
- **M51 — Interactive motion UI:** Delegated pointer engine (`lib/interact.ts`) and `styles/motion.css`: page blur-rise transitions, staggered card cascades, 3D tilt + glare surfaces, magnetic controls, press ripples, cursor aurora, springing sidebar marker, expanding glass rail, orbiting gradient rings; all scaled by the motion-intensity setting and Reduce Motion.
- **M52 — Nexonic brand theme & polish:** Default palette now matches nexonictechnologies.com (navy `#0A0E24`, indigo `#4F46E5` → violet `#8B5CF6`, signal orange `#F97316`; original Cyan & Amber kept as an option), interactive `NeuralField` synapse background on every page (cursor-lit nodes, click pulse waves, travelling orange signals), real toggle switches, glass cards, roomier page layout, Settings grid fix, brand-tinted buttons, and a screen-by-screen alignment audit at 1440×900 and 1180×760 in Dark and Light.
- **M53 — Core orb & heartbeat:** Dotted, depth-shaded orb in the centre of the core that changes shape with Nexo's real state (sway, ripple, voice pulse, work spiral, cube while an action awaits approval) and a lub-dub heartbeat through the whole core during voice and text chat; name badge removed from the stage.
- **M54 — Custom display label:** `assistantName` in personalization (default `Nexo`, validated, encrypted on the device); Nexo can display a user-picked label while internal id stays `nexo`. Brain pipeline documented in the Master Plan (no demo data anywhere).
- **M55 — One living core:** synapse tethers between the orb and the ring (state-driven signal direction, cursor-lit, heartbeat flashes); the orb tilts with the ring and looks toward the cursor.

## Phase H — Release on every desktop
- **M57 — Windows & Linux builds:** cross-platform secret storage (Keychain / Credential Manager / Secret Service via `keyring`), per-OS opening of links, files and folders, CI builds of the Windows installer (NSIS, MSI) and Linux packages (deb, AppImage) attached to every release.
- **M58 — Signed auto-update:** `tauri-plugin-updater` on macOS, Windows and Linux; releases publish signed update packages and `latest.json`; the app checks shortly after launch and every 6 hours, shows an "Update now / Later" prompt with release notes and install progress, and offers **Check for Updates…** in the menu-bar/tray menu and in About.
- **M59 — On-device brain everywhere:** llama.cpp built on every OS (Metal on Apple Silicon, CPU on Windows and Linux); Windows/Linux download the pinned Qwen3.5 2B on demand (size + SHA-256 verified, progress shown, damaged copies replaced) from the Intelligence panel.
- **M60 — Google Gemini BYOK, Intelligence copy & audit sync:** Added Google Gemini (`gemini-2.5-flash`, OpenAI-compatible + vision images) to `nexonic-model-router`, cleaned OS-neutral credential-vault/device copy in the desktop Intelligence/Memory/Privacy/Licensing panels, enabled `--features local` tests on Windows in Rust CI, and reconciled all project documentation (`M57`–`M60`, badge removal, 5 palettes, `keyring`).
- **M64 — Low-RAM KV tiers & cross-platform file search/extraction:** Added hardware-aware `memory_tier` (`2K` KV + cloud free-pool guidance `< 6 GB`, `4K` CPU / `8K` Metal on `8 GB`, `8K` CPU / `16K` Metal on `16 GB+`) surfaced in `Intelligence`, plus pure-Rust home-folder document search (`search_home_files`) and text/Markdown/CSV/JSON/YAML/XML/HTML/RTF extraction (`extract_document_text`) for Windows and Linux.
- **M65 — Android foundation & APK build (Phase H2):** Guarded desktop-only Tauri plugins (`tray-icon`, global shortcuts, autostart, desktop updater, desktop `keyring`, desktop ONNX runtime) for mobile targets, added app-private `0600` vault storage (`keychain::init_vault_dir`), exported `#[cfg_attr(mobile, tauri::mobile_entry_point)]`, initialized `tauri android init` (`NDK 27.2.12479018`), and built & smoke-launched a 27 MB `aarch64` APK with embedded `llama.cpp` + BYOK router on `arm64-v8a` emulator (portrait mobile CSS pass, native Android voice/mic & release signing next).
- **M66 — Mobile portrait responsive layout & OS-aware hardware chip:** Added `systemChip.ts` (`isAppleOs`, `chipShort`, `systemTooltip`) so Apple glyphs render only on macOS while Android/Windows/Linux show an IC badge and OS/CPU label, scoped the hover-expanding desktop sidebar to `min-width: 761px`, and added `@media (max-width: 760px)` bottom navigation + compact portrait header/voice-console/live-chat responsive rules (`app.css`, `screens.css`).
- **M67 — Pure-Rust `.docx`/`.odt` extraction, Windows NTFS ACLs, modal a11y & Android NDK CI:** Added ZIP+XML extraction (`flate2` + `quick-xml`) for Word `.docx` (`word/document.xml`) and OpenDocument `.odt` (`content.xml`) across all OSes (`context.rs`), Windows NTFS owner-only DACL enforcement via `icacls` in `persist.rs` (`hardening.rs` OS-aware vault note), `aria-modal="true"` + `Escape` close handling across modal dialogs (`e2e_a11y_modals.test.ts`), and an `Android (NDK clippy)` CI job in `.github/workflows/rust.yml`.
- **M68 — Phase L Step 1 (Pure-Rust PDF + 4-Tier Custom Rules & Auto-Review + Read-Only Background Guard):** Standardized sole assistant persona on **Nexo**, added cross-platform pure-Rust `.pdf` text extraction (`FlateDecode` + literal/hex/UTF-16BE streams in `context.rs`), enforced 4-tier `AuthorityTier` + `ExecutionMode::BackgroundReadOnly` + non-overridable high-impact invariants in `nexonic-permissions`, implemented encrypted `rules.rs` (`rules_state/add/toggle/set_tier/delete/set_notes/preflight`) wired into `tools.rs`, `proactive.rs`, `brain.rs`, `ToolChip`, and the **Custom Rules & Auto-review** card in `PrivacyScreen`.
- **M69 — Phase L Step 2 (Persistent Interactive Nexo Desktop Mascot & Access Boundaries):** Added an always-on-top, transparent **Nexo Mascot** overlay (`mascot.rs` + `NexoMascot.tsx` + `?mascot=1`) that activates automatically when the main window minimizes or hides to the background tray, carries Nexo's full local/cloud brain, voice, memory, M68 Custom Rules, and screen/browser context tools, adds 6 interactive hit zones, cursor/opt-in local camera gaze tracking, speech tips & fun mini-activities (cookies, bubbles, jetpack/plane ride, dance), and exposes granular Mascot access toggles inside Ambient & Privacy screens plus an interactive browser preview.

## Phase I — Brain choice made effortless
- **M61 — One-screen guided Brain setup (`Intelligence`):** Active brain readiness/privacy/vision summary banner with 1-click guided CTA (download or Cloud APIs), category tabs (`All brains`, `On-device`, `Cloud APIs`), inline model preset pills, auto-activation when saving a key or finishing a local download while unready, inline OpenRouter free-only cost guard toggle, per-provider live verification (`brain_test_provider`), and live fallback chain preview.

## Phase J — Stronger brain (`Done`)
- **M62 — Visible step-by-step reasoning & planning self-checks:** Adaptive complexity detection (`is_complex_ask`) unlocks Qwen3.5 `<think>...</think>` reasoning on complex asks (`chatml_prompt_for`), extracts `reasoning_content` / Anthropic `thinking_delta` streams in `cloud.rs`, cleanly isolates `<think>` and `PLAN:` checklist steps from spoken/TTS text (`splitReply`), renders a collapsible **Reasoning & self-check** trace and numbered plan list in the conversation panel, and exposes `brain_set_reasoning` in Intelligence.
- **M63 — Tool use (`files`, `web`, `calendar`), outcome memory & routine approvals:** Added `tools.rs` (`tool_run` for `read_file`, `list_folder`, `fetch_web`, and macOS `calendar`; `outcome_record`/`outcome_list` ring buffer in `outcomes.log` feeding recent action/tool outcomes into `with_custom`), parsed `TOOL:` directives into interactive `ToolChip` confirmation + **"Continue with result"** follow-up inside `CollabPanel`, and added `requireApproval` per-routine approval prompts in `ActivityScreen` & `fireRoutine`.

## Next phases (see [MASTER_PLAN.md](MASTER_PLAN.md))
- **Phase H — Mac release first:** real Apple Silicon M5 helper builds verified (`scripts/build-helpers.sh`); remaining: interactive WKWebView manual pass and Developer ID notarization (needs Developer ID).
- **Phase H2/H3/H4 — Android, Windows, Linux:** native mic & screen helpers; RAM-tiered local models (`4–8 GB`); Authenticode signing; Android Tauri mobile build.
- **Phase K — Hardening & release:** signed builds on all OSes, SQLCipher at rest, accessibility audit.
- **Phase L — Always-On Autonomous Assistant (`Nexo` — Dots Parity, M68–M72):** Full rename to **Nexo** (`M68`), Custom Rules & Auto-review preflight (4 authority tiers, strictly read-only background research), live **Activity View** & event-driven triggers, scoped/resettable project memory + proactive stream notes, bounded parallel background task workers under **One Nexo** (zero exposed agents/personas), sandboxed Browser/`CUA` + zero-exposure credential/1Password autofill handoff, and opt-in connectors (Email/Calendar/Slack/Teams/GitHub/Drive) while keeping 100% offline zero-install defaults. See [MASTER_PLAN.md](MASTER_PLAN.md).
