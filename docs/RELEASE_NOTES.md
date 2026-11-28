Early preview of Nexonic AI for Macs with Apple Silicon (M1 or later, macOS 13 or newer).

## New in 0.1.1

- **Sharee and Nexa can remember.** Turn on "Remember conversations" in Recent Memory Events (it is off until you do). What you say is kept in shared memory; each of them keeps their own replies privately, and neither reads the other's private notes. Say "remember that …" (or "Sharee, remember …") to keep a fact even with the switch off. Everything is stored encrypted on your Mac and can be deleted.
- **Memory by meaning.** A small multilingual model inside the app (multilingual-E5-small, runs on your Mac) lets them find what you told them even when you ask in other words, in English or Urdu. Each reply shows how many memories it used. Roman Urdu is still matched by shared words only.
- **Tidy memory.** Once there are many old conversation notes, the brain on your Mac condenses the oldest into a few short notes. Facts you asked them to keep are never changed.
- **A backup brain.** If the brain you chose cannot answer (a cloud service is down or out of credit), the brain on your Mac answers instead and the reply says so. Your other cloud providers are tried only if you allow it in Intelligence.
- **Front-facing Sharee**, with the chat moment between Sharee and Nexa back, and softer edges on both.

## Also inside

- **Sharee and Nexa on video**, softly blended into the stage.
- **A built-in brain that works offline.** Qwen3.5 2B ships inside the app and runs on the Mac with Metal. Nothing leaves your computer.
- **Your own cloud brain, if you want one.** OpenRouter (free models by default), OpenAI, Anthropic or DeepSeek, with the key kept in the macOS Keychain.
- **Collective Intelligence core**, **Today's Focus**, and the permission panel with an emergency stop.

## Not yet in this preview

Voice and lip sync, screen awareness and automation are still being built. The app says so where they would appear.

## Installing

1. Download the `.dmg` below and drag **Nexonic AI** into Applications. The download is about 1.45 GB because both models are included.
2. This preview is not yet notarized by Apple, so macOS blocks the first launch. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to Nexonic AI. You only need to do this once.

`SHA256SUMS.txt` lets you check the download: `shasum -a 256 -c SHA256SUMS.txt`.
