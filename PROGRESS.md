# Lithocode progress

## 2026-12-18 · D · Remote SSH guidance

The extension now refuses a `lithocode.executable` inside the open workspace and explains where to install it, while still allowing an absolute executable outside the project. Panel errors for disabled cloud, sign-in, Claude Code handoff and the executable setting now direct SSH, WSL and container users to Remote settings on the workspace host. The CLI error for a missing Codex or Claude CLI now says that workspace-local CLIs are ignored, without relaxing the existing absolute-PATH and outside-workspace checks. Both READMEs describe Remote settings for `lithocode.executable`, `lithocode.allowCloud` and `lithocode.claudeUseApiKey`. New extension and Rust cloud tests cover the in-workspace refusal and guidance; the local test and lint checks pass. The live check on a real Remote SSH host is still open; mark D · Remote SSH verified only after that check.

The [main run 50377936742](https://github.com/cameronfenton/lithocode/actions/runs/50377936742) for `513ad22` failed on a GitHub network outage during Windows checkout and a slow PowerShell start in `tools::shell_tests::cancellation_interrupts_running_command`. That test now waits up to 30 seconds for `started` and asserts startup before signaling cancellation; it still asserts cancellation and that no later write occurs. Merged the previous increment to `main` at `a75fe93`; [dev run 50373687977](https://github.com/cameronfenton/lithocode/actions/runs/50373687977) and [main run 50375078752](https://github.com/cameronfenton/lithocode/actions/runs/50375078752) passed the desktop and Android jobs. `github-smoke` remains red on the empty owner-created `v0.5.5` release. Next: verify on a Remote SSH host, then D · Compatibility.

## 2026-12-18 · VS Code cloud, diff, keyboard, theme and scroll acceptance

Ran the remaining VS Code live checks in a real VS Code 1.150 window with an isolated profile, fresh source VSIX, a fake local model server and native fake Codex/Claude CLIs. Switching providers local → Codex → Claude mid-draft kept the draft and updated the hints, and a full window reload restored provider `claude` and the draft. Fake Codex and Claude requests showed the expected confirmation dialogs; Codex received `exec --ephemeral --sandbox read-only -` and Claude received `-p --output-format stream-json --verbose --permission-mode plan --tools Read,Grep,Glob --no-session-persistence`, both with only the new prompt on stdin. The live check found a real bug: Claude cloud JSONL events were rendered as raw text and its tool input arrived as a string. `vscode/runner.js` now parses Claude cloud JSONL, normalizes tool input to an object and keeps Codex plain text; a new runner test covers both paths, and 30 extension tests pass.

**Review Active File Changes** offered Unstaged and Staged and opened the correct diff editors: Unstaged showed index γ=3 → working γ=30, Staged showed HEAD α=1 → index α=10. An edit request in the local sidebar returned a read-only refusal and left the working tree unchanged, with “Read-only · One question at a time” and both launch labels visible. Keyboard-only use reached every control in the Tab order with a 2px focus ring, arrow keys changed provider, Ctrl+Enter sent and Enter on New Chat cleared output. Light Modern, Dark Modern and built-in Dark High Contrast applied with readable text, inputs, focus borders and links; High Contrast used button colors for Ask. A live 60-line stream paused following on Home (`autoScroll` false, scrollTop 0) while 6 more lines arrived, then resumed following on End to the bottom. The 297px narrow sidebar hid the panda with no horizontal overflow.

Version numbers are now synced at 0.5.5 in `Cargo.toml`, `vscode/package.json` and `mobile/Cargo.toml`. `release.yml` now packages the VSIX with a `.sha256` and verifies tag, Cargo and package versions; signed APK packaging still needs approval for signing steps. Not checked live: the external browser link and the workspace confirmation reset path. The owner-created empty `v0.5.5` release still blocks `github-smoke`. Next: merge the tested changes to `main`, resolve the release blocker with owner approval, and finish the last VS Code controls checks.

## 2026-12-18 · VS Code live acceptance and sidebar fixes

Ran a real VS Code 1.150 window with an isolated profile, fresh source VSIX and a slow fake model stream on 2026-12-18. Confirmed the “Read-only · One question at a time” label and both launch labels; streamed Markdown, list, code and link rendering; clicking `src/main.rs:1-2` opened the file at line 1; **Copy reply** copied the raw reply to the clipboard; the confirmation setting change showed “Confirmation off” live and reverted when removed; each request sent only the current prompt; a full window reload restored the draft and visible history; New Chat cleared history.

Fixed two bugs the live check exposed. Status updates wrote `statusBox.textContent`, which deleted the Copy reply button and then threw on `get('copy')`, breaking copy, saving answers and New Chat; status text now uses a dedicated `#statusText` span. History stored questions and answers as separate entries and the reload renderer printed `undefined`; the extension now pairs an answer with the pending question, and the panel skips missing fields. Provider, draft and history now persist in workspace state so a real window reload restores them, and provider dropdown changes are sent to the extension. Extension tests grew from 25 to 29 and pass; panel and docs checks pass. Not checked live: provider switching with cloud CLIs, diff review navigation, an edit request, keyboard-only and high-contrast use, and live scroll pausing. Next: release blocker and the remaining acceptance items in the roadmap.

### Release prep findings · v0.5.5

At the time of this check `release.yml` added four CLI binary artifacts with checksums, but no VSIX or APK, and `tools/github_smoke.py` requires the latest release to carry both with matching `.sha256` files; the README download links must also point at the same tag. `vscode/package.json` was still `0.5.0` against CLI `0.5.5` (later synced; see the entry above). The owner-published `v0.5.5` release (tag on `c9b03ca`, before `release.yml`) has no assets, so the smoke job fails on every push until assets are attached or the release is removed. Both need owner approval; no release or tag was changed.

## 2026-12-18 · Hands-off persistence live acceptance

Added two fake-model PTY tests and ran them on Windows against the debug CLI. `tests/persist_pty.py` checks `/persist` end to end: dependency order, context reset between tasks and attempts (one user message per request), handoff of completed titles, a verification script that fails twice and then passes with both failures fed back, `/health` not-loaded retries delayed about 200ms then 400ms, and a failing task that stops after three attempts without blocking the earlier tasks. `tests/details_pty.py` checks `Ctrl+O`: tool arguments are hidden by default, show after the toggle, persist across later turns and hide again after a second toggle. Both tests are added to the Linux CI desktop job; Windows runs need `python -m pip install pywinpty`. Roadmap milestones 1–3 and the TUI detail toggle are updated. Pushed as `733aba7`; [dev run 50357643713](https://github.com/cameronfenton/lithocode/actions/runs/50357643713) passed both desktop jobs (including the new Linux PTY tests) and both Android jobs. `github-smoke` failed with `v0.5.5: missing apk`: the owner-published `v0.5.5` release (created 2026-12-18 16:36 UTC, target `main`, tag on `c9b03ca`) has no assets and predates `release.yml`. Local full Rust tests had one timing flake in `cancel_interrupts_stalled_sse_stream` that passed when run alone. Next is merging `dev` to `main`; the release asset blocker needs owner approval.

## 2026-12-18 · v0.5.0 · Search call limit and RAM floor in auto-reclaim

`DuplicateGuard::check` now counts distinct `search` calls per turn and soft-blocks past `SEARCH_CALLS_PER_TURN` (8) with a limit message matching the shell and read_file ones, mirroring the existing verdict handling in the turn loop. The auto-reclaim tight-RAM check uses `available_memory()` so the `RAM_FLOOR_BYTES` floor applies instead of raw `free_ram_bytes()`. A new unit test covers the search limit; the full Rust suite passes on Windows. Next is C · Controls acceptance in isolated workspaces.

## 2026-12-17 · v0.5.0 · Duplicate guard and read budget fixes

The duplicate-tool-call guard now keys on (tool name, canonical JSON arguments) instead of tool name alone: exact repeats return a soft tool error that lets the turn continue, seen fingerprints clear after any file-mutating tool runs, and up to 15 distinct shell calls per turn are allowed. To fix the working-budget abort, `read_file` defaults to 200 lines / 8000 characters with a line-range hint, is capped at 8 calls per turn with a soft tool error, and read outputs older than the 4 most recent collapse in the active turn history. AGENTS.md gained a Tool & Context Hygiene section. Seven new unit tests plus a workspace truncation test cover the changes; `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` pass on Windows. Next is C · Controls acceptance in isolated workspaces.

## 2026-12-17 · v0.5.0 · Instruction discovery, paste fix, auto-reclaim

Three increments landed on `dev`. Without `--instructions`, Lithocode now loads `AGENTS.md` from the workspace root, falling back to `CLAUDE.md`; `--no-instructions` skips loading and `/instructions auto` reloads the default file. Windows Terminal multiline pastes with CRLF endings are normalized to LF and burst Enter keystrokes insert newlines instead of submitting the draft. `--auto-reclaim` (default) compacts oversized tool outputs, trims the Windows working set between turns and retries Basalt RAM-low aborts; `--no-auto-reclaim` disables it, and `session_cache` in `config.json` relocates the session directory. Unit tests cover instruction precedence, paste normalization and output trimming. Next is C · Controls acceptance in isolated workspaces. A new roadmap item adds a `Ctrl+O` TUI toggle for expanding or collapsing tool and command details, defaulting to the compact view.

## 2026-12-17 · v0.5.0 · Duplicate-tool-call circuit breaker

The agent now blocks an exact duplicate tool call (same tool and arguments) repeated three times in a row, a single tool dominating five consecutive calls, and a completed two-call A/B cycle, returning a nudge that asks the model to change approach or conclude. Interleaved distinct calls are unaffected. Three unit tests cover the guard and the full Rust suite passes on Windows. Also in this increment: `/delete NAME` removes a saved session and its sidecars, `session_cache` in `config.json` relocates the session directory, the busy status keeps its own row above the composer, mouse-wheel scrolling works in the TUI, and the sidebar links workspace file paths (with optional line ranges) back to the editor and pauses auto-scroll on scroll-up. Next is C · Controls acceptance in isolated workspaces.

## 2026-12-17 · C · Controls (partial)

The sidebar opens rendered links in the browser with a visible focus ring, and a machine-scoped `lithocode.confirmWorkspaceEdits` preference (default on) is sent to the panel on load and on change, with the hint noting when confirmation is off. Append Selection to Prompt adds the file path and line range to the draft without sending. Twenty-two editor tests and the docs check pass. Still open: file paths as clickable links, pausing auto-scroll on scroll-up verification, and streaming Claude text and tools. Next is C · Controls acceptance in isolated workspaces.

## 2026-12-17 · YOLO step limit

YOLO mode (`--yolo` or `/yolo on`) now ignores the step limit and the tool call ceiling and runs until the model stops calling tools. All other access modes keep the existing `--max-steps` behavior unchanged, including the single-question sidebar. The full Rust test suite, formatting and Clippy pass on Windows. Next is C · Controls.

## 2026-12-17 · C · Conversation (partial)

The sidebar now keeps the draft when switching providers, remembers the chosen provider and the visible reply across webview reloads, shows previous questions and answers with the provider label, and adds a New Chat button that clears the visible history. Each question still starts a fresh CLI conversation, so history is display-only and no context is carried between turns. Two new editor tests cover reload restoration and the panel behavior; all 19 editor tests and the docs check pass. Streaming Claude text and tools remains open. Next is C · Controls.

## 2026-12-17 · B · Labels

The sidebar hint now says “Read-only · One question at a time” for the local provider, the diff command is renamed **Review Active File Changes** in the manifest and both READMEs, and the official extension and CLI terminal launch paths keep distinct labels. Seventeen editor tests passed and the docs check passed. A packaged 0.5.0 VSIX installed in a clean Windows profile and passed activation, command registration, selection and cloud-default checks. The full B acceptance check in a real VS Code window — requesting an edit, identifying both launch paths and navigating staged and unstaged diffs — remains to be done interactively. Next is C · Conversation.

## 2026-12-17 · CLI rendering

The interactive CLI keeps input, progress and context separate from the conversation. It wraps multiline drafts, pages through recent output, and renders tool outcomes, streamed Markdown and approval prompts. The local branch also includes background proposals with explicit review. Windows library tests and Linux pseudo-terminal checks covered draft reflow, three mobile resize runs and restarting after a write. A physical phone over SSH remains untested. Next is the VS Code conversation and review experience.

## 2026-12-17 · Rust toolchain

Made the stable channel explicit for desktop and mobile and linked the README badge to the selected toolchain. The compiler and `rustup check` reported Rust 1.100.1, current stable at the check. `rustc --help` identifies 2024 as the latest stable language edition. The badge check now reads the channel from the toolchain file. Checked both crates on Windows. Upgrading rustup itself is separate. Next is B.

## 2026-12-17 · Visibility 1 · README badges

[First-visit update](https://github.com/cameronfenton/lithocode/actions/runs/50140409980) rendered on GitHub at 390 and 1420 pixels. Added linked build, release, license and Rust edition SVGs to the root README. Checked SVG responses, accessible names and link targets. The build and release badges use Shields.io and may briefly lag GitHub. Next is B after both branches pass.

## 2026-12-17 · Visibility 1 · First visit and baseline

Billing commit `082ab3d` passed on [dev](https://github.com/cameronfenton/lithocode/actions/runs/50135368625) and [main](https://github.com/cameronfenton/lithocode/actions/runs/50136605854). The installed Windows terminal passed both modes and refused explicit API billing without a key. Replacing a same-version VSIX with `--force` updated the installed code.

Reworked the READMEs, added troubleshooting, contribution and security guides, issue forms, PR template and an original social preview. A clean clone and separate Cargo install on Windows reached an existing Basalt 0.8.0 server running Qwen4-35B-A3B at 128K. Tested status, a reply without tools and read-only manifest inspection. Other servers and a fresh GPU installation are untested. Checked external links, YAML, local anchors, alt text and preview dimensions. Next is B.

At the first public check the repo had **2 stars**. Downloads were **32 APK and 29 VSIX** for v0.4.0 and **28 APK** for v0.3.0, excluding checksums. Automated download checks contribute to these counts. Views, unique visitors, clones and unique cloners were unavailable (HTTP 401). Record these privately from **Insights → Traffic** at least every [14 days](https://docs.github.com/en/repositories/viewing-activity-and-data-for-your-repository/viewing-traffic-to-a-repository) and review monthly. The Marketplace and Open VSX had no exact Lithocode match.

Repository administration was unavailable. Use the **About** gear for the description “Local AI coding agent for developers using VS Code, the terminal and Android. Run your own model and review edits before applying them. Written in Rust.” Topics are `local-llm`, `ai-coding-agent`, `vscode-extension`, `rust`, `cli`, `code-review`, `android`, `local-ai`, `developer-tools`, `terminal`, `mcp-client` and `privacy`. Leave Discussions off in **Settings → General → Features**. Upload the [1280×640 PNG](docs/assets/social-preview.png) under **Settings → General → Social preview → Edit**. Set the homepage after Pages is live.

## 2026-12-17 · A · Claude billing

[Roadmap commit c54b7ba](https://github.com/cameronfenton/lithocode/actions/runs/50133785126) passed. GitHub rendered both READMEs at 390 and 1420 pixels and the published asset checksums matched. Reproduced inherited API billing with a synthetic key in the CLI and installed VSIX. The Claude launcher now removes the variable by default. The explicit flag and machine setting require a key. Diagnostics, panel and confirmation identify the mode.

Windows native fixtures exercised all launch actions, missing keys, Codex isolation and diagnostics. Sixteen editor tests passed. In real Windows VS Code, a packaged VSIX showed both modes, sent the expected environment to fake Claude and warned before opening a stub extension. No real key was configured, so no paid comparison ran. Next is Visibility 1.

## 2026-12-17 · Roadmap and baseline

Consolidated the [ordered work and acceptance checks](ROADMAP.md) and separated this history. After fetch, `git log origin/main..origin/dev` was empty. Both branches pointed to `80ea2b6`. Push runs [dev](https://github.com/cameronfenton/lithocode/actions/runs/50083426606) and [main](https://github.com/cameronfenton/lithocode/actions/runs/50093652859) passed after a previous dev failure. [Scheduled checks](https://github.com/cameronfenton/lithocode/actions/runs/50103441066) passed too.

Inspected the launcher, manifests, extension, loaders, restart test, surveys, dependencies, workers, MCP and hunk tests. Verified the latest release is v0.4.0. Rust formatting, Clippy, locked tests, release build, 14 editor tests and the offline MCP fixture passed on Windows in a clean worktree. No live provider, installed editor or device tests in this review. Four pre-existing local commits through `296d870` and an unstaged worker test were excluded. Next is A, the Claude billing guard.

## Earlier notes

These historical reports retain their original context. The roadmap supersedes their next steps. The proposal entry describes local work only.

2026-12-17 - Desktop formatting and recovery, worker budgets, checklist dependencies, local surveys and hunk review are in source. The 0.4.1 VSIX is a local test package. The public release is still 0.4.0. Test the installed VSIX on Linux and verify the Claude handoff on an authorized machine. For the next code increment, start with isolated write workers, conflict detection and rollback fixtures. Keep local inference as the default.

2026-12-17 - Added `/propose FILE TASK` and `/apply ID` for background edit proposals. Workers draft replacements as JSON, validate structure and size, then require human approval even in auto mode. Conflict detection refuses stale proposals. All tests pass including workspace, workers and hunk review. Next: isolated write workers with separate budgets, conflict resolution fixtures and rollback tests.

2026-12-17 - Formatting commit `36c702f` passed on both branches. The 0.4.1 VSIX adds a subscription handoff to Anthropic's extension. Twelve editor tests cover the desktop workflows including confirmation, missing extension and disabled cloud access. Verify browser sign-in on a clean host with an eligible account. No live subscription prompt was sent. Resume the desktop priorities above after this handoff.

2026-12-17 - Added a shared original 20 by 14 red panda to the interactive terminal, VS Code and Android. Windows unsigned APK assembly passed. Linux coverage now includes Android assembly, bridge pairing fixtures and a separate installed VSIX script. Real Linux desktop, Tailscale, phone and signing tests remain open. Named and automatic session loaders now share version checks, a 32 MB bound and tool result matching. Complete the interruption test with a real side effect before marking step 2 done. Next investigate a trusted local MCP transport with explicit read grants.

2026-12-17 - `bb1fa9c` passed dev including Ubuntu APK assembly. The next increment covers list rendering, recovery after a file write, local stdio MCP, read-worker limits, task dependencies, permission revocation during approval, local surveys and per-hunk edit decisions. Tests use local fixtures. Open work includes isolated write workers, OS sandboxing, VS Code hunk review and mobile formatting. A follow-up passed ten consecutive optimized Linux terminal runs in a local container after moving survey input away from a window resize. The previous Ubuntu job timed out in the PTY test. The follow-up adds a Linux process restart test in `tests/restart_pty.py`, typed survey answers, and bounded paginated MCP discovery including prompts.

### Desktop and Android updates after 0.4.0

- The terminal supports slash completion, automatic and manual summaries, optional text draft recovery and read-only workers with phase and step counts. Tests cover stalled token counting, streaming and shell cancellation. The editor cancellation suite also covers startup health checks. Exercise disconnections on real SSH hosts.
- Mobile SSH resize events redraw the prompt without clearing the transcript. Unit tests cover narrow widths, Unicode and rotation. Linux CI runs a PTY test with a local fixture server. Physical phone and SSH host combinations still need testing.
- Windows and Linux CI run Rust and VS Code runner tests and install release binaries into a fresh directory. The packaged VSIX passed activation, command registration and selection checks in a clean Windows profile with cloud access off.

- The VS Code active file review command compares staged and unstaged edits. Provider diagnostics suppress account output. Test actual review navigation in the editor and provider checks with authenticated clients.
- Android migrates legacy tokens to Keystore encryption. The unsigned build checks compilation, packaging and alignment without signing credentials. Failed and cancelled requests restore text into an empty composer. Verify upgrade, token clearing and reconnection on a physical device.

- Ctrl+R supports fuzzy recall. The /history pager wraps the current conversation for narrow screens and toggles tool results. Long-term scrollback beyond retained context remains open.

- The Android client uses a Rust library for routing, direct and bridge messages, bounded history and response parsing. Native Android code handles UI, TLS, image capture and Keystore. ARM64 iOS device and simulator type checks cover the shared core. The [iOS feasibility notes](mobile/README.md) track the remaining native work.

### Version 0.4.0

- Desktop and VS Code share the Rust CLI. Local requests are the default. An explicit handoff supports installed Codex and Claude Code clients, provider login, account status and one-shot prompts. Access and billing come from the official clients. An installed CLI alone does not establish entitlement.
- The VSIX supports a selection draft, local streaming, stop control, provider selection and terminal launch. Verified activation, command registration, selection, default-off cloud settings and a live local request. Paid cloud execution, enterprise policies, remote extension hosts and interactive approval flows need separate acceptance tests.
- Project task lists, undo and redo in the prompt, substring recall, ephemeral chat, JSON error reporting and atomic final-answer output are available.

### Earlier desktop additions

Explicit project guidance, user Markdown skills, read-only side questions, clipboard copy and conversation rewind are implemented on the desktop. Remaining work includes nested instruction precedence, skill discovery in trusted repositories, executable hooks, remote MCP and persistent session trees.

### Version 0.3.0

- Delivered the signed Android client, Tailscale direct access, optional authenticated bridge, named session snapshots, transcript search, Markdown exports, turn trimming, typed file mentions and read-only Git reviews.
- Verified release signing, Android manifest, desktop-to-tailnet vision requests, local bridge authentication, text and vision. Physical Android testing is pending. Test keyboard insets, image URI permissions, reconnection, cancellation and upgrades on real devices.
- Next mobile milestones include device verification of Keystore migration, QR pairing, streaming responses, synchronized history and recovery after process death. Remote writes remain disabled.
- Named snapshots provide branching by copy. Add an interactive tree, automatic summaries and recovery of interrupted turns. Git review still needs inline comments, per-hunk actions and large-diff pagination.
