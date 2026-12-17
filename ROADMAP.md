# CLI harness roadmap

## Active development order

Prioritize polish and reliability, then workflow parity with Codex and Claude Code, then release readiness. Lead with the desktop CLI and VS Code. Share Rust logic for sessions, permissions and tool execution where practical. Keep terminal and webview presentation specific to each client. The verification priorities below describe risk and do not reorder this queue.

| Order | Deliverable | First acceptance check |
|---|---|---|
| 1 | Response formatting | Stream split Markdown, code fences and tables. Check narrow views, inert model output and unchanged machine output. |
| 2 | Persistent sessions and recovery | Interrupt a tool turn, restart and recover the last consistent state without repeating a write. Load a legacy snapshot. |
| 3 | MCP and plugins | Discover a trusted local read tool, revoke it and verify denial after reconnect. |
| 4 | Parallel agents and task orchestration | Assign isolated edits with budgets, cancel one worker and review conflicting results. |
| 5 | Permissions and sandboxing | Exercise denied paths, child processes and network isolation on Windows and Linux. |
| 6 | Interactive clarification and surveys | Collect ordered answers, allow corrections and resume the waiting task once. |
| 7 | Per-hunk review and approval | Accept one hunk, reject another and preserve unrelated edits when the file changes. |

Stabilize the current feature set for v0.5.0, then ship small, frequent releases. Check clean installs, packaged extension activation, upgrade compatibility, release notes and artifact hashes before publishing. The entire queue need not ship in v0.5.0.

### Resume on dev

Start with `git status -sb`, `git log -3 --oneline` and the latest Actions results for both branches. Update this checkpoint with each work increment, including tests, limitations and the next concrete task. Keep credentials and private transcripts out of progress notes.

2026-12-17 - Desktop formatting and recovery, worker budgets, checklist dependencies, local surveys and hunk review are in source. The 0.4.1 VSIX is a local test package. The public release is still 0.4.0. Test the installed VSIX on Linux and verify the Claude handoff on an authorized machine. For the next code increment, start with isolated write workers, conflict detection and rollback fixtures. Keep local inference as the default.

2026-12-17 - Added `/propose FILE TASK` and `/apply ID` for background edit proposals. Workers draft replacements as JSON, validate structure and size, then require human approval even in auto mode. Conflict detection refuses stale proposals. All tests pass including workspace, workers and hunk review. Next: isolated write workers with separate budgets, conflict resolution fixtures and rollback tests.

## Capabilities used during development

Whenever a contributor uses a useful agent capability to build Lithocode, add it here or update its existing entry. Record the user workflow, current support and a reproducible acceptance check. Keep external development tools distinct from product features.

| Capability | Current support | Next acceptance check |
|---|---|---|
| Reusable skills and project instructions | Explicit Markdown skills and instruction files | Select a trusted repository skill with supporting files. Reject path escapes and show which instructions applied. |
| MCP and plugin discovery | Source CLI lists trusted local stdio servers, tools and resources and calls explicitly granted read tools. Offline fixtures cover disconnects and revocation. | Verify prompt discovery and pagination against an installed server. Add interactive grants. Test a real server before allowing model-selected calls. |
| Parallel agents and model selection | External lower-cost agents own separate CLI and editor changes. The lead reviews integration and handles permissions. Built-in read workers share one local model with independent step and output limits. | Test separate model budgets, isolated worktrees and conflicting edits. |
| Priority surveys and handoff | External development surveys feed the ordered queue and dev checkpoint above. Source CLI supports editable project tasks, dependency checks and local multiple-choice surveys with a review draft. | Resume from the checkpoint in a fresh session and verify the first unfinished item and its tests. |
| Scheduled jobs and CI repair | GitHub workflow checks the repository. The Windows repair task is external to the CLI. | Diagnose a failed run, test an isolated fix, check the resulting commit on GitHub and report recovery without repeated pushes. |
| Browser and desktop automation | External browser checks and an isolated VSIX smoke test | Inspect an approved page at phone and desktop widths, record rendering problems and repeat after repair. |
| Web research and connected services | Explicit CLI handoff and a source VS Code command opening the official Claude Code UI. External development checks use provider documentation and the installed extension manifest. | Retrieve approved documentation with source links. Verify offline mode and show when any workspace data leaves the device. |
| GitHub release and documentation checks | Automated checks for rendered READMEs, parent-directory links, icons, downloads, tags and checksums | Detect a broken anchor or stale release link in a fixture and identify the exact branch and commit. |
| Session continuity and steering | Summaries, optional drafts, cancellation and read-only side questions | Recover an interrupted tool turn and accept new instructions without replaying completed edits. |
| Shared pixel art | Development uses a hand-authored pixel grid. Source apps load the same packaged PNG. | Check 1x and 2x scaling and ensure the mascot never overlaps controls at high font sizes. |
| Cross-platform packaging | Windows and Linux build scripts, local Alpine Linux container checks and isolated VS Code test profiles | Exercise Linux signing with a temporary key and installed VSIX activation on a clean desktop. |
| Local diagnostics | Source builds include an offline `litho --doctor` report. | Synthetic invalid settings test redaction. Verify clean installs on each OS. |

## Delivery tracker

Each milestone starts on `dev`, passes formatting, lint, tests and a release build, then goes to `main`. This is a living inventory. A row stays open until the listed workflows are tested. Hosted services require separate provider access and infrastructure.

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
- Next priorities are packaged VSIX tests on clean Windows and Unix hosts, signed desktop binaries, tool isolation and per-hunk review. Keep cloud configuration separate from repository defaults.

### Earlier desktop additions

Explicit project guidance, user Markdown skills, read-only side questions, clipboard copy and conversation rewind are implemented on the desktop. Remaining work includes nested instruction precedence, skill discovery in trusted repositories, executable hooks, remote MCP and persistent session trees.

### Version 0.3.0

- Delivered the signed Android client, Tailscale direct access, optional authenticated bridge, named session snapshots, transcript search, Markdown exports, turn trimming, typed file mentions and read-only Git reviews.
- Verified release signing, Android manifest, desktop-to-tailnet vision requests, local bridge authentication, text and vision. Physical Android testing is pending. Test keyboard insets, image URI permissions, reconnection, cancellation and upgrades on real devices.
- Next mobile milestones include device verification of Keystore migration, QR pairing, streaming responses, synchronized history and recovery after process death. Remote writes remain disabled.
- Named snapshots provide branching by copy. Add an interactive tree, automatic summaries and recovery of interrupted turns. Git review still needs inline comments, per-hunk actions and large-diff pagination.

### Input and interaction

| Workflow | Shipped | Remaining acceptance checks |
|---|---|---|
| Screenshots | Clipboard bitmap input, image files, repeated CLI attachments and visual model requests | Graphical clipboard matrix across Windows Terminal, WSL, SSH, Wayland and macOS. Test terminal-specific drag and drop and inline previews. |
| Long prompts | Bracketed paste and clipboard text, compact labels, one-key removal, editable draft, stash, history, newline, cursor movement | External editor, selection, Vim bindings, queue prompts during generation and recover drafts after crashes. |
| Transcript | Streamed text and tool events with basic desktop formatting | Scrollback, collapsible tools, richer Markdown, accessibility, themes, configurable keymap, notifications, voice and speech input. |
| Automation | JSON results, JSONL events, step ceilings, editor RPC | Strict output schemas, stream input, cancellation deadlines, reproducible retries, budgets, event replay and stable error codes. |
| Voice prompts | Not started. Target is voice input and speech-to-text transcription in every flow: desktop CLI, VS Code extension, Android and iOS clients, bridge and automation entry points. Feasibility of on-device versus hosted transcription is still open. | Measure transcription accuracy and latency per platform. Verify offline mode sends no audio off-device and that voice output never auto-submits without confirmation. |
| Sketch to prompt | Not started. Whiteboard-style sketch canvas in the mobile and desktop clients: the user draws what they want, submits the sketch with a prompt, and the agent interprets it. Before acting, the agent must survey the user about the sketch, confirm its interpretation and only then proceed. | Test sketch capture, submission and interpretation on real devices. Verify the agent always asks clarifying questions and waits for explicit approval before any edit or tool call. |
| Response formatting | Source CLI styles headings, code and pipe rows. Source VS Code renders basic Markdown and tables on completion. Mobile parity remains open. | Verify formatting parity across all four surfaces. Test Markdown, code blocks, tables, lists and inline elements on each platform. |
| Artifact serving | Not started. Target is better support for image generation prompts and other artifacts (files, links, media). Generated outputs should be easily linked, served or accessed from any client. | Test artifact creation, linking and serving across CLI, VS Code, Android and iOS. Verify generated images, files and links are accessible and properly referenced. |
| Bridge workspace context | Read-enabled source builds give the model the working directory and project name when tools are available. Tool-free requests omit host metadata. | Verify relative paths with a live model on Windows and Linux. |
| Tool call formatting and serving | Source bridge returns up to eight bounded read results. Shared mobile code labels failures and truncated output. | Test long results on a phone and add expandable output with links in each client. |
| Bridge permission controls | Host policy narrows read tools and file subtrees between turns. Policy changes invalidate saved sessions. | Test live revocation during generation and add host-side per-action approvals. |
| Android connection profiles | Not started. Target is for the Android app to save multiple connection profiles (different servers, tokens, modes) and switch between them easily. | Test profile creation, switching and persistence. Verify tokens are encrypted and profiles survive app restarts. |
| Formatting robustness tests | Rust and Node fixtures cover split fences and streaming. Editor tests cover malformed tables, literal HTML and long replies. | Build test suites covering Markdown, code blocks, tables, tool call display, artifact links and structured output on each platform. Verify consistent rendering and no regressions. |
| SSH TUI rendering | Not started. The current TUI looks horrible over SSH: no color scheme visible, TUI options render at the top instead of the bottom, scrolling does not work, and multiline input gets cut off. Review and fix the terminal rendering for remote sessions. | Test the TUI over real SSH connections at various widths and terminal types. Verify colors render, options stay at the bottom, scrolling works and multiline input is not truncated. |

### Permissions

Shipped read-only planning, interactive per-action approval, explicit YOLO execution and local audit logging. Source builds support user-local tool and path denials. OS-level sandboxing remains open. Test rollback, network isolation and untrusted project configuration before unattended use.

### Cross-harness backlog

| Track | Scope and exit criteria |
|---|---|
| Tasks | Interactive clarification, editable plans, checklists, dependency graphs, scheduled routines, background processes and a task monitor. Resume interrupted work without repeating completed actions. |
| Project context | File picker, repository maps, LSP symbols and diagnostics, nested instructions, user preferences, memory inspection, imports and scoped overrides. Demonstrate trust boundaries on a hostile checkout. |
| Change control | Per-hunk acceptance, annotated review, checkpoints, rewind, branch isolation, pull request review, issue context, conflict recovery and CI checks. Preserve edits made outside the agent. |
| Extensibility | Local and remote MCP transports, tools, prompts, resources, OAuth, registry, skills, hooks, custom agents and signed plugin updates. Test revocation and disconnected servers. |
| Agent orchestration | Parallel read workers, worktree writers, delegation, handoffs, task steering and budgets. Show provenance and resolve conflicting edits before merge. |
| Runtime | Shell streaming, persistent terminals, background jobs, PTYs, process-tree cleanup, filesystem and network isolation, permission policies and audit export. Verify denial before execution. |
| Providers | Model catalog, profiles, authentication, routing, fallback, reasoning controls, context meters, caching, cost reports, local and hosted providers. Preserve offline-by-default behavior. |
| Connected workflows | Optional browsing, retrieval, browser automation, remote sessions, web and mobile handoff, IDE integrations, SDKs, CI bots, shared sessions and team policy. Verify explicit consent before transmission. |
| Distribution | Installers, shell completion, diagnostics, telemetry controls, signed releases, updates, rollback, SBOM, cross-platform packaging, benchmark corpus and compatibility matrix. Exercise clean installs on each OS. |

Reference workflows come from [Codex CLI](https://developers.openai.com/codex/cli/features/), [Claude Code interactive mode](https://code.claude.com/docs/en/interactive-mode), [Claude Code extensions](https://code.claude.com/docs/en/features-overview) and [OpenCode TUI](https://opencode.ai/docs/cli/tui/). Product-specific hosted services and proprietary assets are outside the local executable.


## Verification plan

The initial Rust release targets local inference. The comparison covers the [Codex CLI](https://developers.openai.com/codex/cli/features/) and [Claude Code extension model](https://code.claude.com/docs/en/features-overview). Recheck each reference when implementing a milestone. These are capability targets, with independent implementation and tests.

| Priority | Current boundary | Deliverable and release check |
|---|---|---|
| P0 | Local read, search, edit, create, shell and single-file undo | Test approval refusal, indirect paths, interrupted writes, changed files and shell termination on Windows and Unix. Add isolated command execution, network policy, scoped permissions and reviewable audit records. Verify denied operations leave no changes. |
| P0 | Single conversation with token counting and turn eviction | Restore interrupted turns safely, migrate saved conversations, add an interactive session picker and compact summaries. Replay fixtures at each context limit without orphaned tool results. |
| P0 | Blocking model transport and editor requests | Make cancellation immediate during connection, streaming and tool execution. Reject overlapping turns. Add versioned event schemas, exit codes, retry limits and machine-readable errors. Test with a stalled server. |
| P0 | Interactive terminal and JSON-RPC bridge | Exercise keyboard navigation, paste, resize, Unicode, session recovery, calibration and approval previews in real PTYs. Check compatibility against previous editor transcripts. |
| P1 | Basic file tools and diffs | Add patch sets, transactional review, checkpoints, Git status, worktree isolation and review of staged changes. Prove rollback preserves unrelated user edits. |
| P1 | Simple config and system instructions | Add hierarchical project instructions, trust prompts, named profiles, plan-only execution, custom commands and reusable skills. Test precedence and malicious repository fixtures. |
| P1 | Fixed built-in tools | Add permissioned MCP clients, hooks, plugin manifests, typed tool discovery and resource limits. Test hostile output and disconnected servers. |
| P1 | One local agent | Schedule read-only research workers and isolated write workers with budgets, cancellation, ownership and merge review. Measure conflict rate and time to verified completion. |
| P2 | Text and image input on a single model endpoint | Add fuzzy file selection, model selection, provider adapters, opt-in search and network controls. Verify offline mode sends no external requests. |
| P2 | One-shot JSON and stdio | Extend JSONL for CI with schema-constrained final answers, SDK examples, IDE adapters, background jobs, notifications and explicit remote handoff. Test reconnect and secret redaction. |
| P2 | Local timing and calibration | Add task suites measuring correctness, tool latency, memory, long-context performance and cold start. Publish reproducible platform builds, dependency notices, SBOM and signed updates. |

Keep model-dependent benchmarks separate from deterministic tests. Require an explicit trust decision before enabling integrations that can send workspace data off-device.
