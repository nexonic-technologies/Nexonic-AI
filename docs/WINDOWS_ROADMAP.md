# Cross-Platform Roadmap: Windows 10/11 & Linux (M50, Phase H)

Goal from the [Master Plan](MASTER_PLAN.md): Sharee runs on **any device**. Order: **macOS first** (release-ready on Apple Silicon), then **Android** and **Windows** (this document), then Linux (WebKitGTK webview, PipeWire microphone, AT-SPI accessibility), reusing the same Rust crates and React UI. Because the UI (`React + TypeScript + Three.js`), security crates (`permissions`, `memory-engine`, `model-router`), and offline speech engine (`Supertonic 3` CPU ONNX) are already cross-platform, bringing Nexonic AI to Windows focuses on platform-native OS integrations and smooth performance on **4 GB and 8 GB RAM laptops**.

---

## 1. Already Cross-Platform (Ready to Reuse)

- **Interface & Rendering:** `apps/desktop/src/` runs unmodified inside Tauri 2 on Microsoft Edge **WebView2**.
- **Core Rust Crates:** `nexonic-permissions`, `nexonic-memory-engine` (`rusqlite` + `XChaCha20-Poly1305` + `WAL`), and `nexonic-model-router` (OpenRouter / BYOK + `llama.cpp` backend) compile cross-platform (`rust.yml` already verifies non-macOS crates on `ubuntu-latest`).
- **Offline Human Voices:** `src-tauri/src/supertonic.rs` (`ort` CPU ONNX) + `speech_prep.rs` require zero Apple frameworks (`~404 MB` pack, `~566 MB` peak RSS, `M4` Sharee English/Urdu preset).

---

## 2. Windows-Specific Milestones Before General Release

| Component | macOS Implementation (Current) | Windows Target Implementation | Priority |
|---|---|---|---|
| **Master Key & Secret Vault** | macOS Keychain (`security-framework`) | Cross-platform `keyring` → Windows Credential Manager (`M57`, done); next: optional DPAPI binding | P0 (done) |
| **Database File ACLs** | POSIX `0600` (`chmod`) in `persist.rs` & `hardening.rs` | **Owner-only NTFS DACL via `icacls /inheritance:r /grant:r` in `persist.rs` (`M67`, done);** next: native Win32 SID verification in `is_private_file_mode` | P0 (partial) |
| **Low-RAM Local Brain Tiers** | `Qwen3.5 2B Q4_K_M` (`16K` -> `2K` KV) on `8–16+ GB` Unified Memory | **`Qwen3.5 2B Q4_K_M` CPU download (`M59`) + RAM-tiered `memory_tier` KV caps (`M64`, done):** `< 6 GB` uses `2K` KV + recommends free cloud pool; `8 GB` CPU uses `4K` KV; `16 GB+` CPU uses `8K` KV. Next: Vulkan/DirectML offload | P0 (partial) |
| **Speech Recognition (`listen.rs`)** | `nexonic-listen` Swift binary (`SFSpeechRecognizer`) | Embedded CPU `whisper.cpp` (`tiny`/`base` quantized) + WASAPI microphone capture with live RMS levels | P1 |
| **Screen & Document Reading (`see.rs`, `context.rs`)** | `nexonic-see` Swift binary (ScreenCaptureKit + Apple Vision + PDFKit) | **Cross-platform pure-Rust text/Markdown/CSV/JSON/HTML/RTF (`M64`) + `.docx`/`.odt` (`M67`) extraction & bounded home-folder search (done);** next: Windows Graphics Capture / DXGI + `Windows.Media.Ocr` + pure-Rust PDF extraction | P1 (partial) |
| **Computer Control (`computer.rs`)** | AppleScript / Accessibility `AXUIElement` + `CGEvent` | Link/file/folder opening via shell (`M57`, done); next: `ShellExecuteW` + Windows UI Automation (`IUIAutomation`) + `SendInput` (preserving user-per-step confirmation & emergency stop) | P1 |
| **Installer, Signing & Updates** | `.app` + mounted `.dmg` verification (`scripts/verify-dmg.sh`) | Tauri NSIS `.exe` & WiX `.msi` + signed in-app auto-update on `windows-latest` (`M57–M58`, done); next: Authenticode EV signing & Win32 AppUserModelID toast polish | P2 (next) |

---

## 3. Target Hardware Budgets (Windows)

| Device Profile | Local Model Tier | Offline Voice (`Supertonic 3`) | Peak App + Model RAM Target |
|---|---|---|---|
| **4 GB RAM Laptop** | Cloud free pool (`OpenRouter`) default + optional `0.8B–1.5B Q4` (`2K` KV) | Enabled (`~566 MB` RSS on CPU) | `<= 1.8 GB` total working set |
| **8 GB RAM Laptop** | `Qwen3.5 2B Q4_K_M` (`4K` max KV, dynamic turn sizing) | Enabled (`~566 MB` RSS on CPU) | `<= 3.2 GB` total working set |
| **16 GB+ / GPU PC** | `Qwen3.5 2B–4B` (Vulkan / CUDA offload, `8K–16K` KV) | Enabled | `<= 4.5 GB` total working set |
