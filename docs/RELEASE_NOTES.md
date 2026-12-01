Early preview of Nexonic AI for Macs with Apple Silicon (M1 or later, macOS 13 or newer).

## New in 0.1.5

- **Offline human voices (Supertonic 3 ONNX).** Sharee (`M4`) and Nexa (`F1`) can now speak completely offline on CPU (~404 MB optional in-app download in **Voice Studio**), supporting English and phonetic Urdu without an internet connection or cloud API key.
- **Proactive check-ins (`M34`).** With **Background reasoning** on in Awareness & System, Sharee and Nexa check in quietly on your Mac every 30 minutes (or on demand via **Check in now** in **Activity Center**) over open Today's Focus tasks, routines, and learned notes, with optional **Proactive voice**.
- **Multi-step workflows, reusable skills & mutual learning (`M32`, `M37–M39`).** Run confirmed workflows up to 8 steps from chat `ACTION:` sequences or saved presets; approve learned habits and reusable workflow skills; reflect privately across shared memories; and prepare non-confidential ChatML/JSONL fine-tuning datasets & local LoRA adapters.
- **Context tools in the floating Ambient window (`M14`).** Press `⌘⇧Space` to share your screen, selected text, files (picker or drag-and-drop), Spotlight file search, web pages, or a camera photo directly inside the floating Ambient window.
- **Personalization, Offline Licensing & Runtime Hardening (`M41–M43`).** Customize your name, workspace title, Dark/Light accent palettes (`classic`, `aurora`, `cobalt`, `violet`), and Core motion intensity; activate offline Ed25519 `NX1` Pro/Team/Enterprise licences alongside Community AGPL-3.0; and enforce `0600` private SQLite/export permissions, SSRF guards, strict CSP, and scoped KV IPC.
- **Silk 3D Design Refresh & Live Core Telemetry (`M45`, `M16/M21`).** Interactive Three.js fluid silk backdrop, streamlined `SHAREE`/`NEXA` pills, animated `Overview` drawer, and real-time Inspector telemetry (`Reasoning`, `Perception`, `Memory`, `Planning`, `Learning`, `Action`) driven strictly by live events.
- **Performance, E2E Suites & Evaluation Harness (`M44`, `M46–M50`).** Dynamic per-turn KV sizing (`2K–4K`), SQLite `WAL` + `prepare_cached`, lazy UI chunks (`1,013 kB` -> `~167 kB`), cross-layer E2E suites (`npm test` & Rust E2E tests), mounted-DMG CI verification (`verify-dmg.sh`), 5-pillar `npm run eval` scorecard, updated docs, and the Windows roadmap.

## New in 0.1.4

- **Reminders with the window closed.** Closing the window keeps Nexonic AI in the menu bar, so reminders and routines still run. A due reminder shows a Mac notification. The menu-bar icon opens the window or the Ambient Assistant, or quits. Turn this off, or turn on **Open at login**, in **Settings → Background**.
- **Talk in the Ambient window.** The floating window (⌘⇧Space) now has a microphone as well as the message box.
- **They can look at pictures.** With a brain that can see (GPT-4o and newer, Claude, or an OpenRouter model that reads images), "Look at my screen" and the camera can send the picture with your question. You see the picture first and can untick **Let them look at the picture too**. Pictures are never stored.
- **They learn about you, if you want.** Turn on **Learn from our conversations** in **Evolution & Learning**. Now and then, the brain on your Mac notes lasting things you tell them, such as preferences, routines and goals. Nothing leaves your Mac for this. You see every item and can delete any of them.
- **Typing, keys and clicks.** With **Computer automation** on, you can ask Sharee to type something, press keys (for example cmd+s) or click a button or menu item in the app you were using. He asks first every time, and nothing happens until you press the button. macOS asks once to allow Accessibility.

## New in 0.1.3

- **Their own voices.** Sharee and Nexa now speak with their own young, natural voices in English and Urdu (ElevenLabs), or with OpenAI voices, using your own key. Paste the key in **Voice Studio**. Without a key or internet they answer in text. The older Mac voices were removed because they sounded robotic.
- **A free cloud brain.** In **Intelligence**, add a free OpenRouter key to use free cloud models. The brain on your Mac still answers when you are offline.
- **A live conversation layout.** Press **Start Nexonic AI** at the top, or just start talking. Sharee, the core and Nexa move to the left and the conversation opens on the right; **Stop** ends the session. The workspace bar folds into one chip and opens when you click it.
- **Sharee leads, Nexa listens.** Sharee answers by default. Nexa listens to everything, keeps her own notes (with "Remember conversations" on) and joins in when she has her own view. Name Nexa to talk to her, or say "both".
- **Show them what you're working on.** Each of these needs its own switch in Awareness:
  - "Look at my screen" reads the window you were working in.
  - "Selected text" reads what you selected in another app.
  - Open File and Search read files on your Mac.
  - They can read a web page you give them.
  - The camera takes one photo when you ask.
- **Every screen has its own page.** All 20 screens are pages of their own: Sharee, Nexa, Visual Hub, Memory Studio, Collective Intelligence, Evolution, Activity, Computer Control, Awareness, Voice, Personality, Intelligence, Privacy, Ambient, Settings, Welcome and Licensing. Open them from the sidebar, ⌘K or Visual Hub.
- **Shape their personalities.** In **Personality Studio**, set each one's tone, humour, reply length and language, and describe in your own words how they should talk to you.
- **They can open things for you.** Turn on **Computer automation** in Computer Control. Then open apps, websites and folders from there, or ask Sharee ("open Safari", "open my Downloads"). He asks first, and nothing opens until you press **Open**.
- **Ambient Assistant.** Press **⌘⇧Space** in any app for a small Sharee & Nexa window that stays on top of your work. Esc hides it.
- **Reminders and routines.** In **Activity Center**, add reminders and routines that run once, every day, on weekdays or every week.
  - A reminder shows a note, makes the Dock icon bounce, and is said out loud with Proactive voice on.
  - A routine sends your message to Sharee at its time, for example "Plan my day".

## Also inside

- **Memory with your consent.** "Remember conversations" is off until you turn it on; "remember that …" keeps a fact either way. Everything is encrypted on your Mac and recalled by meaning in English or Urdu. Review, correct, delete or export your memories in Memory Studio.
- **A built-in brain that works offline.** Qwen3.5 2B ships inside the app and runs on the Mac with Metal. If the brain you chose cannot answer, it answers instead and the reply says so.
- **Your own avatars.** Use your own resting, chat and talking videos for Sharee or Nexa (Settings → Avatars).
- **Safety.** A permission switch for every sense and action, and an emergency stop that turns everything off at once.

## Not yet in this preview

- Phoneme lip sync on the video faces (smooth front-facing talking clips loop during speech).
- Unattended multi-step automation (confirmed single steps and confirmed 1–8 step workflows run with explicit approval).
- Pictures with the brain on your Mac (it reads the text in them only).

## Installing

1. Download the `.dmg` below and drag **Nexonic AI** into Applications. The download is over 1 GB because the brain on your Mac and the memory model are included.
2. This preview is not yet notarized by Apple, so macOS blocks the first launch. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to Nexonic AI. You only need to do this once per version.

`SHA256SUMS.txt` lets you check the download: `shasum -a 256 -c SHA256SUMS.txt`.
