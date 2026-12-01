# Known limitations and blockers

| Item | Type | Impact | Needed to unblock |
|---|---|---|---|
| Preview releases only | Status | GitHub releases carry an ad-hoc-signed arm64 DMG; macOS asks the user to approve the first launch (Privacy & Security → Open Anyway) | Developer ID signing and notarization |
| Characters not yet live in the app | Status | Talking clips render on Apple Silicon (probe); the real-time sidecar that streams them into the app is next | M15 sidecar + bundled runtime |
| Live portraits are pre-rendered | Status | Gaze, blinks and moods play from a LivePortrait frame atlas (99 frames per character); in-between head angles cross-fade. Lip sync while speaking needs the real-time sidecar | M15 sidecar |
| Source portraits are low resolution | Status | Cropped from the concept image (~330 px faces); fine for LivePortrait, sharper sources will improve quality | Higher-resolution renders of Sharee and Nexa |
| Windows | Deferred | macOS only until the product is final (owner decision 26 Nov) | — |
| Hardware not yet measured | Partial | MuseTalk 1.5 MLX benchmarked on Apple M5 16 GB (`1.8–3.7 fps`, `0.08–0.16×` real-time); Qwen3.5 2B `llama-bench` and recall timings on the owner's M5 still have to run | `llama-bench` on the owner's MacBook Pro M5 |
| Developer ID signing / notarization | Blocker (later) | Only unsigned/ad-hoc builds possible | Apple Developer credentials as repository secrets |
| Final photorealistic character assets | Blocker (later) | Digital-human renderer will be tested with licensed development assets | Commissioned or licensed character assets |
| MuseTalk-MLX licence | Confirmed | Pinned commit `c6eb30ebd1ed4d043983209813370153de9346bf` of `xocialize/musetalk-mlx` declares MIT (`pyproject.toml` and `README.md`, mirroring upstream MuseTalk) | — |
| Memory recall by meaning needs the bundled model | Status | Recall by meaning runs only in the macOS app with the embedding model inside (adds ~130 MB to the DMG); elsewhere recall falls back to shared words. Roman Urdu is understood poorly (in the CI test it could not tell related from unrelated, so nothing is recalled by meaning then; shared words still work) | — |
| Offline voice pack is an optional download | Status | On-device human voices run cleanly across Windows (4 GB+ RAM) and macOS via Supertonic 3 CPU ONNX (`~404 MB` on-demand download into app data, `~560 MB` peak RAM, young calm `M4` / `F1` presets for English and Urdu via phonetic Devanagari). Cloud keys (ElevenLabs, OpenAI) remain optional | — |
| Listening languages depend on the Mac | Status | Only languages macOS can recognise on the device are offered (Voice lists the ones this Mac has). Roman Urdu is heard as English words | — |
| Looking at the screen needs macOS 14 | Status | ScreenCaptureKit's one-shot capture is macOS 14+; on macOS 13 the app says so. It reads one window (the one in front of Nexonic AI), not the whole screen. The picture itself is understood only by brains that see (GPT-4o and newer, Claude, OpenRouter vision models); the brain on this Mac reads the text only | On-device vision model (later) |
| Custom avatars | Status | Resting, chat and talking clips per character. The turning-to-each-other moment plays only when both characters have a chat clip of the face on stage. The talking clip loops while they speak; it is not lip-synced to the words. The cut-out is Apple Vision person segmentation refined against the full-resolution frame; very fine stray hair can still be softer than in the bundled clips | Real-time lip sync (M15) |
| Context reading | Status | Scanned PDFs and images are not read (no OCR for files yet); some apps do not expose their selection to Accessibility; pages that need a sign-in or a browser to load give little text; Spotlight searches only the home folder | OCR for files, browser-based reading (later) |
| Talking loops vs audio lip sync | Status | Sharee and Nexa switch to sharp front-facing talking clips (`talk.mp4`) while speaking aloud with voice, rather than phoneme-by-phoneme audio lip sync; `256×256` MuseTalk 1.5 MLX measured blurry and `0.08–0.16×` real-time on Apple M5 16 GB | Fast high-resolution (`>= 1×` real-time) M15/M31 renderer |
| macOS asks again after updates | Status | Builds are ad-hoc signed, so macOS may ask again for microphone and speech recognition after installing a new version | Developer ID signing |
| Consolidation needs the on-device brain | Status | Old notes are folded only by the brain on the Mac (memories never leave it for this); without it they stay as they are | — |
| Encrypted storage can fail to open | Handled | If the Keychain refuses or the key does not match, the app starts on a temporary in-memory store, says so in the Memory node and panel, and never touches the existing database | Owner checks the Keychain entry `com.nexonictechnologies.ai / memory-db-key` |
| Update check | Opt-in | Checking GitHub for a newer release is off by default; when on, it runs off the main thread and only reports a strictly higher version | — |
| Memory engine ready, agents not yet writing to it | Status | Encrypted SQLite + Keychain key + `Today's Focus` `kv` storage are wired in `AppState`; memories stay empty until agent runtimes (M16) or UI entry create them | M16 agent runtimes |

## Brains (M17/M18)

- The on-device model (Qwen3.5 2B) is included only in builds made by the `Desktop` workflow; development builds show it as not included and can use a cloud brain.
- The 2B model is small: good for conversation, short reasoning and Urdu/English, weaker than large cloud models on hard maths and long code. Cloud brains cover that.
- Apple Silicon Macs start at 8 GB of memory, so the 4 GB case does not arise on macOS; the context window shrinks automatically on smaller Macs.
- Fallback between brains happens only before a reply starts: once part of a reply has arrived, a failure is shown instead of starting again with another brain. OpenRouter switches to another eligible model when one is busy (429).
- Default cloud model ids are editable because providers rename models over time.
| Computer Control acts one step at a time | Status | Sharee and Nexa can open apps, links and home-folder places, type text, press a key combination or click a named button or menu item in the app the user was using, each only after the user presses the button. Some apps do not expose their buttons to Accessibility; multi-step workflows on their own are not built | M32 later steps |
| Reminders need Nexonic AI running | Status | Reminders and routines run whenever the app is running, also with its window closed (it stays in the menu bar; Open at login is optional). If the app was quit, one that is over an hour late is listed, not run. Notification banners follow macOS settings for Nexonic AI; ad-hoc signed previews may need allowing in System Settings → Notifications | Developer ID signing |
| Ambient window tools | Status | The floating window takes typed or spoken messages; screen, selection, file and camera tools stay in the main window. ⌘⇧Space may be taken by another app (the Ambient page says so) | Context tools in the ambient window |
