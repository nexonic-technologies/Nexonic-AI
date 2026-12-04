# Release Notes

## Unreleased

### An offline brain on every computer (M59)
- **Windows and Linux can think offline too:** open Intelligence and choose **Download** to get the on-device model once (1.3 GB, checked against its published fingerprint). After that your assistant works with no internet and no API key, and nothing leaves your computer.

## v0.3.0 — Every desktop, always up to date (2 December 2026)

Nexonic AI now runs on **macOS, Windows and Linux** and keeps itself up to date. Your assistant can have any name you like.

**Upgrading from v0.2.0:** install this version once by hand (v0.2.0 has no updater). From now on, new versions arrive with an **Update now** prompt.

### Windows and Linux (M57)
- **Nexonic AI on Windows and Linux:** every release now includes a Windows installer (.exe, .msi) and Linux packages (.deb, .AppImage). Chat with your API key, encrypted memory and secret storage work there today; voice input, screen reading and the on-device model follow.

### Automatic updates (M58)
- **Stay current without thinking about it:** when a new version is out, Nexonic AI tells you and installs it with one click (**Update now** or **Later**). Updates are signed and verified before installing. You can also choose **Check for Updates…** from the menu-bar/tray icon or in About, and turn automatic checks off there.

### One living core (M55)
- **Orb and ring are one:** glowing synapse filaments now join the orb to the ring around it. Signals flow outward while your assistant thinks or speaks and inward while you talk, light up where your cursor is, and flash with every heartbeat. The orb tilts with the ring and turns toward your cursor.

### Your assistant, your name (M54)
- **Rename your assistant:** Settings → Workspace & profile → Assistant name. **Nexo** is the default (the sole persona across Nexonic AI); pick any label and your assistant answers to it, introduces itself with it, and every screen, reminder and the floating Ambient window use it.
- **Real brain, documented:** the Master Plan now spells out how the assistant perceives, remembers, thinks, decides and acts, with no demo data anywhere.

## v0.2.0 — Meet Nexo (2 December 2026)

Nexo is now the one and only Nexonic AI assistant, with a redesigned, interactive interface in the Nexonic Technologies brand. macOS (Apple Silicon) build.

### A new heart for Nexo (M53)
- **Dotted orb at the centre of the core:** rings of light in the same colours as the ring around it, reacting to your cursor and clicks together with the ring, that turn slowly at rest, sway while Nexo thinks, ripple while you talk, pulse with Nexo's voice, sweep a spiral while it works, and fold into a cube when an action needs your approval.
- **Heartbeat:** the whole core (ring, orb and glow) beats while you talk or chat with Nexo, faster while it speaks, and settles when the conversation does.
- **Cleaner stage:** the name badge is gone; Nexo is the only assistant, so the core speaks for itself.

### Nexonic Brand Theme & Living Background (M52)
- **On brand:** the default look now matches Nexonic Technologies: deep navy, indigo→violet actions and signal-orange highlights, in both Dark and Light. Prefer the old look? Pick **Cyan & Amber** in Settings → Appearance.
- **A background that responds to you:** every page sits on a quiet network of synapses that light up around your cursor, ripple when you click, and carry orange signals between nodes.
- **Cleaner everywhere:** real on/off switches, glass cards, more breathing room from the sidebar, a fixed Settings layout, and consistent brand buttons (including Talk by Voice in Light mode).

### Interactive Motion UI (M51)
- **Feels alive everywhere:** screens now blur-rise in with a cascading stagger; cards and panels tilt in 3D with a cursor glare; Start, mic and primary buttons lean magnetically toward the pointer; every press answers with a spring squeeze and an ink ripple.
- **Navigation:** the active item is marked by a springing light that glides between entries, and the compact rail expands into a glass drawer with labels on hover or keyboard focus.
- **Ambient light:** a soft aurora follows the cursor, and an orbiting gradient ring wraps the composer while you type or speak.
- **In your control:** Settings → Appearance & motion (Off / Minimal / Balanced / Cinematic) scales or disables it all; macOS Reduce Motion turns it off.

### Nexo Single-Assistant Architecture
- **One autonomous assistant (`Nexo`):** Consolidated Nexonic AI around **Nexo** as the sole primary intelligence across Rust (`nexonic-permissions`, `nexonic-memory-engine`, `brain.rs`, `recall.rs`, `proactive.rs`, `learn.rs`), React UI, and native helpers.
- **Redesigned live dashboard:** Centered the interactive 3D `NeuralCore` on the main stage with orbiting `--core` / `--core-glow` bands, added the live `NEXO` telemetry pill, and updated the Ambient Assistant (`?ambient=1`) badge for `Nexo`.
- **Streamlined Voice & Personality:** Standardized offline Supertonic 3 ONNX voice synthesis on `Nexo`'s calibrated `M4` preset with OS fallback and unified personality/routine tuning.
- **Updated 19-screen matrix:** Rebuilt screen `02` as **Nexo Studio** and aligned screens `01`–`19` and [DESIGN_COVERAGE_MATRIX.md](./DESIGN_COVERAGE_MATRIX.md) with single-assistant workflows.
- **Removed multi-character overhead:** Deleted legacy character portraits, video loops, live-face canvases, avatar modals/services, mutual-learning commands, and deprecated avatar CI workflows.
