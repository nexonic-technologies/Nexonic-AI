# Design system

Source: the owner's two reference designs (main dashboard, UI template sheet), received
26 Nov 2026. The references are kept locally and are not published in this repository.
Product branding is **Nexonic AI** everywhere (the references still say "Personal AI").

These are starting tokens. Contrast and real rendering on the target display decide the
final values; every change is recorded here.

## Color — dark theme

| Token | Value | Use |
|---|---|---|
| `bg.primary` | `#0B0F14` | App background |
| `surface` | `#111827` | Sidebar, panels |
| `surface.elevated` | `#1E293B` | Raised panels, popovers |
| `surface.card` | `#2A3342` | Cards, list rows |
| `accent.sharee` | `#00DEC6` | Sharee: cyan / turquoise light, selection, waveform |
| `accent.nexa` | `#FFB568` | Nexa: amber / copper light, waveform |
| `info` | `#3B82F6` | Informational |
| `error` | `#EF4444` | Errors |
| `success` | `#10B981` | Active / online / completed |
| `intelligence` | `#A78BFA` | Collective Intelligence, learning, AI brand |

## Color — light theme (designed separately, not an inversion)

| Token | Value |
|---|---|
| `bg.primary` | `#F8FAFC` |
| `surface` | `#FFFFFF` |
| `surface.card` | `#EEF2F7` |
| `border` | `#E2E8F0` |
| `accent.sharee` | `#0EA5E9` |
| `accent.nexa` | `#F59E0B` |
| `info` | `#3B82F6` |
| `error` | `#EF4444` |
| `success` | `#22C55E` |
| `intelligence` | `#8B5CF6` |

## Typography

Three OFL families, one system:

| Role | Family | Used for |
|---|---|---|
| Display | **Sora** | brand wordmark, agent names, headings, panel titles, core label |
| Text | **Geist** | navigation, body copy, buttons, inputs |
| System | **Geist Mono** | statuses, counts, timestamps, keys, pills (tabular figures) |

| Style | Spec |
|---|---|
| Brand | Sora 700 25px, +0.06em; subline Geist Mono 9.5px, +0.32em |
| Agent name | Sora 600 34px (30px on short screens), +0.16em, uppercase |
| Window title | Sora 500 18px |
| Panel title | Sora 500 16px, −0.012em |
| Core label | Sora 500 14px, +0.22em, uppercase |
| Body / nav | Geist 14–15px; supporting 12px muted |
| Meta / status | Geist Mono 10–11px, uppercase, +0.06–0.14em |

**Motion typography:** letter reveals (rise from blur, staggered), a light wave across the agent
names every few seconds, decoding text for system labels, rolling transitions for statuses and
dock hints, animated counters. All disabled by `prefers-reduced-motion`.

**Layout check:** verified at 1280×800, 1512×945, 1728×1080 and 1920×1080 — no overlaps, clipped
text or page overflow (automated check in the review script).

## Spacing, grid, radius

- 8-point system: 4, 8, 12, 16, 24, 32, 48, 64.
- 12-column layout grid, max content width 1920 px.
- Radii: 8 (controls), 12 (cards), 16 (panels), 24 (dock, hero surfaces).

## Components (from the template sheet)

- Buttons: primary (accent outline + glow on focus), secondary, ghost, icon (mic, play).
- Inputs: search with ⌘K hint, conversation input with mic, model selector.
- Controls: toggle, checkbox, radio, slider, waveform.
- Status tags: Active, Analyzing, Learning, Online, Offline, Beta.
- Cards and panels: card with title/description, progress card, stat tiles (Tasks, Memory).
- Lists: file item with menu, agent item with presence.
- Visual/data: AI core orb, voice waveform, thinking indicator, loading ring, line/bar charts,
  radial progress, radar chart, memory knowledge graph, task-flow diagram.
- Avatars with presence: Online, Thinking, Speaking, Idle, Offline.

## Interaction states

Listening · Speaking · Thinking · Executing · Learning · Completed · Attention · Error —
each driven by a real application event (see the state machine planned for M31), never
by a timer.

## Main dashboard composition (reference 1)

- **Header:** window controls, Nexonic AI wordmark, "My Intelligence Environment" with the
  tagline, global search (⌘K), notifications, profile.
- **Left navigation:** Presence, Visual Hub, Memory, Evolution, Activity, Computer Control,
  Intelligence, Settings; local-system card (chip, core version, running state —
  **detected at runtime, never hardcoded**); agent availability switcher ("Both Online").
- **Centre stage:** Sharee left (cyan light), Nexa right (amber light), Collective
  Intelligence core in the middle with six nodes: Reasoning, Memory, Learning, Perception,
  Planning, Action. Each agent shows name, presence state, mic control and live waveform.
- **Mode bar:** Your World, Collaborate, Analyze, Create, Automate.
- **Panels:** Today's Focus, Agent Collaboration, Recent Memory Events, Awareness & System.
- **Dock:** "Talk to Sharee, Nexa, or both…" input with voice, plus Open File, Search,
  Create, Automate.

## Key workflow (blueprint)

User Interaction → Perception → Reasoning → Collaboration → Action → Learning →
Personalized Outcome.

## Motion

Reference: the owner's motion clip (torus of flowing filaments with a sweeping rim band), adapted
into an original two-band design. Rules:

- **Core:** tumbling torus of streamlines; energy pulses travel along filaments; a cyan (Sharee)
  and an amber (Nexa) band orbit in opposite phase and raise rim spikes; the torus leans toward
  the cursor; hovering a node steers the bands to its sector. `activity` from real events speeds
  flow and widens the bands. Budgets per motion level (Off / Minimal / Balanced / Cinematic).
- **Entrance:** header → navigation → core scales in → portraits slide in → nodes → mode bar →
  panels → dock (≈1 s total).
- **Cursor:** portrait and aura parallax, core-label drift, light that follows the cursor on panels,
  navigation and quick actions.
- **Feedback:** sliding mode indicator (spring), connector glow on node hover, dock focus glow and
  mic halo.
- **Accessibility:** `prefers-reduced-motion` disables all CSS motion and drops the core to a slow
  Minimal budget. Rendering pauses when the window is hidden.
- **Themes & Stage (M45):** both Dark and Light themes style the Presence stage harmoniously (`#0B0F14` dark obsidian and `#EDF2F8 -> #FFFFFF` rounded card in light), driven by active `--sharee-rgb`, `--nexa-rgb`, and `--intelligence` tokens across the Three.js fluid silk wave `StageBackdrop`, compact `SHAREE`/`NEXA` nameplate pills, and the `Overview` drawer. `--text-faint` is calibrated (`#7B8CA4` dark / `#64748B` light) for legible secondary contrast across cards, panels, and settings screens.
