# Release Notes

## v0.5.0 — Acts by itself, full answers and Telegram (25 December 2026)

Every feature of v0.4.0 was gone through again, in a real window. This version fixes what did not hold up and adds what was missing most.

### New
- **When something happens:** Nexo looks out for a new email, a file in a folder, a change on a web page or the next meeting, and does what you wrote: "when an email from Ali comes, sum it up and draft an answer". Until now such a watcher could only show a notification. What it wants to send or change waits for your yes.
- **Ideas:** if you turn it on, Nexo looks at your unread email, calendar, files and the web a few times a day and offers what it could do for you, with a "Do it" button. It changes nothing by itself.
- **One press to talk:** Alt+Shift+Space starts talking with Nexo in Agent mode from any app; the same keys stop it. You can choose other keys.
- **Faster in your apps:** the first look at the screen goes along with your request, and models that think first keep it short between two clicks.
- **Word and Excel files:** Nexo makes real `.docx` and `.xlsx` files, with headings, lists, tables and sums, also from right to left.
- **Ask for reminders and planned tasks:** "remind me tomorrow at five to call Ali", "every weekday at eight sum up my unread email". They show in the Activity Center like the others.
- **Nexo on Telegram:** write to your computer from any phone through a bot of your own, without a server. It answers only you, asks with two buttons before it changes or sends anything, and tells you about reminders, goals and watched pages. Telegram can read these messages; the Android app is the private way.
- **Saved conversations:** search, open and continue earlier ones, or start a new one. Each is encrypted on this computer.
- **Readable replies:** headings, lists, tables and code are drawn properly, with copy buttons. Links open in your browser.
- **You see what is sent:** an email or file that waits for your OK shows its receiver and full text.
- **Windows:** Nexo listens with Windows' own speech recognition (an online service of Microsoft, only while the microphone is on).
- **Computers without a graphics card:** the drawings step back so the app stays fast.

### Fixed
- Answers were cut after about 500 words. They can now be long, and if a model still stops at its limit you see it and can press "Go on".
- Emails, files, clipboard texts and app calls with more than one line kept only the first one.
- Nexo did not know today's date and time.
- Long conversations and files overflowed the model on this computer and ended in an error or a wrong answer. They are now fitted to what the model can hold; Ollama gets enough room and sees pictures.
- "Get a key" and other links in the app did nothing.
- On Linux the app could close by itself when it was opened for the first time.
- Pages that open a message box froze Nexo's own browser. Such questions are answered with "no" and reported, and Nexo asks you before it says yes.
- A phone you removed stays out even when its key could not be deleted from the key store.
- An address that only Nexo itself had written down counted as known to you. Opening it on its own now needs your yes.
- A goal said it was done, or got stuck, when the model wrote its report a little differently.
- Tasks from the phone that came in while you were chatting failed. They wait their turn.
- What waits for your OK was written in capital letters, so the real spelling of file names and addresses could not be seen. The orb no longer stands on the buttons, and its greeting leaves by itself.
- When something is switched off, the message now names the switch and where it is.
- A Word file could be written as plain text that Word does not open. Signs like & and < were lost when reading one.
- The orb did not say why it could not listen, for example when the microphone is off.
- Web pages were looked at every minute; now every 15 minutes, and Nexo tells what is new on them.
- Web search kept adverts, lost descriptions and called a refused search "no results".

### Good to know
- If a background task and you need the model on this computer at the same time, you go first.

## v0.4.0 — Hands, goals and home (25 December 2026)

Nexo can now work in your apps, follow long goals, read your inbox and calendars, and take tasks from your phone, from anywhere.

### Faster hands (`M112`)
- In Agent mode Nexo does several steps at once and looks at the app again only where something changed. Windows no longer starts a script for every click.
- Move the mouse and Nexo waits; press Esc twice and it stops; say or type what it should do differently while it works.
- New steps: double-click, right-click, scroll, and clicking a point in the picture when a button has no name.
- Nexo has its own pointer. It shows where it clicks, and can circle, box or point at things and write a short note, to explain instead of doing.
- Choose your own shortcut for the small assistant window.

### Long goals (`M113`)
- Give Nexo something that takes days ("find a flat under 2 crore"). It works in short rounds in the background, keeps a plan and notes, and tells you when there is news.
- On its own it only looks things up. Sending, buying or changing something waits in the list for your yes, on the computer or the phone.

### Your inbox, calendars and Nexo's own browser (`M114`)
- Nexo can read your inbox if you allow it (Gmail, iCloud, Yahoo, Zoho, Hostinger and other IMAP mailboxes). It only looks; nothing is marked, moved or deleted.
- Calendars from Google, Outlook, iCloud and others on every system, through their private link, with repeating, moved and cancelled events.
- Nexo has a browser of its own with its own sign-ins. It opens pages, clicks, types and scrolls; show it to watch, sign in or take over. It replaces the read-only browser sandbox.
- One click to connect Notion, Linear, Atlassian, Asana, Sentry, Stripe, Cloudflare, Supabase and Hugging Face. The connector cards that could not connect to anything are gone.

### Always on (`M115`)
- Nexo Home: a computer that stays awake and ready, or a server without a screen (`nexonic-ai-desktop --home`). See [NEXO_HOME.md](NEXO_HOME.md).
- Your phone reaches the computer from anywhere through your own small relay, still encrypted end to end, and can approve the steps that wait and follow your goals.
- Permissions can stay as they are after a restart, if you want that.

### Also
- A new app icon: Nexo in its ring of light.
- On Linux Nexo reads small text on screen much better.
- Tasks from the phone no longer fail right after the start, and a task whose step failed ends with the reason instead of waiting.

### Also new since v0.3.0 (`M83–M110`)
- **The orb:** Nexo is a living glass orb that stays on screen when the app is in the background and knows which app you are working in.
- **"Hey Nexo":** a wake word that is recognised on your Mac only (off by default), and spoken conversations with follow-up questions.
- **Speaks up:** morning briefing, weekly summary and a heads-up before meetings (off by default).
- **Search my files:** a private index of the folders you choose, with PDF, Word and text files.
- **Connections:** other apps through MCP, with sign-in in the browser. Email is sent from your own account, always after your OK.
- **Files, documents, research and undo:** create, move and rename files, work in open documents and sheets, compare sources, and take the last change back.
- **Your phone:** pair the Android app and send tasks to your computer.
- **One click:** Full RW, Read-Only or Off for all access.

### Reliability round (`M111`)
- "Hey Nexo", briefings, meeting heads-ups and tasks from your phone reach the floating orb every time, and only one window answers.
- Replies are read aloud in order, without repeating or skipping a sentence.
- Your memory file survives a crash or power cut in the middle of a save, and opening the app twice shows the window that is already there.
- "Never" rules for desktop actions are enforced, and every tool can have its own rule. Ordinary searches no longer ask for confirmation because of a single word.
- Search my files reads whole documents, not just the first pages. The index is rebuilt once after the update.
- Reminders missed while the computer was off are shown, and the calendar lists all-day and running events.
- Windows: moving files to the Recycle Bin, the file index, Urdu text in the clipboard and reading the screen.
- The small assistant window (⌘⇧Space / Ctrl+Shift+Space) can search, read files and use the calendar too.

### Phase H–L Autonomous Capabilities & Deep Hardening (`M59–M82`)
- **On-device brain & local engines (`M59`, `M61`, `M64`, `M73`):** Guided Brain setup, Google Gemini BYOK (`M60`), RAM-tiered `Qwen3.5 2B` downloads on Windows/Linux, and opt-in localhost `Ollama` / `LM Studio` runtimes (`M73`).
- **Stronger Nexo & Always-On Autonomy (`M62–M63`, `M68–M72`):** Adaptive `<think>` + `PLAN:` reasoning, `TOOL:` execution (`files`, `web`, `calendar`), Custom Rules & Auto-review (`M68`), Persistent Interactive 3D Nexo Mascot (`M69`), Live Activity View timeline & event triggers (`M70`), Scoped Project Memory Spaces & parallel tasks (`M71`), and Sandboxed Browser CUA + OS-vault credential handoff + Opt-in Connectors (`M72`).
- **Cross-platform native edges, encryption & polish (`M65–M67`, `M74–M82`):** Android `arm64-v8a` APK + `NexoAndroidVoice` bridge (`M65`, `M75`, `M80`), Windows `Windows.Media.Ocr`/`SendKeys` & Linux `grim`/`tesseract`/`xdotool` (`M76`), whole-database `NXDBV1` XChaCha20-Poly1305 sealing (`M78`), modal focus-traps (`M74`), live voice telemetry, Light contrast & mobile portrait fixes (`M81`), and Phase A–L deep security/code audit & docs reconciliation (`M82`).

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
