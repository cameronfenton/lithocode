# Lithocode Roadmap

## Up Next
1. **Image generation (Qwen4 stays primary):** Add an `image_gen` tool so Qwen4-35B can request images through a standard tool call. Design: a new tool in `src/tools.rs` (schema + `run` branch) that Qwen4 invokes like `read_file`/`shell`; the tool calls a configured image backend (local Basalt image endpoint or an MCP image server via `src/mcp.rs`) and returns a saved file path under the workspace. Keep cloud off by default; require explicit approval for any paid image API. Tasks, in order:
   - Task 1: Decide backend contract — local Basalt `/generate` vs MCP image server; document the request/response shape (prompt, size, output path) in ROADMAP before coding.
     - **Decision (verified 2026-06-25 against live Basalt 0.8.0 / Qwen4-35B-A3B on 127.0.0.1:8080):** Basalt has no image endpoint — `/v1/images/generations` returns 501 `unsupported_endpoint` (serves only `/v1/chat/completions`, `/v1/completions`, `/v1/responses`, `/v1/messages`), `/generate` returns 404, and the model itself refuses image requests as text-only. `/health` reports `"images": true` (vision input only). **Chosen backend: MCP image server** via the existing `src/mcp.rs` stdio plumbing — the standard MCP tool-call flow, no Basalt changes, no new paid dependency by default.
     - **Contract:** `image_gen` tool (prompt: string, required; path: string, optional workspace-relative output path, default `<configured image_output_dir>/<timestamp>.png` (default directory `generated`); size: string, optional). Dispatch: call the configured MCP image server's generation tool with the prompt, receive base64 or URL, decode/validate (PNG, size cap 7 MiB matching the Android bridge limit), write under the workspace via `safe()`, return the relative path. Config: MCP server entry in existing MCP config; if none configured, the tool returns a clear "no image backend configured" error. Cloud/paid providers require explicit approval per existing policy.
   - Task 2: Implement `image_gen` tool schema + dispatch in `src/tools.rs`, gated by policy like `shell` (permit prompt, audit in auto mode), writing PNGs to a workspace-relative path.
   - Task 3: Wire backend client (HTTP to Basalt or MCP stdio call) with timeouts, size caps, and clear errors when the backend is unavailable.
   - Task 4: Tests — fake-backend unit test for the tool branch, policy gating test, and a `tests/` integration case; run `cargo test --lib` plus fmt/clippy.
   - Task 5: Docs — README capability table row, `/image`-adjacent guide note, and update PROGRESS.md with date, tests and limitations.
   - Trigger: plain-language requests only — no `/generate` slash command. Qwen4 decides when to call `image_gen` from the prompt, like any other tool. Video generation: `video_gen` tool now mirrors `image_gen` (schema, dispatch, MCP `videoTools`, bridge/mobile capture, `LITHO_VIDEO_MODEL`), writing MP4s under `generated/` (default dir configurable via `video_output_dir`). Backend required via `videoTools` in mcp.json; absent backend returns a clear error.
2. **Remote SSH Verification:** Verify Remote SSH guidance, workspace executable guards, and docs on a live Remote SSH host. Local guards, VS Code runner tests, docs and pairing scripts were checked on Windows; live-host verification remains.

## Completed
- **D · Compatibility:** Ran the Windows compatibility suite: Rust fmt/clippy/tests, VS Code tests, mobile fmt/tests, Java-to-Rust interface, unsigned Android build, shell syntax checks. All passed. `tests/linux_pairing.sh` remains Linux-only and needs a Linux host.
- **Release author check:** `tools/github_smoke.py` now fails if a published release is not authored by `cameronfenton`.
- **Autopilot flag:** Added `--autopilot` and `--verify` for unattended task runs without the TUI.
- **Autopilot refactor:** Extracted shared prompt and task execution helpers, removing duplicated retry logic.

## Released
- **v0.5.5:** Published CLI binaries, VS Code VSIX and signed Android APK with SHA-256 checksums. The release workflow builds and signs the APK and supports manual release runs.
