# Lithocode Progress

## Current Status (v0.5.5 released, 2026-12-19)
- **CI & Builds:** `github-smoke`, desktop (Linux/Windows) and Android suites pass on `dev` and `main`. `v0.5.5` is published with CLI binaries, VSIX and a signed Android APK with SHA-256 checksums; the release workflow signs the APK and supports manual runs.
- **Completed Features:**
  - Red Panda theme and pixel panda branding across the CLI, VS Code extension, README and Android app.
  - Red Panda VS Code sidebar header with session switcher, context usage, mode toggle, @ file and / command suggestions, and editable diff cards.
  - Android Markdown replies, copyable code blocks, collapsible tool cards, latency/model status and session switcher.
  - `/persist` autonomous task runner with context resets, retry backoff, and end-to-end PTY tests (`tests/persist_pty.py`).
  - Autopilot refactor: extracted shared prompt and task execution helpers, removing duplicated retry logic.
  - `Ctrl+O` collapsible tool-argument toggle (`tests/details_pty.py`).
  - Claude cloud stream event parsing and sign-in/billing mode guards across CLI and VS Code extension.
  - Workspace executable guards and Remote SSH settings guidance.
  - Windows `cancellation_interrupts_running_command` startup timeout increased to 30s.
  - Image generation: added an `image_gen` workspace tool that calls a configured MCP image server, exposes the tool in read/ask/auto schemas, captures its result in the bridge, and displays it in the shared mobile client; the default output directory is configurable via `image_output_dir` in `config.json`; README documents `imageTools`.
  - CLI composer UI: completion suggestions now draw inline in the frame above the composer instead of repeating in the transcript; the framed composer shows one mode pill with a single prompt caret and wraps long or wide input inside the borders; an idle pixel red panda walks and hops in the free rows above the composer after about one second of idle time.
  - CLI terminal UI hardening: cleared the completion popup after clear, undo, redo, recall, paste, stash and Tab, and during agent turns; clamped the frame to every terminal size so tiny rows or columns never overflow; clipped long banner facts and hints to the terminal width; stripped carriage returns from pre-rendered banner rows.
  - Live terminal UI check: ran `litho` in a Windows pseudo-terminal against a local fixture and confirmed the composer frame, inline suggestions, cursor position, banner and idle panda. Fixed the banner window path showing the `\\?\` prefix on Windows and aligned the composer side borders with the frame corners.
  - Android UI fixes: session switching replays each session's messages instead of wiping the screen, image decoding moved off the UI thread, headings and bullet items render inline bold and code Markdown, and the status pill truncates to one line.
  - Image generation via the Android bridge: added an `--auto` mode to `litho-bridge` (auto-approves tool calls), allowed configured image MCP tools to run without a read-only annotation, and surfaced the real error in failed turns. Verified end-to-end through the bridge: a 1024x1024 PNG was generated.
- **Verification:** `python tools/check_docs.py`, `python tools/github_smoke.py`, `npm --prefix vscode test` (35 tests), signed and unsigned Android builds, and `cargo +stable fmt --manifest-path mobile/Cargo.toml --check` passed during the v0.5.5 release.
- **Open Items:**
  - Run live verification on a Remote SSH host. Local guard/doc checks passed, but a live host is still required.
  - **D · Compatibility** completed on Windows: Rust, VS Code, mobile, Java/Rust interface, unsigned Android and shell syntax checks passed.
  - Limitations: macOS builds cross-compile to x86_64 on the arm64 runner; Linux PTY and pairing tests need a Linux host.
