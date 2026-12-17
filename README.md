# <img src="vscode/media/lithocode.png" width="42" alt=""> Lithocode

**A local AI coding agent for the terminal, VS Code and Android.** Run a compatible model on your computer, ask questions about a repository, and review edits before they land. The Rust CLI uses local inference by default. Cloud handoff is optional.

**Current focus** is desktop CLI and VS Code reliability. See the [development order](ROADMAP.md#active-development-order).

[Quickstart](#quickstart) | [VS Code](#vs-code-and-official-provider-clis) | [Android](#android-over-tailscale) | [Releases](https://github.com/cameronfenton/lithocode/releases) | [Roadmap](ROADMAP.md)

The source builds share a small red panda in the VS Code and Android headers and on the interactive CLI welcome screen. It stays out of prompts and transcripts. Narrow views hide it. Set `NO_COLOR=1` to hide terminal artwork.

## Quickstart

Install [stable Rust](https://rustup.rs/) and start a local model server with at least 16K context. Lithocode expects Basalt-compatible `/health`, `/v1/messages/count_tokens` and streaming `/v1/messages` endpoints. It connects to `http://127.0.0.1:8080` by default. Set `LITHO_URL` for another loopback address.

```sh
git clone https://github.com/cameronfenton/lithocode.git
cd lithocode
cargo install --locked --path .
litho --status
litho --plan -p "Trace a prompt from the terminal to the model. Which files handle cancellation?"
```

Run `litho` in your own project to start an interactive session. Try these commands in the current source build.

| Goal | In chat |
|---|---|
| Find a bug without editing files | `/plan` then ask how to reproduce it |
| Investigate a second question in parallel | `/spawn Find where session files are saved` then `/jobs` |
| Review a change from a phone over SSH | `/changes` then `/review` |
| Read earlier replies on a narrow screen | `/history` then press **t** to expand tool output |
| Save a conversation before experimenting | `/branch before-refactor` |

**Prefer a packaged client?** [v0.4.0](https://github.com/cameronfenton/lithocode/releases/tag/v0.4.0) includes the signed Android APK and VS Code extension. The source build adds the Rust mobile client, worker monitor, history viewer and active file diff review.

If Lithocode helps you ship a fix, [star the repository](https://github.com/cameronfenton/lithocode) or [share a reproducible issue](https://github.com/cameronfenton/lithocode/issues) with your OS, terminal and model configuration. Remove tokens and private project details first.

## VS Code and official provider CLIs

[Download the 0.4.0 VSIX](https://github.com/cameronfenton/lithocode/releases/download/v0.4.0/lithocode-0.4.0.vsix). Install the Rust CLI on the workspace host using the [quickstart](#quickstart). In VS Code run **Extensions: Install from VSIX**, choose the file and open a trusted folder. The [extension source and setup guide](vscode/README.md) live in this repository.

The sidebar opens in local mode. Right-click selected code and choose **Ask About Selection** to prepare a draft. Ctrl+Enter submits one question. The local sidebar uses read tools. Open **Terminal** for interactive editing and conversation history. Each sidebar question starts fresh.

![Lithocode VS Code sidebar showing a local model reviewing the Android client](vscode/media/local-review.png)

*Source build preview with a real local model response to a question about this repository.*

### Claude subscription in VS Code

The 0.4.1 extension source adds [Open Claude Code](vscode/README.md#claude-subscription-without-a-local-server). This opens Anthropic's official extension for sign-in and chat without Basalt or the Rust CLI. The published 0.4.0 VSIX only offers CLI handoff.

### Optional cloud handoff

Install the official Codex CLI or Claude Code separately. Select an approved account in that CLI. No local inference server is needed for these commands.

**Claude billing in source after v0.4.0** defaults to **Claude sign-in**. Lithocode removes `ANTHROPIC_API_KEY` from the Claude CLI environment, including Terminal, login and status checks. It leaves other providers alone. Older builds can pass the key through. Rebuild the CLI and extension to get both protections.

For deliberate **API key** billing, add `--use-api-key` to one Claude invocation or enable the machine setting `lithocode.claudeUseApiKey` in VS Code. The key must already be present on the workspace host. Never paste it into a prompt, command or project file. Compare `litho cloud claude --doctor` with `litho cloud claude --doctor --use-api-key` for redacted status. Offline `litho --doctor` shows the default. These labels describe the launch mode. Check account, gateway and billing settings with your provider.

```sh
litho cloud codex --status
litho cloud codex --login
litho cloud codex
litho cloud claude --status
litho cloud claude --login
litho cloud claude
```

Pipe a question to `litho cloud codex --ask` or `litho cloud claude --ask` for one-shot use. Codex uses ephemeral execution with a read-only sandbox. Claude Code uses plan mode with Read, Grep and Glob as the built-in tools. Interactive launches follow the official client's normal permissions. No Lithocode YOLO flag is forwarded. Provider configuration, project instructions, hooks and connected servers may still apply.

For VS Code, enable `lithocode.allowCloud` on the workspace host only where permitted. Select the provider, then choose **Sign in** for the official login flow. Each cloud action requires confirmation. **Open Claude Code** launches Anthropic's separate extension. Its environment and billing are independent, so Lithocode warns if it detects a key. Lithocode never falls back to cloud when local inference fails.

**Workplace use** requires an approved account, repository and provider configuration. Check billing and data retention with your administrator. A personal subscription does not confer permission to upload work code. API credentials, gateways or environment settings can change where requests go and who pays. Verify the official CLI's status before sending data. See [Codex authentication](https://developers.openai.com/codex/auth/), [Claude Code authentication](https://code.claude.com/docs/en/authentication) and [Claude Code usage terms](https://code.claude.com/docs/en/legal-and-compliance).

### Tasks and automation

- Use `/task TEXT`, `/tasks`, `/done ID`, `/reopen ID` and `/drop ID` for the current project's local checklist.
- Ctrl+Z and Ctrl+Y undo and redo draft edits. Ctrl+R recalls the latest matching prompt, then tries fuzzy matching.
- `litho --ephemeral` disables automatic session restore, conversation persistence and stored task commands. It still honors configuration and records auto-approval audit entries.
- `--output-last-message PATH` atomically writes the final local answer, replacing the selected file on success. Use `--json` or `--jsonl` for machine-readable errors and check the process exit code.


## CLI configuration

Use `litho --help` for flags and `/help` in chat. One-shot mode accepts piped text and defaults to read access. Only an explicit --yolo flag enables one-shot changes. Use `none` to disable tools. Interactive `ask` requires confirmation for changes and commands. **Auto mode runs commands with your full account privileges.** File filters do not sandbox commands. Only use auto in a trusted, isolated environment. Sessions and auto-approval logs are plaintext and may contain source code and command output. Keep the settings directory private.

`litho --bench` measures model throughput and writes calibration data. Use `--context 32 --save-default` to persist a 32K working budget. Settings live under `LITHO_HOME`, defaulting to `~/.lithocode` with legacy settings support. Example `config.json` with project overrides and higher-priority CLI flags

```json
{"defaults":{"budget":64,"mode":"low","tools":"read"},"projects":{"E:/work/app":{"budget":32}}}
```

Run `litho-editor --help` for the newline-delimited JSON-RPC bridge. Start with `{"jsonrpc":"2.0","id":1,"method":"initialize"}`. The editor allows only none or read access. Cancellation tests cover stalled model health checks, token counts and streamed responses.

## Select permissions

Use `litho --plan` or `/plan` for a read-only implementation plan. Use `/plan off` to return to approval prompts.

**YOLO mode** automatically approves edits and unsandboxed commands under your OS account. Use it only in an isolated environment you trust. Run `litho --yolo`, or explicitly opt in for one task with `litho --yolo --max-steps 8 -p "Run the tests and fix the failure"`. In chat, `/yolo` toggles the mode and `/yolo off` returns to ask. The prompt shows the active mode. Auto-approved actions are recorded in the project-specific `*.actions.log` beneath the settings directory. A failed log write blocks the action. The flag never modifies the defaults. Editor requests cannot select YOLO.

### Local policy and diagnostics (source builds after 0.4.0)

Run `litho --doctor` for offline JSON diagnostics. To narrow workspace tools, put a `policy.json` in `LITHO_HOME` (default `~/.lithocode`). For example, this disables search and excludes two project-relative subtrees.

```json
{"denyTools":["search"],"denyPaths":["private","data/raw"]}
```

Optional `projects` entries map existing absolute project directories to additional denials with the same keys. Invalid configuration blocks workspace initialization. Any path denial also disables the unsandboxed shell tool. Restart desktop sessions after edits. These controls apply to workspace tools. They do not sandbox the OS, external CLIs, manual attachments or editor selections.

The authenticated bridge checks the policy between turns and drops saved context when permissions change. Only enable `--read` if you trust the paired client and model with the project. When read tools are available, the model receives the host directory and project name. The response keeps `answer` and adds `tools` with up to eight read results of 4 KiB each. The shared mobile client displays these beneath the answer. Existing APKs display just the answer.

## Local workflows in source builds after v0.4.0

- Use `/survey TASK` for up to four clarification questions from the local model. Only the task goes to the question generator. Choose with arrows and Enter, type `=` followed by a custom answer, or cancel with Esc. Review the assembled draft, add corrections and press Enter to send. No tools run during the survey.
- Set per-worker limits with `/spawn --steps 3 --tokens 512 Inspect startup`. Each read-only worker has at most eight steps and 2,048 output tokens per generation. The parent's context budget still applies. See active limits in `/jobs`.
- Rename a checklist item with `/edit-task 2 Run tests`. Use `/depends 2 1` to require task 1 before task 2, and `/unlink-task 2 1` to remove the dependency. Cycles and premature completion are rejected.
- In ask mode, separated changes within one replacement can be approved individually. Large changes and edits with more than 24 hunks use one approval. Lithocode checks for file changes before writing and records the approved changes together for `/undo`. A changed local policy blocks further tool calls in an existing workspace. Restart to load the new policy.

### Local MCP servers

Use the [stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) with a trusted server you installed. Add `mcp.json` under your private Lithocode home outside the workspace. Replace the placeholder with an absolute executable path and configure only trusted arguments.

```json
{"notes":{"command":"/absolute/path/to/server","args":[],"readTools":["lookup"]}}
```

`litho mcp` lists configured names without starting servers. Run `litho mcp notes tools`, `litho mcp notes resources` or `litho mcp notes call lookup '{"q":"example"}'` to start a temporary process. Interactive `/mcp` accepts the same arguments. No model server is needed for the standalone commands. Use `litho mcp notes prompts` to discover named prompts. Discovery follows up to 16 pages and limits the catalogue to 1 MiB. Remove a grant from `readTools` to revoke it. Calls require a matching read-only annotation and recheck configuration before dispatch.

**Trust the executable and every argument.** Servers run under your OS account and can access files and networks. Annotations are declarations, not isolation. Avoid secrets in command-line arguments. Results display locally and are never automatically sent to the model. Responses are limited to 1 MiB per line with a ten-second session timeout.

## Reading replies in source builds after v0.4.0

The interactive terminal streams prose and styles headings, pipe-delimited rows and fenced code with basic line coloring. Set `NO_COLOR=1` to disable reply styling. Markdown markers stay visible. One-shot and JSON output are unchanged. The [VS Code sidebar](vscode/README.md) formats completed replies.

## Paste images and long text

Start `litho`, copy a screenshot, then press **Alt+V** or **Ctrl+V**. If your terminal intercepts the shortcut, type `/paste` and press Enter. The image appears as a label. Type your question and press Enter to send. Use `/image "C:\work\screen shot.png"` to load a file into an empty draft. A vision-capable server is required. Images are sent to the configured loopback endpoint and may be stored in local session history.

Paste multiline text or more than 256 bytes to see a compact label. Backspace after a label removes it as a unit. The full text goes to the model when submitted. Each paste can contain up to 8 MB. Model context limits still apply. If a request fails, edit the retained draft and retry. A pasted slash command is treated as prompt text.

| Keys | Action |
|---|---|
| Left, Right, Home, End, Delete | Edit the draft |
| Alt+Enter | Insert a newline when the terminal passes the modifier |
| Ctrl+S | Swap the draft with a stashed draft |
| Ctrl+U | Clear the draft |
| Up, Down | Recall earlier prompts with their attachments |
| Tab | Complete a slash command, choose a file after @ or cycle context budgets |

```sh
litho -i before.png -i after.png -p "Compare these screenshots"
litho --jsonl --max-steps 8 -p "Explain the test failures"
```

Attach up to four images. JSONL writes one event per line and ends successful turns with a result event.


## Android over Tailscale

[Download the signed Android 0.4.0 APK](https://github.com/cameronfenton/lithocode/releases/download/v0.4.0/lithocode-0.4.0.apk) and [SHA-256 checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.4.0/lithocode-0.4.0.apk.sha256). Android 8 or newer is required. The app supports multiline prompts, clipboard text and images, image selection and selectable replies. It connects by HTTPS to a Tailscale DNS name. It does not run the model on the phone.

1. Connect the computer and Android device to the same tailnet. Start the local model server.
2. Choose one connection method below. Keep pairing information private.
3. Install the APK and open **Setup**. Enter the server address, including the HTTPS scheme and port. Send a test prompt. Open **Setup** again to change settings.

**Direct model access** uses an existing Tailscale Serve HTTPS route on port 8443 to a compatible local Messages server. Run `./android/connect.ps1 -Direct` on Windows to display the address locally. Leave the token empty. Direct mode uses tailnet permissions, has no workspace tools and retains up to eight recent text turns in memory. Restrict the route to trusted devices using Tailscale access controls. This option does not create or secure the route for you.

**Optional authenticated bridge** uses port 8446. Install the Rust binaries, then run `./android/connect.ps1` in PowerShell. Run `./android/connect.ps1 -Pair` locally to display the HTTPS address and token. Windows may require an administrator to configure Serve. If so, run `tailscale serve --bg --https=8446 http://127.0.0.1:8787` in an elevated terminal once and rerun the script as your regular user. Use `-Read` only to share the current project's read tools. The bridge defaults to no tools and never enables shell or writes. It serializes turns, checks a bearer token and expires idle conversations on the next request after 30 minutes. Restart the bridge after reboot. To disconnect, stop `litho-bridge` and disable that route with `tailscale serve --https=8446 off`.

The development app keeps the address in private preferences and encrypts the token with Android Keystore. Previously saved plaintext tokens migrate on first load. The Windows pairing script stores an encrypted token under the current user's local application data. Never publish pairing output. Cancel closes the client request and server generation may continue.

### Linux hosts

Use a current stable Rust toolchain, a native linker (for example `build-essential` on Ubuntu), Git and a UTF-8 terminal. Install with `cargo install --locked --path .` and put `$HOME/.cargo/bin` or your custom Cargo bin directory on PATH. Verify with `litho --doctor`. The local model runs separately. Desktop clipboard access requires a graphical session. Over SSH, use file attachments and terminal paste.

For Linux pairing install Tailscale, Bash, Python 3, OpenSSL, curl and iproute2. In the desired project run `bash /path/to/lithocode/android/connect.sh`, adding `--read` only for project read access. Use `--pair` separately to display private connection details or `--direct` for the existing model route. The Linux script stores the token as plaintext in a mode 600 file under `$XDG_CONFIG_HOME/lithocode` (default `~/.config/lithocode`). Keep it private.

### Build the APK

The source build uses the [shared Rust client](mobile/README.md) with Android views, Keystore and HTTPS. Use stable Rust, JDK 17 and the Android SDK with platform 35, build tools 35.0.0 and NDK 27.2.12479018 on Windows or x86-64 Linux. On Linux run the same Rust commands below and replace the final command with `bash android/build.sh --unsigned`. Set `ANDROID_HOME` or pass `--sdk PATH`. Omit `--unsigned` to sign with a private local key. Use the original signing key to update an existing installation.

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
cargo test --locked --manifest-path mobile/Cargo.toml
./android/build.ps1 -Unsigned
```

The unsigned build checks packaging and alignment without accessing signing credentials. For a signed build, omit `-Unsigned`. Set `ANDROID_HOME` before building or pass `-Sdk` to `./android/build.ps1`. The script takes the version from Cargo.toml, writes the APK under `target/android` and verifies its signature. Back up the private signing directory `~/.lithocode-signing` securely. Android updates must use the same signing key.

## Reusable instructions and side questions

Load a trusted project guide explicitly with `litho --instructions AGENTS.md` or `/instructions FILE`. Check the file before loading it. Use `/instructions` to inspect the active guidance and `/instructions off` to clear it. No project instructions are loaded automatically.

Save a reusable Markdown prompt as `skills/check/SKILL.md` in the settings directory. Discover it with `litho --list-skills` or `/skills`. Use `litho --skill check -p "Review this project"` or `/skill check Review this project`. Skills provide prompt text for one turn and do not grant extra permissions.

Use `/btw QUESTION` for a read-only side question with the current context. The answer appears in the terminal and the main conversation stays intact. Use `/copy` for the latest saved assistant reply. `/rewind 2` removes two conversation turns from memory. Use `/save` to persist the result. Rewind does not undo file edits.

## Sessions and review

| In chat | Effect |
|---|---|
| `/save NAME`, `/branch NAME`, `/sessions`, `/load NAME` | Save a named snapshot, list snapshots or restore one for this project and model |
| `/compact N` | Keep the latest N turns with their tool results |
| `/search TEXT`, `/export NAME` | Search the active conversation or save Markdown with images omitted |
| `/git`, `/changes`, `/staged`, `/branch`, `/branches` | Inspect local Git state |
| `/review` | Run a read-only review of bounded staged and unstaged diffs |
| `@src/main.rs` in a typed prompt | Include a file through the workspace read tool |

Named snapshots and exports are under `sessions` in the settings directory. A snapshot is a copy of conversation state. It does not create a Git branch or restore files. Review may omit files in large diffs.


## Recovery and review from source

Source builds validate named and automatic session files before replacing conversation history. Legacy snapshots with complete turns still load. Unknown versions, missing tool results and snapshots over 32 MB are rejected. Restoring a snapshot does not execute tools or undo disk changes.

Set `LITHO_RECOVER_DRAFT=1` to save unsent text locally after 300 ms of inactivity. Each project shares one plaintext draft under the Lithocode home directory. Avoid entering secrets with this enabled. Ctrl+U or submission clears the saved draft. Image drafts, text over 8 MB and ephemeral sessions are excluded. Recovered slash commands are treated as pasted data.

When context fills up, Lithocode tries one local summary of older turns before eviction. It retains the latest completed turn and current request when the summary fits. An unusable summary falls back to whole-turn eviction.

In the development VS Code extension, run **Lithocode: Review Active File Changes** to compare staged or unstaged changes in a trusted workspace.

Use `/history` to browse retained messages. Scroll with arrows, j/k, Page Up or Page Down. Home and End jump to either end. Press t to show or hide tool results and q to return to the prompt. Ctrl+R first finds the latest matching prompt, then tries fuzzy matching.

Use `/spawn TASK` for an independent read-only worker, `/jobs` for progress, `/result ID` for output and `/cancel ID` to stop a job. Up to three workers can run at once. Use `/summarize N` to condense older messages while retaining N recent turns.

Run `litho cloud codex --doctor` or `litho cloud claude --doctor` for a redacted CLI status check. A successful check does not establish paid access.

## Measurements

Windows, local Qwen4-35B-A3B, 128K capacity. Median wall time in milliseconds including process startup. Each command ran once to warm up and ten times for measurement.

| Task | Previous TypeScript CLI | Rust release | Speedup |
|---|---:|---:|---:|
| Help | 46.64 | 6.81 | 6.85x |
| Status JSON | 66.81 | 11.95 | 5.59x |
| Short fast-mode reply | 98.22 | 38.60 | 2.54x |

Run `cargo build --release --locked` then `python bench/timing.py target/release/litho.exe` on Windows. The same driver took `node dist/cli.js` for the previous build. It checks the short reply and prints all samples. These sequential measurements include warm caches. Longer generation, editing quality and model throughput need separate evaluation.

See [the roadmap](ROADMAP.md) for current limitations and planned work.

## License

GNU Affero General Public License v3.0 only. See [LICENSE](LICENSE).
