# Known Limitations

Honest inventory of current boundaries in the single-agent (`Sharee`) Nexonic AI release.

1. **macOS-first native helpers.** `nexonic-listen` (microphone/AEC) and `nexonic-see` (window inspection & Vision OCR) are native Swift binaries targeting macOS 13+. Windows and Linux desktop builds currently lack native helper parity.
2. **Offline TTS voice preset (`M4`).** Local Supertonic 3 ONNX voice synthesis uses the bundled `M4` preset for English and phonetic-Devanagari Urdu. Multi-speaker switching is omitted now that `Sharee` is the sole voice.
3. **Desktop action scope.** `Sharee` can open apps, copy/paste snippets, run approved shortcuts, and capture window context via explicit capability grants; unrestricted OS-wide UI scripting without per-capability consent is intentionally blocked.
4. **Local model scope.** The bundled on-device model (Qwen3.5 2B) runs on Apple Silicon Macs. Other platforms need an API key until Ollama / LM Studio support (planned) and on-device models for Windows/Linux land. Running the local model alongside speech recognition and voice is smoothest with 16 GB of unified memory.
5. **Cloud providers optional.** Cloud inference (OpenAI, Anthropic, Gemini) requires user-supplied API keys stored locally; no managed cloud proxy or hosted account exists.
6. **Memory encryption.** Memory contents are encrypted on the device (XChaCha20-Poly1305 with the key in the macOS Keychain), but the SQLite file's structure (table layout, row counts) is not; whole-file SQLCipher encryption is planned (Phase K).
7. **Motion layer scope (M51).** The tilt, magnet, ripple and aurora effects apply to the main window; the floating Ambient window keeps its lighter motion. Interaction effects and the M52 synapse background were verified in a rendered web preview (Chromium) at 1440×900 and 1180×760, Dark and Light; a pass on real Mac hardware (WKWebView) and later Windows (WebView2) is still pending.
8. **Assistant name scope (M54).** The chosen name is used in the interface, notifications and the model's persona. Saved data keeps the internal id `Sharee` (memory domains, style and voice settings, routine kinds), and the optional local fine-tuning export still uses the default name.
9. **Linux-only dependency advisory.** `glib 0.18` (GHSA-wrw7-89jp-8q8g, moderate) comes from Tauri's Linux tray stack and is not part of the macOS app; it is resolved by Tauri moving to glib ≥ 0.20 and must be revisited before the Linux build. Details in [SECURITY.md](../SECURITY.md).
