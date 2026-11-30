# Design coverage matrix

**Status: references received 26 Nov 2026** (main dashboard + UI template sheet). They are
kept locally in `design-references/` (ignored by Git) and are not published here. Tokens,
components and the dashboard composition are recorded in [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).

This file maps every screen, component, interaction state and workflow
to its implementation files, backing functionality and verification tests:

Updated 29 Nov 2026 (later): Personality editing, opening things on the Mac, the floating Ambient window and reminders/routines are built; every screen is a page of its own (sidebar, ⌘K, or Visual Hub → Every screen). Pages show real data only; features not built yet say so on the page.

| No. | Environment | Implementation | Backend | Tests | Status |
|---|---|---|---|---|---|
| 01 | Dual Presence | `App.tsx` home stage, live layout, Start/Stop | brain, memory, permissions, voice | layout audit 4 sizes × 2 themes | ✅ page · 🔶 lip sync pending |
| 02 | Individual Presence — Sharee | `screens/Screens.tsx` AgentScreen | memories_recent, brain, voice status | layout audit | ✅ page |
| 03 | Individual Presence — Nexa | AgentScreen | memories_recent, brain, voice, InterAgentCommunication | layout audit | ✅ page |
| 04 | Three-Way Group Conversation | live layout (`App.tsx`), `lib/conversation.ts` | agent_reply, recall | unit tests + preview | ✅ page |
| 05 | Adaptive Visual Hub | HubScreen (workspaces + every screen) | — | layout audit | ✅ page |
| 06 | Cognitive Memory Studio | MemoryScreen + `MemoryReview.tsx` inline | memory_search/correct/export, consent | Rust tests + audit | ✅ page |
| 07 | Collective Intelligence Studio | CollectiveScreen | brain, permissions, memory_summary | layout audit | ✅ page · Action node live (opens things on request) |
| 08 | Evolution & Learning Studio | EvolutionScreen (what they learned about you, learning today, plan) | `learn.rs` (learn_note, learned_list, learned_forget), memory consent | Rust tests + audit | ✅ page · behavioural learning started (M36) · 🔶 M35, M37–M39 |
| 09 | Activity Center | ActivityScreen (reminders & routines, Today's Focus, session log) | kv `routines`, `lib/routines.ts` scheduler | unit checks + layout audit | ✅ page · reminders and routines run while the app is open · 🔶 background runtime (M40) |
| 10 | Computer Control Center | ComputerScreen (open apps, websites, folders) + ActionChip in the conversation | `computer_apps`, `computer_open` (ComputerAutomation), ACTION lines | Rust tests (app match, link and home-folder checks) + audit | ✅ page · opening, typing, keys and clicks work (each confirmed) · 🔶 multi-step workflows (M32 later) |
| 11 | Environmental Awareness Center | AwarenessScreen | permissions, see/context helpers | layout audit | ✅ page |
| 12 | Voice Studio | `VoiceSettings.tsx` inline | voice_*, listen_status | layout audit | ✅ page |
| 13 | Personality Studio | PersonalityScreen (tone, humour, reply length, language, own words per agent) | kv `personality` → `custom.rs` adds it to the system prompt | Rust tests + audit | ✅ page · 🔶 self-evolving personality (M35) |
| 14 | Intelligence Center | IntelligenceModal inline | brain_* | layout audit | ✅ page |
| 15 | Privacy & Permissions Center | PrivacyScreen | permissions, emergency_stop/resume | layout audit | ✅ page |
| 16 | Ambient Assistant | AmbientScreen + floating window (`Ambient.tsx`, ⌘⇧Space) | `ambient.rs` (global shortcut, always-on-top window) | audit of the window page; macOS CI compile | ✅ page and window (typing and talking) · menu-bar icon |
| 17 | Your World | home stage in the Your World mode | — | layout audit | ✅ page |
| 18 | Settings | SettingsScreen + About inline | check_updates, avatars | layout audit | ✅ page |
| 19 | Customer Onboarding | OnboardingScreen (real setup checklist) | brain, voice, permissions, consent, avatars | layout audit | ✅ page |
| 20 | Licensing & Account | LicensingScreen | `licensing.rs` (`licensing_status`, offline Ed25519 `NX1` key activation, local org account, install ID, diagnostic JSON export) | Rust tests + layout audit | ✅ page · offline licensing & local account foundation live (M42) |
