# Design coverage matrix

**Status: references received 26 Nov 2026** (main dashboard + UI template sheet). They are
kept locally in `design-references/` (ignored by Git) and are not published here. Tokens,
components and the dashboard composition are recorded in [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).

This file maps every screen, component, interaction state and workflow
to its implementation files, backing functionality and verification tests:

Updated 29 Nov 2026: every screen is a page of its own (sidebar, ⌘K, or Visual Hub → Every screen). Pages show real data only; features not built yet say so on the page.

| No. | Environment | Implementation | Backend | Tests | Status |
|---|---|---|---|---|---|
| 01 | Dual Presence | `App.tsx` home stage, live layout, Start/Stop | brain, memory, permissions, voice | layout audit 4 sizes × 2 themes | ✅ page · 🔶 lip sync pending |
| 02 | Individual Presence — Sharee | `screens/Screens.tsx` AgentScreen | memories_recent, brain, voice status | layout audit | ✅ page |
| 03 | Individual Presence — Nexa | AgentScreen | memories_recent, brain, voice, InterAgentCommunication | layout audit | ✅ page |
| 04 | Three-Way Group Conversation | live layout (`App.tsx`), `lib/conversation.ts` | agent_reply, recall | unit tests + preview | ✅ page |
| 05 | Adaptive Visual Hub | HubScreen (workspaces + every screen) | — | layout audit | ✅ page |
| 06 | Cognitive Memory Studio | MemoryScreen + `MemoryReview.tsx` inline | memory_search/correct/export, consent | Rust tests + audit | ✅ page |
| 07 | Collective Intelligence Studio | CollectiveScreen | brain, permissions, memory_summary | layout audit | ✅ page · 🔶 Action node planned (M32) |
| 08 | Evolution & Learning Studio | EvolutionScreen | memory consent | layout audit | 🔶 page · learning features M35–M39 planned |
| 09 | Activity Center | ActivityScreen (Today's Focus + session log) | kv focus | layout audit | ✅ page · 🔶 automation planned (M32/M40) |
| 10 | Computer Control Center | ComputerScreen | context_* commands, permissions | layout audit | 🔶 page · control of the Mac planned (M32) |
| 11 | Environmental Awareness Center | AwarenessScreen | permissions, see/context helpers | layout audit | ✅ page |
| 12 | Voice Studio | `VoiceSettings.tsx` inline | voice_*, listen_status | layout audit | ✅ page |
| 13 | Personality Studio | PersonalityScreen | InterAgentCommunication | layout audit | 🔶 page · editing personalities planned (M35) |
| 14 | Intelligence Center | IntelligenceModal inline | brain_* | layout audit | ✅ page |
| 15 | Privacy & Permissions Center | PrivacyScreen | permissions, emergency_stop/resume | layout audit | ✅ page |
| 16 | Ambient Assistant | AmbientScreen | — | layout audit | 🔶 page · floating assistant planned (M14) |
| 17 | Your World | home stage in the Your World mode | — | layout audit | ✅ page |
| 18 | Settings | SettingsScreen + About inline | check_updates, avatars | layout audit | ✅ page |
| 19 | Customer Onboarding | OnboardingScreen (real setup checklist) | brain, voice, permissions, consent, avatars | layout audit | ✅ page |
| 20 | Licensing & Account | LicensingScreen | system_info | layout audit | ✅ page · 🔶 accounts/licensing for teams planned (M42) |
