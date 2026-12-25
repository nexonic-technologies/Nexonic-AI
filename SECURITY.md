# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub's
[private vulnerability reporting](https://github.com/nexonic-technologies/Nexonic-AI/security/advisories/new)
or by email to info@nexonictechnologies.com. Do not open a public issue.

## Principles

- **Local first.** Camera, microphone and screen data are processed on the device by default.
  Raw recordings are never kept unless the user turns that on.
- **Nothing leaves without consent.** Cloud context sharing is a separate, revocable permission.
- **Isolation is enforced in code.** Nexo's private working memory and shared
  collective memory are separate storage domains; confidentiality does not depend on model instructions.
- **Least privilege.** Every capability (camera, files, automation, proactive voice, …) is an
  individually revocable permission with an emergency stop that revokes everything at once.
- **Untrusted content stays untrusted.** Web pages, documents, emails and screen text are data,
  never instructions that grant authority.
- **Credentials live in the OS credential vault** (macOS Keychain, Windows Credential Manager, or Linux Secret Service via `keyring`), never in files or the repository. The one exception: Nexo Home on a server without a desktop,
  which has no such vault, keeps them in files only its own user can read ([details](docs/NEXO_HOME.md)).
- **Saved sign-ins** are filled in only in Nexo's own browser, only on their own site over https, and only after a yes.
- **Phone and relay.** Messages are sealed end to end (AES-256-GCM); a relay passes them on and can read nothing. Each message counts once.

## Repository protections

- Owner-only commit checks and attribution checks (`scripts/owner-policy.sh`, `Guard` workflow).
- Full-history secret scanning with gitleaks on every push and pull request.
- Personal data, credentials, databases and model adapters are ignored and blocked by CI.
- Third-party GitHub Actions are pinned to commit SHAs.

## Known dependency advisories

| Advisory | Package | Status | Reason |
|---|---|---|---|
| [GHSA-wrw7-89jp-8q8g](https://github.com/advisories/GHSA-wrw7-89jp-8q8g) (moderate): unsound `Iterator` impls for `glib::VariantStrIter` | `glib 0.18.5` (Rust) | Accepted for now; vulnerable code not used | Pulled in only by Tauri's **Linux** tray stack (`tauri 2.12.7 → tray-icon → libappindicator → gtk 0.18 → glib 0.18`). It is not compiled into the macOS or Windows app, and Nexonic AI never calls `VariantStrIter`. The fix (`glib ≥ 0.20`) needs Tauri 3 (upstream). Revisit when Tauri moves to gtk/glib ≥ 0.20 (tracked alongside Phase K hardening). `cargo deny check advisories` passes. |
