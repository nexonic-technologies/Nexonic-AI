# Design coverage matrix

**Status: Nexo single-persona architecture.** Tokens, components, and the centered NeuralCore dashboard composition are documented in [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).

This file maps every screen, component, interaction state, and workflow to its implementation files, backing functionality, and verification tests:

Every screen is a page of its own (sidebar, `⌘K`, or Visual Hub → Every screen). Pages show real data only; unimplemented capabilities are labelled accurately.

| No. | Environment | Implementation | Backend | Tests | Status |
|---|---|---|---|---|---|
| 01 | Nexo Presence | `App.tsx` centered `NeuralCore` stage (orb, tethers, heartbeat), live layout, Start/Stop | brain, memory, permissions, voice | contract & layout audit | ✅ page |
| 02 | Nexo Studio | `screens/Screens.tsx` `NexoScreen` | memories_recent, brain, voice status | contract & layout audit | ✅ page |
| 03 | Conversation | Live layout (`App.tsx`), `lib/conversation.ts`, `ActionChip` | `agent_reply`, `recall`, `tools.rs`, `<think>`/`PLAN:` | `eval` + `e2e_reasoning_tools` | ✅ page |
| 04 | Adaptive Visual Hub | `HubScreen` (workspaces + every screen) | — | contract & layout audit | ✅ page |
| 05 | Memory Studio | `MemoryScreen` + `MemoryReview.tsx` inline (spaces & stream) | `memory_*`, `spaces_*`, `stream_*`, `NXDBV1` vault | Rust tests + audit | ✅ page |
| 06 | Cognitive Engine Studio | `CollectiveScreen` | brain, permissions, memory_summary | contract & layout audit | ✅ page |
| 07 | Evolution & Learning Studio | `EvolutionScreen` (learned facts, suggestions, skills, local fine-tuning) | `learn.rs`, `skills.rs`, `finetune.rs` | Rust tests + audit | ✅ page |
| 08 | Activity Center | `ActivityScreen` (routines, triggers, timeline, proactive, parallel tasks, Focus) | `routines`, `triggers.rs`, `parallel.rs`, `proactive.rs`, `background.rs` | `activity.test.ts` + Rust tests | ✅ page |
| 09 | Computer Control | `ComputerScreen` (apps, websites, folders, workflows, `WebCard`) + `ActionChip` | `computer.rs` (`ComputerAutomation`), `hands.rs`, `web.rs`, `ACTION:` | `e2e_cua_connectors` + Rust tests | ✅ page |
| 10 | Environmental Awareness Center | `AwarenessScreen` | permissions, `see`/`context` helpers | contract & layout audit | ✅ page |
| 11 | Voice Studio | `VoiceSettings.tsx` inline | `voice_*`, `supertonic`, `listen_status` | Rust + unit tests | ✅ page |
| 12 | Personality Studio | `PersonalityScreen` (tone, humour, length, language, custom notes for Nexo) | kv `personality` → `custom.rs` | Rust tests + audit | ✅ page |
| 13 | Intelligence Center | `IntelligenceModal` inline (`LocalRuntimesPanel`) | `brain_*`, `runtimes.rs` (`Ollama`/`LM Studio`), OpenRouter, BYOK | `e2e_local_runtimes` + Rust tests | ✅ page |
| 14 | Privacy & Permissions | `PrivacyScreen` (`Custom Rules & Auto-review`, `ReleaseAuditCard`) | `permissions`, `rules.rs`, `emergency_stop`/`resume`, `hardening` | `e2e_release_audit` + Rust tests | ✅ page |
| 15 | Ambient Assistant | `AmbientScreen` (`Nexo Mascot` boundary controls) + floating window (`Ambient.tsx`, `NexoMascot.tsx`) | `ambient.rs`, `mascot.rs` | `e2e_ambient_context` + `e2e_mascot` | ✅ page and window |
| 16 | Your World | Home stage in Your World mode | — | layout audit | ✅ page |
| 17 | Settings | `SettingsScreen` (`PhoneCard`, `EmailAccountCard`, `CalendarCard`, `McpCard`) + About inline | `personalize`, `calendars.rs`, `mcp.rs`, theme/palettes, `background`, `updater` | `e2e_palettes` + `e2e_cua_connectors` | ✅ page |
| 18 | Customer Onboarding | `OnboardingScreen` (real setup checklist) | brain, voice, permissions, consent | layout audit | ✅ page |
| — | Interaction layer (all screens) | `lib/interact.ts`, `styles/motion.css`, `Sidebar` `.nav-ink`, `.page-shell` | — | `tests/interact.test.ts` + rendered preview | ✅ global |
| 19 | Licensing & Account | `LicensingScreen` | `licensing.rs` (`NX1` Ed25519 verification, local account, install ID) | Rust tests + layout audit | ✅ page |
