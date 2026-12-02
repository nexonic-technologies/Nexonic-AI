# Known Limitations

Honest inventory of current boundaries in the single-agent (`Core`) Nexonic AI release.

1. **macOS-first native helpers.** `nexonic-listen` (microphone/AEC) and `nexonic-see` (window inspection & Vision OCR) are native Swift binaries targeting macOS 13+. Windows and Linux desktop builds currently lack native helper parity.
2. **Offline TTS voice preset (`M4`).** Local Supertonic 3 ONNX voice synthesis uses the bundled `M4` preset for English and phonetic-Devanagari Urdu. Multi-speaker switching is omitted now that `Core` is the sole voice.
3. **Desktop action scope.** `Core` can open apps, copy/paste snippets, run approved shortcuts, and capture window context via explicit capability grants; unrestricted OS-wide UI scripting without per-capability consent is intentionally blocked.
4. **Local LLM hardware requirements.** Running local models smoothly alongside speech recognition and TTS requires Ollama or LM Studio with at least 8 GB unified/system RAM (16 GB+ recommended for larger weights).
5. **Cloud providers optional.** Cloud inference (OpenAI, Anthropic, Gemini) requires user-supplied API keys stored locally; no managed cloud proxy or hosted account exists.
6. **Memory encryption.** Memories and preferences are stored locally in SQLite inside the user's application support directory; full SQLCipher page-level encryption is planned for a future hardening pass.
