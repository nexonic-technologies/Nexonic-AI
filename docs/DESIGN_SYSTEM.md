# Design system

Product branding is **Nexonic AI** across all surfaces, centered around **Nexo** as the sole autonomous intelligence and persona.

## Brand

The default palette (`classic`) follows the Nexonic Technologies website (nexonictechnologies.com): deep navy grounds, an indigo→violet gradient (the hexagon mark), and signal orange for live highlights, signals and focus. The original Cyan & Amber palette remains selectable as `cyan`.

## Color — dark theme

| Token | Value | Use |
|---|---|---|
| `bg` | `#0A0E24` | App background (brand navy) |
| `bg-deep` | `#07091A` | Deepest wells |
| `surface` | `#0F1328` | Sidebar, panels |
| `surface-elevated` | `#161B3A` | Raised panels, popovers |
| `surface-card` | `#1D2346` | Cards, list rows |
| `brand-indigo` | `#4F46E5` | Start of primary gradients, logo |
| `core` (`--core`) | `#8B5CF6` | Primary accent: selection, links, active states |
| `coreGlow` (`--core-glow`) | `#F97316` | Signal orange: live signals, focus glow, highlights |
| `on-core` | `#FFFFFF` | Text on accent buttons |
| `info` / `error` / `success` | `#3B82F6` / `#EF4444` / `#10B981` | Status |
| `intelligence` | `#A78BFA` | Intelligence, learning |

## Color — light theme (designed separately, not an inversion)

| Token | Value |
|---|---|
| `bg` | `#F6F7F9` |
| `surface` | `#FFFFFF` |
| `surface-card` | `#F3F4F8` |
| `text` / `text-muted` | `#0A0E24` / `#4A4D57` |
| `core` | `#4F46E5` |
| `coreGlow` | `#F97316` |
| `success` (Light) | `#15803D` |

Alternate palettes: `cyan` (Cyan & Amber), `aurora` (Emerald & Coral), `cobalt` (Cobalt & Gold), `violet` (Violet & Rose). Each sets `--core`, `--core-glow`, their `-rgb` twins and `--on-core`.

## Typography

Three OFL families, one system:

| Role | Family | Used for |
|---|---|---|
| Display | **Sora** | Brand wordmark, stage/section headings, panel titles, hero labels |
| Text | **Geist** | Navigation, body copy, buttons, inputs |
| System | **Geist Mono** | Statuses, counts, timestamps, keys, pills (tabular figures) |

| Style | Spec |
|---|---|
| Brand | Sora 700 24px, +0.06em; subline Geist Mono 9.5px, +0.32em |
| Agent title | Sora 600 34px, +0.16em, uppercase |
| Window title | Sora 500 18px |
| Panel title | Sora 500 15.5px, −0.012em |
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

- **Header:** window controls, Nexonic AI wordmark, customizable workspace title & tagline, Start/Stop session button, global search (`⌘K` / `Ctrl+K`), About & Updates trigger, Nexo Mascot toggle (`M69`), theme toggle, notifications, profile avatar.
- **Left navigation:** Presence, Visual Hub, Memory, Evolution, Activity, Computer Control, Intelligence, Settings; detected Local System hardware card; live Nexo availability chip.
- **Centre stage:** Centered 3D `NeuralCore` orb with six interactive, draggable cognitive nodes (`Reasoning`, `Perception`, `Memory`, `Planning`, `Learning`, `Action`) connected via optical `DataLinks`.
- **Stage controls:** Collapsible Workspace mode switcher (`Your World`, `Collaborate`, `Analyze`, `Create`, `Automate`) and `Overview` popover drawer (`Today's Focus`, `Conversation`, `Memories`, `Awareness & System`).
- **Dock:** Voice-first console in idle view and full text/voice composer with context crosshair menu in live mode.

## Interaction & motion layer (M51)

One delegated pointer engine (`apps/desktop/src/lib/interact.ts`, `useInteractions`) and one stylesheet (`apps/desktop/src/styles/motion.css`) give every screen the same tactile feel without per-component listeners. Everything is gated by `.app[data-motion]`, which mirrors **Settings → Appearance & motion → Motion intensity**; the OS Reduce Motion setting forces `off`.

| Behaviour | Selector / source | off | minimal | balanced | cinematic |
|---|---|---|---|---|---|
| Page transition (blur-rise, icon pop + halo) | `.page-shell` keyed by section, `.page`, `.page-icon` | — | icon pop | ✓ | ✓ |
| Staggered section & card cascade | `.page-body > *`, `.card/.tile/.stat/.palette-opt` (`--i`, `--j`) | — | ✓ | ✓ | ✓ |
| 3D tilt + cursor glare | `.panel, .card, .tile, .stat, .palette-opt, .sys-card` (`--rx/--ry`, `--mx/--my`) | — | — | 5° | 8° |
| Magnetic controls | `.session-btn, .primary-btn, .mic, .icon-btn, .agents-chip, [data-magnet]` (`--tx/--ty`) | — | — | 4 px | 7 px |
| Press squeeze + ink ripple | every enabled button, `.nav`, `.mode` (opt out: `[data-no-ripple]`) | — | ✓ | ✓ | ✓ |
| Cursor aurora | `.app::after` (`--cx/--cy`) | — | — | ✓ | stronger |
| Springing nav marker | `.nav-ink` (measured in `Sidebar`) | instant | ✓ | ✓ | + orbiting edge |
| Expanding glass rail (`761–1280 px`; bottom bar `<= 760 px`) | `.sidebar:hover` / keyboard focus & mobile nav | ✓ | ✓ | ✓ | ✓ |
| Orbiting gradient ring | `.talk-wrap` while typing/listening, idle `.session-btn` | — | — | ✓ | ✓ |
| Spring selection | `.seg button.on`, `.palette-opt[aria-pressed]` | — | ✓ | ✓ | ✓ |

Rules for new UI:
- Use the existing surface classes (`.card`, `.tile`, `.stat`, `.panel`) and you get tilt, glare and cascade for free; add `data-magnet` to make any other primary control magnetic.
- Entrance animations on tilting surfaces must use `animation-fill-mode: backwards` (never `both`) so the tilt owns `transform` afterwards.
- Animate with `transform`, `translate`, `scale`, `opacity` and `filter` only; no layout properties. Conic borders use the registered `--ang` property.
- Never fake state with timers: motion reacts to the pointer, the user's choices or real application events.

## Background: NeuralField (M52)

`components/NeuralField.tsx` draws a synapse network on a 2D canvas behind every page (not on the Presence stage, which has its own WebGL backdrop). Nodes drift slowly and link to neighbours; nodes near the cursor light up and lean toward it; a click sends a pulse wave and fires signals; brand-orange signals travel along links; a page change sends a wave from the centre. Density: Off 0.9 / Minimal 1.4 / Balanced 2.1 / Cinematic 2.8 nodes per 100k px² (max 160). Off and Reduce Motion draw one still frame. Rendering pauses when the window is hidden; colours re-read on theme/accent change.

## Components polish (M52)
- Switches: every `button.pill[role="switch"]` renders as a 40×22 toggle with a spring knob.
- Cards (`.card`, `.tile`, `.stat`) are glass over the field with a crisp top highlight.
- Pages: 24 px gutter from the rail; header divider; Settings uses profile | wide appearance | stacked background & more.

## Core orb & heartbeat (M53)

The centre of `NeuralCore` is a dotted orb: latitude rings of points (18 / 24 / 30 rings for Minimal / Balanced / Cinematic) on a 0.8-radius sphere (`ORB = 0.8`) inside the ring, upright in its own group, depth-shaded (front dots larger and brighter, back dots smaller and fainter), with a soft glow behind it. It is integrated with the ring: each dot takes the ring's colour at its angle (the six node colours, the drifting energy bands, voice glow), a hovered node floods the orb and the ring together, and the same pointer field (magnetic pull, swirl, click shockwaves) moves the ring and the orb's dots. Its shape follows Nexo's real `PresenceState`:

| State | Orb |
|---|---|
| idle / ready | slow turn |
| listening | soft ripple, stronger with your voice level |
| thinking | rings sway in a travelling wave, faster turn |
| speaking | rings breathe with Nexo's voice level |
| executing / learning | bright spiral sweeps the surface |
| attention (an action awaits approval) | folds into a cube |
| offline | dimmed |

Tethers (M55): curved synapse filaments (2.5 per orb ring) join the orb's surface to the ring's inner rim at the same angle, following the ring's tilt in real time and coloured like the ring there. Signals travel outward while Nexo thinks or speaks and inward while you talk; filaments near the cursor light up; each heartbeat flashes them. The orb tilts with the ring and turns toward the cursor.

Heartbeat: a lub-dub envelope (68 bpm thinking, 78 listening, 84 speaking) whose strength rises while Nexo is engaged in voice or text chat and fades at rest. It scales the ring (2.5%), the orb (7%) and the glow (12%) and feeds the ring's existing `uBeat`. Reduce Motion keeps it at 30%.

## Motion & Accessibility

- **Core:** tumbling torus of streamlines with counter-orbiting energy bands (`--core` and `--core-glow`), radial spikes, cursor magnetic pull, click ripples, drag-to-spin physics, and audio-coupled heartbeat. Budgets scale across `off`, `minimal`, `balanced`, and `cinematic`.
- **Themes & Accent Palettes:** Five selectable accent palettes (`classic`, `cyan`, `aurora`, `cobalt`, `violet`) across both Dark obsidian and Light themes, driving `--core-rgb`, `--core-glow-rgb`, and `--intelligence`.
- **Accessibility:** `prefers-reduced-motion` disables CSS motion and limits 3D motion cleanly; rendering pauses automatically when hidden.
