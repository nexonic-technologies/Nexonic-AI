# Milestones

Status: ✅ done · 🔶 in progress · ⛔ blocked · ⬜ pending

## Phase A — Development foundation
| | Milestone | Status |
|---|---|---|
| M01 | Development tooling and integrations | ✅ |
| M02 | Research, reference analysis, repository and Stark AI audits | ✅ |
| M03 | Repository initialization and security baseline | ✅ |
| M04 | Cognitive, technical, security and commercial architecture | ✅ |

## Phase B — Premium visual design
| | Milestone | Status |
|---|---|---|
| M05 | Creative direction and design coverage matrix | ✅ |
| M06 | Design system, typography, motion primitives | ✅ tokens, themes, motion levels |
| M07 | Native desktop shell and navigation | ✅ every screen is a page (sidebar, ⌘K, Visual Hub) |
| M08 | Dual and individual presence | 🔶 front-facing video Sharee and Nexa (idle, partner chat, and talking clips while speaking aloud), honest states |
| M09 | Adaptive Visual Hub | 🔶 workspaces + every-screen hub |
| M10 | Collective Intelligence neural core | 🔶 v2 motion + interaction done; real event wiring with M16 |
| M11 | Cognitive Memory and Evolution Studios | 🔶 Memory Studio done; Evolution page shows what is live and planned |
| M12 | Awareness, Activity, Computer Control interfaces | ✅ pages done; Activity runs reminders/routines, Computer Control opens apps, websites and folders |
| M13 | Voice and Personality Studios | ✅ Voice Studio; Personality Studio edits tone, humour, length, language and own words per agent |
| M14 | Floating assistants and background interface | ✅ floating Ambient window (⌘⇧Space, always on top, typing, talking, and quick context tools: screen, selection, files, Spotlight search, website, camera), menu-bar icon |
| M15 | Digital-human rendering infrastructure | 🔶 on-device talking probe (LivePortrait + JoyVASA MLX) |

**Custom avatars (owner decision 28 Nov, part of M08/M13) — 🔶 first step done 28 Nov: idle clip per character, cut out on the Mac with Apple Vision (no model download).** Settings → Avatars lets the user replace Sharee's or Nexa's video with their own. Generation stays outside the app: the user makes the clip in Google Flow (or a similar tool) by following an in-app guide with the exact steps and prompts (front-facing portrait, start frame = end frame, silent, 1080p, 9:16). The app only takes the upload, checks it (length, single frontal face, clean loop), cuts out the person, aligns the face on the stage on the Mac, shows a preview, and keeps a "Restore default" option. A consent line asks users to use only their own likeness or one they have rights to.

## Phase C — Core intelligence
| | Milestone | Status |
|---|---|---|
| M16 | Independent cognitive agent runtimes | 🔶 each agent recalls only its own and shared memory |
| M17 | OpenRouter and BYOK providers | ✅ OpenRouter router + OpenAI, Anthropic, DeepSeek own keys |
| M18 | Embedded local inference | ✅ Qwen3.5 2B inside the app (llama.cpp, Metal) |
| M19 | Multi-model routing | 🔶 fallback: chosen brain → on-device brain → other connected providers (opt-in) |
| M20 | Independent cognitive memory engines | 🔶 isolation, encrypted persistence, conversation memory with consent, recall by meaning on the Mac |
| M21 | Collective Intelligence and agent communication | 🔶 Sharee leads, Nexa listens and joins in; Collective Intelligence page |
| M22 | Confidentiality and information-flow enforcement | 🔶 storage layer done |
| M23 | Memory consolidation | 🔶 old notes folded into short notes by the on-device brain |

## Phase D — Multimodal awareness and voice (M24–M31) — 🔶 voice started
Camera, microphone, screen and app awareness, file/website context, speech recognition,
original voices, three-way voice conversations, lip synchronization.

**Voice, first step (28 Nov, owner chose "Mac voices first" and "both now").** Replies are read aloud with the Mac's own voices, and the user can talk through the dock microphone; speech is recognised on the Mac only by the bundled helper (Apple Speech framework). **Awareness, first step (28 Nov, owner approved: on demand only, cloud brains only after the user sees what is sent, camera later).** "Look at my screen" reads the window the user works in once, on the Mac, and sends only text the user approved. 28 Nov (later): selected text (Accessibility), files (Open File, Spotlight Search) and websites added, each behind its own switch. Camera added last the same day (one photo on request, text read on the Mac). 29 Nov: pictures are understood by brains that see (GPT-4o and newer, Claude, OpenRouter vision models), with the user's OK per picture; the on-device brain still reads text only. Three-way voice is in place.

**Voice, 29 Nov (owner):** the on-Mac voices (Kokoro, macOS) were removed as too robotic; Sharee and Nexa speak with their own designed ElevenLabs voices (young, English and Urdu, Eleven v4 Turbo) or OpenAI, and answer in text when offline. Next for voice: an offline voice that matches ElevenLabs (auditions in `services/voice-audition`), lip sync on the video faces.

## Phase E — Autonomy and evolution (M32–M40) — 🔶 first steps
Computer control, file search and documents, proactive advice, personality evolution,
behavioral learning, skill acquisition, mutual learning, local fine-tuning, background runtime.

**29 Nov (owner chose all four):** M32 (apps/desktop): open installed apps, http(s) websites and files/folders in the home folder, type text, press keys and click named buttons or menu items, AND run confirmed multi-step workflows (up to 8 validated steps from chat `ACTION:` sequences or saved Computer Control workflows, checking `ComputerAutomation` before each step). M34 first step (30 Nov): gated by `Capability::BackgroundReasoning`, the local background loop (30-min cooldown) or "Check in now" in Activity Center reviews open Today's Focus tasks, routines, and learned notes strictly on this Mac (`brain::local_quiet`) and surfaces up to one helpful proactive note (`proactive.items`) via Activity Center, notifications, Dock banner, and optional `ProactiveVoice`. M35-lite + suggestions: the user sets each agent's tone, humour, reply length, language and own words, and the brain on this Mac can propose gentle style adjustments in Evolution & Learning for user approval. M36: with the user's switch on, the brain on the Mac notes lasting things about the user and proposes recurring routines for Activity Center, all shown, approvable and deletable in Evolution & Learning. M37 first step (30 Nov): `Capability::AutomaticSkillAcquisition` lets the on-device brain propose reusable skills (`skills.pending`) and lets users teach, approve, toggle, or delete active skills (`skills.active`), injected by matching triggers/agent into Sharee & Nexa's instructions. M38 first step (30 Nov): Sharee and Nexa reflect on shared non-confidential turns (`Capability::InterAgentCommunication`, strictly excluding `never_share_with`) to propose mutually learned habits (`mutual.pending` -> `mutual.active`) with user approval in Evolution & Learning. M39 first step (30 Nov): Local fine-tuning prepares private ChatML & JSONL datasets from approved styles/facts/skills/mutual lessons/shared memories, runs local `llama-finetune` when present, and loads local GGUF / LoRA adapters (`LlamaLoraAdapter`) inside `crates/model-router/src/local.rs`. M40 first step (29 Nov, later): reminders and routines run whenever the app is running, also with the window closed (menu bar, Open at login), with notification banners; missed ones are listed, not run late. Autonomous drift and a fuller background runtime remain.

## Phase F — Commercial architecture and production quality (M41–M50) — ✅ M41–M50 complete
Personalization, licensing foundation, hardening, performance, design review, end-to-end tests,
packaging, DMG verification, evaluation framework, documentation and Windows roadmap.

**30 Nov (M41 personalization):** Preferred name (subtle greeting instruction in `brain::with_custom`), workspace title, header avatar initials, 4 Dark/Light/Stage accent palettes (`classic`, `aurora`, `cobalt`, `violet`), default launch workspace mode, and Core motion intensity (`off`, `minimal`, `balanced`, `cinematic`) in `Settings` and `personalize.rs`, persisted locally in encrypted SQLite.

**30 Nov (M42 licensing foundation):** Community/Individual stays free under AGPL-3.0-only with zero account or network requirement; offline Ed25519 signature verification (`ring::signature::ED25519`) validates signed `NX1` Pro/Team/Enterprise licence keys strictly on-device (`licensing.rs`), alongside encrypted local account/organization metadata, non-PII `NX-INST` install ID, edition capability matrix, and secret-free compliance bundle export in `LicensingScreen`.

**30 Nov (M43 hardening):** Enforces `0600` owner-only Unix permissions on encrypted SQLite files (`persist.rs`) and private exports/datasets (`hardening::write_private_file`), blocks SSRF/DNS/redirect access to private/loopback/link-local hosts and embedded URL credentials plus 4 MB streaming read caps (`context.rs`), scopes raw IPC `kv_get`/`kv_set` strictly to `focus`/`personality`/`routines` (`hardening.rs`), caps helper stdout at 8 MB (`see.rs`), tightens Tauri CSP (`object-src 'none'`, `frame-ancestors 'none'`, `form-action 'self'`, `base-uri 'self'`), and surfaces live posture via `Runtime hardening` in `PrivacyScreen`.

**1 Dec (M44 performance):** Measures Apple M5 16 GB release benchmarks (`Qwen3.5 2B Q4_K_M` Metal GPU `298 ms` load, `89.2 ms` first token, `~56.8 tok/s`, `multilingual-E5-small` `2.96 ms` per embedding, `Supertonic 3` ONNX `0.47×–0.81×` RTF / `~566 MB` RSS); adds dynamic turn KV-cache sizing (`turn_context_size`, cutting typical turn KV allocation from `16K` down to `2K–4K` tokens) and tuned CPU threading in `model-router`; enables SQLite `WAL` + `NORMAL` sync + 16 MB in-memory cache + `prepare_cached` in `memory-engine`; sets ONNX `GraphOptimizationLevel::All` in `supertonic.rs`; splits Vite `vendor-three` / `vendor-react` chunks and lazy-loads secondary modals & `Screens.tsx` (`index` main chunk `1,013 kB` -> `157 kB`); and eliminates per-frame vector allocations in `NeuralCore.tsx`.

**1 Dec (M45 design review):** Upgrades `StageBackdrop.tsx` to a Three.js fluid silk wave shader + 5 subtle corner intelligence wisps synced live to Dark/Light themes and all 4 accent palettes; streamlines Sharee/Nexa nameplate pills (removing idle `Standby`/`NO MODEL` badge clutter and static `PRESENT` overlays); renames the stage card tray to `Overview` with immediate popover headings, tight tray collapse, and animated enter/exit drawer transitions; fixes compact responsive header truncation at `1024px–1280px`; improves Dark/Light `--text-faint` contrast in `tokens.css` (`#7B8CA4` / `#64748B`); and aligns native `<select>` controls and `Settings` layouts across `1024×860`, `1280×800`, and `1512×945`.

**1 Dec (M46 end-to-end tests):** Adds deterministic cross-layer E2E suites covering frontend IPC contract parity (`ipc.ts` `invoke`/`call` commands vs Rust `generate_handler!`, all 20 `DESIGN_COVERAGE_MATRIX.md` screens, and theme accent token alignment), multi-step `ACTION:` workflow parsing, Urdu/English `speakable`/`takeSentences` voice streaming, routine scheduler due/miss handling, and Vite bundle budget verification via `npm test` (`Desktop` CI), plus encrypted SQLite `PersistentMemory` isolation/vector/reopen lifecycle, `ModelRouter` free-only/cooldown/context scaling, and desktop `AppState` boot/hardware/permission-isolation integration tests in Rust (`crates/*/tests/e2e_*.rs` and `apps/desktop/src-tauri/tests/e2e_desktop_lifecycle.rs`).

**1 Dec (M47 packaging & DMG verification):** Extracts repeatable macOS app + DMG release verification into `scripts/verify-dmg.sh` wired into `.github/workflows/desktop.yml` (mounts `.dmg` read-only via `hdiutil attach`, verifies deep `codesign`, `arm64` Mach-O slice, `CFBundleIdentifier` & synced `CFBundleShortVersionString`, bundled Qwen/E5 GGUF SHA-256 checksums, executable helper Info.plists & `/Applications` drop link, and emits verified `SHA256SUMS.txt`), alongside `apps/desktop/tests/e2e_packaging.test.ts` validating version/CSP/icon/script parity in CI.

**1 Dec (M48 evaluation framework):** Establishes the 5-pillar quantitative evaluation harness (`docs/EVALUATION.md`, `scripts/eval.mts` via `npm run eval`, plus `eval_suite` suites in `memory-engine`, `model-router`, and `src-tauri/src/eval.rs`), scoring companion EN/Roman Urdu routing, multi-step `ACTION:` accuracy, EN/Urdu speech sanitization & sentence splitting, routine due/miss accuracy, production bundle chunk budgets, IPC contract parity, encrypted DB throughput + 0-leak confidentiality enforcement, and dynamic KV turn savings.

**1 Dec (M49 documentation):** Brings [README.md](../README.md) up to `v0.1.4` feature parity (Sharee & Nexa dual presence, bundled Qwen3.5 2B & E5 local inference, Supertonic 3 offline human voices, `0600` encrypted SQLite + security guardrails, M44–M48 test/eval/DMG commands, and full documentation index).

**1 Dec (M50 Windows roadmap):** Publishes [docs/WINDOWS_ROADMAP.md](WINDOWS_ROADMAP.md) detailing the cross-platform reuse baseline (`React + Three.js`, Rust core crates, `Supertonic 3` CPU ONNX), Windows native adapters (Credential Manager/DPAPI vault, NTFS owner-only ACLs, DXGI + WinRT OCR, `IUIAutomation`, local `whisper.cpp`), NSIS/WiX signing CI, and memory-tiered `4 GB` / `8 GB` / `16 GB+` runtime budgets.
