# Lithocode Roadmap

## Up Next
1. **Remote SSH Verification:** Verify Remote SSH guidance, workspace executable guards, and docs on a live Remote SSH host. Local guards, VS Code runner tests, docs and pairing scripts were checked on Windows; live-host verification remains.

## Completed
- **D · Compatibility:** Ran the Windows compatibility suite: Rust fmt/clippy/tests, VS Code tests, mobile fmt/tests, Java-to-Rust interface, unsigned Android build, shell syntax checks. All passed. `tests/linux_pairing.sh` remains Linux-only and needs a Linux host.
- **Release author check:** `tools/github_smoke.py` now fails if a published release is not authored by `cameronfenton`.
- **Autopilot flag:** Added `--autopilot` and `--verify` for unattended task runs without the TUI.
- **Autopilot refactor:** Extracted shared prompt and task execution helpers, removing duplicated retry logic.

## Released
- **v0.5.5:** Published CLI binaries, VS Code VSIX and signed Android APK with SHA-256 checksums. The release workflow builds and signs the APK and supports manual release runs.
