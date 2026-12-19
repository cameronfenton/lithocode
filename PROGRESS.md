# Lithocode Progress

## Current Status (v0.5.5 dev)
- **CI & Builds:** `github-smoke`, desktop (Linux/Windows), and Android build/test suites pass on `dev` and `main` (empty `v0.5.5` release removed so `/releases/latest` validates `v0.4.0`).
- **Completed Features:**
  - `/persist` autonomous task runner with context resets, retry backoff, and end-to-end PTY tests (`tests/persist_pty.py`).
  - `Ctrl+O` collapsible tool-argument toggle (`tests/details_pty.py`).
  - Claude cloud stream event parsing and sign-in/billing mode guards across CLI and VS Code extension (`0.5.5`).
  - Workspace executable guards and Remote SSH settings guidance.
  - Windows `cancellation_interrupts_running_command` startup timeout increased to 30s.
- **Open Items:**
  - Run live verification on a Remote SSH host, then move to **D · Compatibility**.
  - Wire up signed APK packaging in `.github/workflows/release.yml` before cutting `v0.5.5`.
