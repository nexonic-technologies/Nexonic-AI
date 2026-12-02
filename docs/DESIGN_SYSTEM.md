# Design system

Product branding is **Nexonic AI** across all surfaces, centered around **Core** as the single autonomous intelligence agent.

## Color — dark theme

| Token | Value | Use |
|---|---|---|
| `bg.primary` | `#0B0F14` | App background |
| `surface` | `#111827` | Sidebar, panels |
| `surface.elevated` | `#1E293B` | Raised panels, popovers |
| `surface.card` | `#2A3342` | Cards, list rows |
| `core` (`--core`) | `#00DEC6` | Primary Core cyan / turquoise accent, selection, waveform |
| `coreGlow` (`--core-glow`) | `#FFB568` | Secondary Core amber / copper orbital harmonic & focus glow |
| `info` | `#3B82F6` | Informational |
| `error` | `#EF4444` | Errors |
| `success` | `#10B981` | Active / online / completed |
| `intelligence` | `#A78BFA` | Core intelligence, learning, AI brand |

## Color — light theme (designed separately, not an inversion)

| Token | Value |
|---|---|
| `bg.primary` | `#F8FAFC` |
| `surface` | `#FFFFFF` |
| `surface.card` | `#EEF2F7` |
| `border` | `#E2E8F0` |
| `core` (`--core`) | `#0EA5E9` |
| `coreGlow` (`--core-glow`) | `#F59E0B` |
| `info` | `#3B82F6` |
| `error` | `#EF4444` |
| `success` | `#22C55E` |
| `intelligence` | `#8B5CF6` |

## Typography

Three OFL families, one system:

| Role | Family | Used for |
|---|---|---|
| Display | **Sora** | Brand wordmark, Core heading, panel titles, hero labels |
| Text | **Geist** | Navigation, body copy, buttons, inputs |
| System | **Geist Mono** | Statuses, counts, timestamps, keys, pills (tabular figures) |

| Style | Spec |
|---|---|
| Brand | Sora 700 24px, +0.06em; subline Geist Mono 9.5px, +0.32em |
| Agent title | Sora 600 34px, +0.16em, uppercase |
| Window title | Sora 500 18px |
| Panel title | Sora 500 15.5px, −0.012em |
| Core pill label | Sora 600 13.5px, +0.14em, uppercase |
| Body / nav | Geist 14–15px; supporting 12px muted |
| Meta / status | Geist Mono 10–11px, uppercase, +0.06–0.14em |

**Motion typography:** letter reveals (rise from blur, staggered), subtle sweep across headings, rolling transitions for statuses and dock hints, animated counters. All disabled by `prefers-reduced-motion`.

## Spacing, grid, radius

- 8-point system: 4, 8, 12, 16, 24, 32, 48, 64.
- Radii: 8 (controls), 12 (cards), 16 (panels), 24 (dock, hero surfaces).

## Components

- Buttons: primary (accent gradient), secondary, ghost, icon (mic, play).
- Inputs: search with `⌘K` hint, conversation input with voice console/mic, model selector.
- Controls: toggle, checkbox, radio, slider, waveform.
- Cards and panels: Today's Focus progress card, stat tiles, timeline lists, workflow builder.
- Visual/data: 3D `NeuralCore` orb, orbital `DataLinks`, `StageBackdrop` silk shader, `StageAura` sound nebula, real-time voice waveform.

## Interaction states

Listening · Speaking · Thinking · Executing · Learning · Completed · Attention · Error · Offline — each driven by real application events, never fabricated timers.

## Main dashboard composition

- **Header:** window controls, Nexonic AI wordmark, customizable workspace title & tagline, Start/Stop session button, global search (`⌘K`), theme toggle, notifications, profile avatar.
- **Left navigation:** Presence, Visual Hub, Memory, Evolution, Activity, Computer Control, Intelligence, Settings; detected Local System hardware card; live Core availability chip.
- **Centre stage:** Centered 3D `NeuralCore` orb with six interactive, draggable cognitive nodes (`Reasoning`, `Perception`, `Memory`, `Planning`, `Learning`, `Action`) connected via optical `DataLinks`.
- **Stage controls:** Sleek `CORE` status & live audio waveform pill, collapsible Workspace mode switcher (`Your World`, `Collaborate`, `Analyze`, `Create`, `Automate`), and `Overview` popover drawer (`Today's Focus`, `Conversation`, `Memories`, `Awareness & System`).
- **Dock:** Voice-first console in idle view and full text/voice composer with context crosshair menu in live mode.

## Motion & Accessibility

- **Core:** tumbling torus of streamlines with counter-orbiting energy bands (`--core` and `--core-glow`), radial spikes, cursor magnetic pull, click ripples, drag-to-spin physics, and audio-coupled heartbeat. Budgets scale across `off`, `minimal`, `balanced`, and `cinematic`.
- **Themes & Accent Palettes:** Four selectable accent palettes (`classic`, `aurora`, `cobalt`, `violet`) across both Dark obsidian and Light themes, driving `--core-rgb`, `--core-glow-rgb`, and `--intelligence`.
- **Accessibility:** `prefers-reduced-motion` disables CSS motion and limits 3D motion cleanly; rendering pauses automatically when hidden.
