# Design coverage matrix

**Status: Sharee single-agent architecture.** Tokens, components, and the centered NeuralCore dashboard composition are documented in [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).

This file maps every screen, component, interaction state, and workflow to its implementation files, backing functionality, and verification tests:

Every screen is a page of its own (sidebar, `⌘K`, or Visual Hub → Every screen). Pages show real data only; unimplemented capabilities are labelled accurately.

| No. | Environment | Implementation | Backend | Tests | Status |
|---|---|---|---|---|---|
| 01 | Sharee Presence | `App.tsx` centered `NeuralCore` stage (orb, tethers, heartbeat), live layout, Start/Stop | brain, memory, permissions, voice | contract & layout audit | ✅ page |
| 02 | Sharee Studio | `screens/Screens.tsx` `ShareeScreen` | memories_recent, brain, voice status | contract & layout audit | ✅ page |
| 03 | Conversation | Live layout (`App.tsx`), `lib/conversation.ts` | agent_reply, recall | unit tests + preview | ✅ page |
| 04 | Adaptive Visual Hub | `HubScreen` (workspaces + every screen) | — | contract & layout audit | ✅ page |
| 05 | Cognitive Memory Studio | `MemoryScreen` + `MemoryReview.tsx` inline | memory_search/correct/export, consent | Rust tests + audit | ✅ page |
| 06 | Cognitive Engine Studio | `CollectiveScreen` | brain, permissions, memory_summary | contract & layout audit | ✅ page |
| 07 | Evolution & Learning Studio | `EvolutionScreen` (learned facts, suggestions, skills, local fine-tuning) | `learn.rs`, `skills.rs`, `finetune.rs` | Rust tests + audit | ✅ page |
| 08 | Activity Center | `ActivityScreen` (reminders & routines, proactive notes, Today's Focus, session log) | `routines`, `proactive.rs`, `background.rs` | Rust & unit tests | ✅ page |
| 09 | Computer Control Center | `ComputerScreen` (apps, websites, folders, workflows) + `ActionChip` | `computer.rs` (`ComputerAutomation`), `ACTION:` lines | Rust tests + workflow tests | ✅ page |
| 10 | Environmental Awareness Center | `AwarenessScreen` | permissions, `see`/`context` helpers | contract & layout audit | ✅ page |
| 11 | Voice Studio | `VoiceSettings.tsx` inline | `voice_*`, `supertonic`, `listen_status` | Rust + unit tests | ✅ page |
| 12 | Personality Studio | `PersonalityScreen` (tone, humour, length, language, custom notes for Sharee) | kv `personality` → `custom.rs` | Rust tests + audit | ✅ page |
| 13 | Intelligence Center | `IntelligenceModal` inline | `brain_*`, OpenRouter, BYOK | Rust tests + audit | ✅ page |
| 14 | Privacy & Permissions Center | `PrivacyScreen` | `permissions`, `emergency_stop`/`resume`, `hardening` | Rust tests + audit | ✅ page |
| 15 | Ambient Assistant | `AmbientScreen` + floating window (`Ambient.tsx`, `⌘⇧Space`) | `ambient.rs` (global shortcut, always-on-top window) | unit & CI checks | ✅ page and window |
| 16 | Your World | Home stage in Your World mode | — | layout audit | ✅ page |
| 17 | Settings | `SettingsScreen` + About inline | personalization, appearance/motion, background, updates | Rust tests + audit | ✅ page |
| 18 | Customer Onboarding | `OnboardingScreen` (real setup checklist) | brain, voice, permissions, consent | layout audit | ✅ page |
| — | Interaction layer (all screens) | `lib/interact.ts`, `styles/motion.css`, `Sidebar` `.nav-ink`, `.page-shell` | — | `tests/interact.test.ts` + rendered preview | ✅ global |
| 19 | Licensing & Account | `LicensingScreen` | `licensing.rs` (`NX1` Ed25519 verification, local account, install ID) | Rust tests + layout audit | ✅ page |
