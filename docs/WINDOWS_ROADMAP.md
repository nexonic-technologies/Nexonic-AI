# Cross-Platform Roadmap: Windows 10/11 & Linux (M50, Phase H)

Goal from the [Master Plan](MASTER_PLAN.md): Nexo runs on **any device**. Order: **macOS first** (release-ready on Apple Silicon), then **Android** and **Windows** (this document), then Linux (WebKitGTK webview, PipeWire microphone, AT-SPI accessibility), reusing the same Rust crates and React UI. Because the UI (`React + TypeScript + Three.js`), security crates (`permissions`, `memory-engine`, `model-router`), and offline speech engine (`Supertonic 3` CPU ONNX) are already cross-platform, bringing Nexonic AI to Windows focuses on platform-native OS integrations and smooth performance on **4 GB and 8 GB RAM laptops**.

---

## 1. Already Cross-Platform (Ready to Reuse)

- **Interface & Rendering:** `apps/desktop/src/` runs unmodified inside Tauri 2 on Microsoft Edge **WebView2**.
- **Core Rust Crates:** `nexonic-permissions`, `nexonic-memory-engine` (`rusqlite` + `XChaCha20-Poly1305` + `WAL`), and `nexonic-model-router` (OpenRouter / BYOK + `llama.cpp` backend) compile cross-platform (`rust.yml` already verifies non-macOS crates on `ubuntu-latest`).
- **Offline Human Voices:** `src-tauri/src/supertonic.rs` (`ort` CPU ONNX) + `speech_prep.rs` require zero Apple frameworks (`~404 MB` pack, `~566 MB` peak RSS, `M4` Nexo English/Urdu preset).

---

## 2. Windows-Specific Milestones Before General Release

| Component | macOS Implementation (Current) | Windows Target Implementation | Priority |
|---|---|---|---|
| **Master Key & Secret Vault** | macOS Keychain (`security-framework`) | Cross-platform `keyring` → Windows Credential Manager (`M57`, done) + whole-DB `NXDBV1` `XChaCha20-Poly1305` sealing with in-place ACL-preserving writes (`M78`, `M82`) | P0 (done) |
| **Database File ACLs** | POSIX `0600` (`chmod`) in `persist.rs` & `hardening.rs` | **Owner-only NTFS DACL via `icacls /inheritance:r /grant:r` (`M67`) + live `is_private_file_mode` `icacls` check (`M74`, done)** | P0 (done) |
| **Low-RAM Local Brain Tiers** | `Qwen3.5 2B Q4_K_M` (`16K` -> `2K` KV) + `multilingual-e5-small` bundled in `.dmg` | **`Qwen3.5 2B Q4_K_M` + `multilingual-e5-small` bundled inside Windows `.exe`/`.msi` (`tauri.models-desktop.conf.json`) + RAM-tiered `memory_tier` KV caps (`M64`, done) + optional localhost `Ollama`/`LM Studio` (`M73`, done).** Next: Vulkan/DirectML offload | P0 (done) |
| **Speech Recognition (`listen.rs`)** | `nexonic-listen` Swift binary (`SFSpeechRecognizer`) | **Cross-platform Web Speech / Android `NexoAndroidVoice` bridge (`M75–M76`, done);** optional future: embedded `whisper.cpp` | P1 (done) |
| **Screen & Document Reading (`see.rs`, `context.rs`)** | `nexonic-see` Swift binary (ScreenCaptureKit + Apple Vision + PDFKit) | **Pure-Rust docs/PDF (`M64–M68`, done) + PowerShell `System.Drawing` & WinRT `Windows.Media.Ocr` + Linux `grim`/`tesseract` (`M76`, done)** | P1 (done) |
| **Computer Control (`computer.rs`)** | AppleScript / Accessibility `AXUIElement` + `CGEvent` | **Explorer/xdg-open (`M57`) + PowerShell `SendKeys` & Linux `xdotool` via unified `run_act_blocking` (`M76`, done)** | P1 (done) |
| **Installer, Signing & Updates** | `.app` + mounted `.dmg` verification (`scripts/verify-dmg.sh`) | Tauri NSIS `.exe` & WiX `.msi` + signed in-app auto-update (`M57–M58`, done) + `release_audit` & `scripts/release-preflight.sh` (`M77`, done); remaining: user Authenticode EV cert | P2 (cert needed) |

---

## 3. Target Hardware Budgets (Windows)

| Device Profile | Local Model Tier | Offline Voice (`Supertonic 3`) | Peak App + Model RAM Target |
|---|---|---|---|
| **4 GB RAM Laptop** | Cloud free pool (`OpenRouter`) default + optional `0.8B–1.5B Q4` (`2K` KV) | Enabled (`~566 MB` RSS on CPU) | `<= 1.8 GB` total working set |
| **8 GB RAM Laptop** | `Qwen3.5 2B Q4_K_M` (`4K` max KV, dynamic turn sizing) | Enabled (`~566 MB` RSS on CPU) | `<= 3.2 GB` total working set |
| **16 GB+ / GPU PC** | `Qwen3.5 2B–4B` (Vulkan / CUDA offload, `8K–16K` KV) | Enabled | `<= 4.5 GB` total working set |
