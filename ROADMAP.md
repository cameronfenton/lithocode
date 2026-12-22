# Lithocode Roadmap

## Up Next
1. **Remote SSH Verification:** Verify Remote SSH guidance, workspace executable guards, and docs on a live Remote SSH host. Local guards, VS Code runner tests, docs and pairing scripts were checked on Windows; live-host verification remains.
2. **Live media generation check:** Exercise `image_gen` and `video_gen` against a configured MCP image/video server and confirm saved files, size caps and error paths.

## Completed
- **Image and video generation:** Shipped `image_gen` and `video_gen` workspace tools that call configured MCP image/video servers (`imageTools`/`videoTools` in mcp.json). Backend decision: Basalt has no image endpoint (verified against live Basalt 0.8.0 / Qwen4-35B-A3B on 127.0.0.1:8080), so generation goes through the existing `src/mcp.rs` stdio plumbing with no new paid dependency by default. Tools take a `prompt`, write PNG/MP4 files under the workspace (`generated/` by default, configurable via `image_output_dir`/`video_output_dir`), are policy-gated like `shell`, and return clear errors when no backend is configured. `video_gen` mirrors `image_gen` with `LITHO_VIDEO_MODEL` and bridge/mobile capture.
- **D · Compatibility:** Ran the Windows compatibility suite: Rust fmt/clippy/tests, VS Code tests, mobile fmt/tests, Java-to-Rust interface, unsigned Android build, shell syntax checks. All passed. `tests/linux_pairing.sh` remains Linux-only and needs a Linux host.
- **Release author check:** `tools/github_smoke.py` now fails if a published release is not authored by `cameronfenton`.
- **Autopilot flag:** Added `--autopilot` and `--verify` for unattended task runs without the TUI.
- **Autopilot refactor:** Extracted shared prompt and task execution helpers, removing duplicated retry logic.

## Released
- **v0.5.13:** Published CLI binaries, VS Code VSIX and signed Android APK with SHA-256 checksums. The release workflow builds and signs the APK and supports manual release runs.
