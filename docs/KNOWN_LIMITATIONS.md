# Known Limitations

Honest inventory of current boundaries in the single-agent (`Sharee`) Nexonic AI release.

1. **macOS-first native helpers.** `nexonic-listen` (microphone/AEC) and `nexonic-see` (window inspection & Vision OCR) are native Swift binaries targeting macOS 13+. Windows and Linux desktop builds currently lack native helper parity.
2. **Offline TTS voice preset (`M4`).** Local Supertonic 3 ONNX voice synthesis uses the bundled `M4` preset for English and phonetic-Devanagari Urdu. Multi-speaker switching is omitted now that `Sharee` is the sole voice.
3. **Desktop action scope.** `Sharee` can open apps, copy/paste snippets, run approved shortcuts, and capture window context via explicit capability grants; unrestricted OS-wide UI scripting without per-capability consent is intentionally blocked.
4. **Local LLM hardware requirements.** Running local models smoothly alongside speech recognition and TTS requires Ollama or LM Studio with at least 8 GB unified/system RAM (16 GB+ recommended for larger weights).
5. **Cloud providers optional.** Cloud inference (OpenAI, Anthropic, Gemini) requires user-supplied API keys stored locally; no managed cloud proxy or hosted account exists.
6. **Memory encryption.** Memories and preferences are stored locally in SQLite inside the user's application support directory; full SQLCipher page-level encryption is planned for a future hardening pass.
7. **Motion layer scope (M51).** The tilt, magnet, ripple and aurora effects apply to the main window; the floating Ambient window keeps its lighter motion. Interaction effects and the M52 synapse background were verified in a rendered web preview (Chromium) at 1440×900 and 1180×760, Dark and Light; a pass on real Mac hardware (WKWebView) and later Windows (WebView2) is still pending.
8. **Assistant name scope (M54).** The chosen name is used in the interface, notifications and the model's persona. Saved data keeps the internal id `Sharee` (memory domains, style and voice settings, routine kinds), and the optional local fine-tuning export still uses the default name.
9. **Linux-only dependency advisory.** `glib 0.18` (GHSA-wrw7-89jp-8q8g, moderate) comes from Tauri's Linux tray stack and is not part of the macOS app; it is resolved by Tauri moving to glib ≥ 0.20 and must be revisited before the Linux build. Details in [SECURITY.md](../SECURITY.md).
