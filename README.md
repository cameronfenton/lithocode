# <img src="vscode/media/lithocode.png" width="40" alt="Lithocode pixel red panda logo"> Lithocode · Local AI Coding Agent for VS Code, Terminal & Android

<img src="docs/assets/red-panda-hero.png" width="1280" alt="Lithocode pixel red panda hero banner: a private local AI coding agent for VS Code, terminal and Android">

[![Main branch build status](https://img.shields.io/github/actions/workflow/status/cameronfenton/lithocode/ci.yml?branch=main&style=flat-square&logo=githubactions&logoColor=white&label=build)](https://github.com/cameronfenton/lithocode/actions/workflows/ci.yml?query=branch%3Amain)
[![Latest stable release](https://img.shields.io/github/v/release/cameronfenton/lithocode?style=flat-square&color=D96B2B&logo=github&label=release)](https://github.com/cameronfenton/lithocode/releases/latest)
[![AGPL-3.0-only license](https://img.shields.io/badge/license-AGPL--3.0--only-E89A5B?style=flat-square)](LICENSE)
[![Rust stable toolchain](https://img.shields.io/badge/Rust-stable-B94724?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)

Lithocode is an open-source, private **local AI coding agent** for **VS Code**, the **terminal** and **Android** over Tailscale. It is written in **Rust**, runs against your own local model, explores a repository in read-only mode and asks for approval before edits or shell commands. Cloud access is off by default. The CLI banner, VS Code sidebar and Android app share the same pixel red panda theme.

[Quickstart](#quickstart) · [Download](#download-and-install) · [Setup](#setup-checklist) · [Why Lithocode](#why-lithocode) · [VS Code](#vs-code-extension) · [Android](#android-over-tailscale) · [Permissions](#select-permissions) · [Releases](https://github.com/cameronfenton/lithocode/releases)

## Why Lithocode

| Capability | Lithocode | Cloud-only coding assistants | Generic local chat |
|---|---|---|---|
| Runs against your local model | Yes | No | Yes |
| Works offline after setup | Yes | No | Varies |
| Read-only plan mode and edit approvals | Yes | Varies | No |
| Project guide and workspace tools | Yes | Varies | No |
| Image and video generation from a text prompt | Yes, with MCP image and video servers | No | Limited |
| VS Code sidebar, terminal and Android over Tailscale | Yes | Varies | Limited |
| Cloud access off by default | Yes | No | Varies |
| Open source, AGPL-3.0-only | Yes | No | Varies |

## Download and install

The latest published stable release is **v0.5.13**, matching the current source version. Use the published links below, or build from source for unreleased changes on `dev`.

| Component | Latest published release (v0.5.13) | Build from source |
|---|---|---|
| VS Code extension | [VSIX](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.vsix) · [SHA-256 checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.vsix.sha256) | [Build the VSIX](vscode/README.md#install-or-update) |
| Android app | [Signed APK](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.apk) · [SHA-256 checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.apk.sha256) | [Build the APK](#build-the-apk) |
| CLI | [Release page](https://github.com/cameronfenton/lithocode/releases/latest) | [Quickstart](#quickstart) |

## Quickstart

You need [Git](https://git-scm.com/downloads), [stable Rust](https://rustup.rs/), a native linker and a local model server with at least 16K context. We tested [Basalt 0.8.0 with Qwen4-35B-A3B](#local-model-setup) on Windows x64 with an NVIDIA Blackwell GPU. Other servers are untested.

### 1. Install the CLI

```sh
git clone https://github.com/cameronfenton/lithocode.git
cd lithocode
cargo install --locked --path .
litho --status
```

### 2. Ask a read-only question

Try a read-only question in the checkout. The CLI shows which tool it used.

```console
$ litho --plan -p "Read Cargo.toml. Default binary and edition?"
* read_file
Default binary: `litho`
Edition: `2024`
```

### 3. Start an interactive session

Run `litho` inside your own repository for interactive chat. Use `/help` to see commands and `/plan` to keep the session read-only.

## Setup checklist

| Goal | First step | Detailed guide |
|---|---|---|
| Install the `litho` CLI | Install stable Rust and Git, then run `cargo install --locked --path .` | [Quickstart](#quickstart) |
| Start a local model server | Configure Basalt with at least 16K context on port 8080 | [Local model setup](#local-model-setup) |
| Use the VS Code sidebar | Install VS Code 1.95 or newer, the VSIX and the matching CLI | [VS Code extension](#vs-code-extension) |
| Connect an Android device | Join the same tailnet and use an HTTPS route on port 8443 or 8446 | [Android over Tailscale](#android-over-tailscale) |
| Use optional cloud CLIs | Install Codex or Claude Code separately and opt in in VS Code settings | [Optional cloud access](#optional-claude-code-and-codex-access) |

## VS Code extension

1. Install the CLI on the machine that opens your project. Download the latest published [v0.5.13 VSIX](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.vsix) and [checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.vsix.sha256). For unreleased changes on `dev`, build from source with the [VS Code install and update guide](vscode/README.md#install-or-update).
2. Run **Extensions: Install from VSIX…** in VS Code 1.95 or newer. Open a trusted folder and choose **Lithocode: Open Assistant**.
3. Select code and choose **Ask About Selection**. Edit the draft and press **Ctrl+Enter** to send. Each question starts fresh. Choose **Terminal** for an interactive editing session.
4. For Remote SSH, WSL or containers, install the extension and CLI on the workspace host and set `lithocode.executable` and cloud settings in Remote settings. An executable inside the workspace is refused.

**What is in v0.5.13** · The [v0.5.13 release](https://github.com/cameronfenton/lithocode/releases/tag/v0.5.13) includes the Red Panda UI refresh, Claude billing guard, sidebar Markdown formatting, active-file diff command, shared Rust mobile client, VS Code header with session switcher, context usage and mode toggle, @ file and / command suggestions, and editable diff cards. The older [v0.4.0 release](https://github.com/cameronfenton/lithocode/releases/tag/v0.4.0) predates these features.

## Local model setup

1. On Windows x64, use a Blackwell GPU, recent NVIDIA driver, CUDA 13 cuBLAS, sufficient system RAM and [uv](https://docs.astral.sh/uv/getting-started/installation/). Unpack [Basalt 0.8.0](https://github.com/jesdga95/basalt/releases/tag/v0.8.0). Run `uv sync` and `.\bin\basalt.exe doctor` in its folder.
2. Follow the [Basalt quick start](https://github.com/jesdga95/basalt/blob/v0.8.0/README.md#quick-start) to obtain the Qwen4-35B-A3B NVFP4 model and create `basalt_config.json`. Set `max-context` to at least `16384` and use port `8080`. Our running server reported 131072 tokens. Choose a size that fits your machine.
3. Run `.\bin\basalt.exe serve --config basalt_config.json`. Wait for the model to load. In another terminal, follow the [CLI quickstart](#quickstart). The install and read-only question were tested against an already running server.
4. The default address is `http://127.0.0.1:8080`. Set `LITHO_URL` for another loopback address. The server must provide Basalt-style `/health`, `/v1/messages/count_tokens` and streaming `/v1/messages`. A listening port alone is insufficient.
5. Optional: run an abliterated GGUF with llama.cpp on port 8081 (`llama-server -m model.gguf --port 8081 --host 127.0.0.1 -c 8192 --reasoning off`) and set `LLAMA_URL=http://127.0.0.1:8081`. Lithocode lists models from both backends in the picker as `basalt:` and `llama:` entries. Set `COMFY_URL` for a non-default ComfyUI address. Generated images and models are ignored by git.
6. Image generation uses a ComfyUI workflow template. Lithocode lists files from both `models/checkpoints` and `models/diffusion_models`, so checkpoint models (SDXL/SD1.5) and diffusion transformers (Qwen-Image, FLUX, ...) both appear in the picker. Configure the workflow with `COMFY_T2I_TEMPLATE`, `COMFY_T2I_PROMPT_SLOT` and `COMFY_T2I_CHECKPOINT_SLOT` (point the slot at the node input your template uses, e.g. `15.ckpt_name` for a checkpoint loader or the UNET loader input for a diffusion model). Download model files into ComfyUI's folders; they are gitignored and never committed. Do not commit prompts or generated images.

## Code review and everyday commands

| What you want to do | In an interactive session |
|---|---|
| Understand a file without changing it | `/plan`, then ask about `@src/main.rs` |
| Inspect work before committing | `/changes`, `/staged` or `/review` |
| Ask a side question without changing the conversation | `/btw How is this tested?` |
| Save a conversation before experimenting | `/branch before-refactor`, then `/load before-refactor` to return |
| Investigate a second question in parallel | `/spawn Find the session loader`, then `/jobs` and `/result 1` |

## Select permissions

Interactive sessions ask before edits and shell commands by default. A single question with `-p` defaults to read access. Choose `--tools none` for a question without workspace tools. Use `--plan` or `/plan` to restrict the agent to reading, and `/plan off` to restore approval prompts.

> [!WARNING]
> Shell commands run with your OS account’s privileges. Review commands before approving them. File filters do not sandbox the shell. History and audit logs can contain private source code.

<details>
<summary>Local policy, audit logs and automatic approval</summary>

**YOLO mode** automatically approves edits and unsandboxed commands under your OS account and runs until the model stops calling tools, ignoring the step limit. Use it only in an isolated environment you trust. Run `litho --yolo`, or explicitly opt in for one task with `litho --yolo --max-steps 8 -p "Run the tests and fix the failure"`. In chat, `/yolo` toggles the mode and `/yolo off` returns to ask. The prompt shows the active mode. Auto-approved actions are recorded in the project-specific `*.actions.log` beneath the settings directory. A failed log write blocks the action. The flag never modifies the defaults. Editor requests cannot select YOLO.

### Local policy and diagnostics

Run `litho --doctor` for offline JSON diagnostics. To narrow workspace tools, put a `policy.json` in `LITHO_HOME` (default `~/.lithocode`). For example, this disables search and excludes two project-relative subtrees.

```json
{"denyTools":["search"],"denyPaths":["private","data/raw"]}
```

Optional `projects` entries map existing absolute project directories to additional denials with the same keys. Invalid configuration blocks workspace initialization. Any path denial also disables the unsandboxed shell tool. Restart desktop sessions after edits. These controls apply to workspace tools. They do not sandbox the OS, external CLIs, manual attachments or editor selections.

The authenticated bridge checks the policy between turns and drops saved context when permissions change. Only enable `--read` if you trust the paired client and model with the project. When read tools are available, the model receives the host directory and project name. The response keeps `answer` and adds `tools` with up to eight read results of 4 KiB each. The shared mobile client displays these beneath the answer. Older APKs display just the answer.

</details>

## Android over Tailscale

Download the latest published [signed Android v0.5.13 APK](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.apk) and [SHA-256 checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.5.13/lithocode-0.5.13.apk.sha256). Android 8 or newer is required. The app connects by HTTPS to a Tailscale DNS name and does not run the model on the phone. It supports multiline prompts, clipboard text and images, image selection and selectable replies. It also includes the Red Panda Material theme and pixel panda launcher icon, Markdown replies, horizontal copyable code blocks, collapsible tool cards, live latency/model status and a session switcher.

1. Connect the computer and Android device to the same tailnet. Start the local model server.
2. Choose one connection method below. Keep pairing information private.
3. Install the APK and open **Setup**. Enter the server address, including the HTTPS scheme and port. Send a test prompt. Open **Setup** again to change settings.

<details>
<summary>Direct and bridge connections, Linux hosts and building the APK</summary>

**Direct model access** uses an existing Tailscale Serve HTTPS route on port 8443 to a compatible local Messages server. Run `./android/connect.ps1 -Direct` on Windows to display the address locally. Leave the token empty. Direct mode uses tailnet permissions, has no workspace tools and retains up to eight recent text turns in memory. Restrict the route to trusted devices using Tailscale access controls. This option does not create or secure the route for you.

**Optional authenticated bridge** uses port 8446. Install the Rust binaries, then run `./android/connect.ps1` in PowerShell. Run `./android/connect.ps1 -Pair` locally to display the HTTPS address and token. Windows may require an administrator to configure Serve. If so, run `tailscale serve --bg --https=8446 http://127.0.0.1:8787` in an elevated terminal once and rerun the script as your regular user. Use `-Read` only to share the current project's read tools. The bridge defaults to no tools and never enables shell or writes. It serializes turns, checks a bearer token and expires idle conversations on the next request after 30 minutes. Restart the bridge after reboot. To disconnect, stop `litho-bridge` and disable that route with `tailscale serve --https=8446 off`.

The app keeps the address in private preferences and encrypts the token with Android Keystore. Previously saved plaintext tokens migrate on first load. The Windows pairing script stores an encrypted token under the current user's local application data. Never publish pairing output. Cancel closes the client request and server generation may continue.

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

</details>

## Optional Claude Code and Codex access

Lithocode v0.5.13 adds [Open Claude Code](vscode/README.md#claude-subscription-without-a-local-server). This opens Anthropic's official extension for sign-in and chat without Basalt or the Rust CLI. The older v0.4.0 VSIX only offers CLI handoff.

### Use the official CLIs

Install the official Codex CLI or Claude Code separately. Select an approved account in that CLI. No local inference server is needed for these commands.

**Claude billing in v0.5.13** defaults to **Claude sign-in**. Lithocode removes `ANTHROPIC_API_KEY` from the Claude CLI environment, including Terminal, login and status checks. It leaves other providers alone. Older builds can pass the key through. Rebuild the CLI and extension to get both protections.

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

For VS Code, enable `lithocode.allowCloud` on the workspace host only where permitted; use Remote settings in SSH, WSL and container windows. A Codex or Claude CLI inside the workspace is ignored; install it outside the project. Select the provider, then choose **Sign in** for the official login flow. Each cloud action requires confirmation. **Open Claude Code** launches Anthropic's separate extension. Its environment and billing are independent, so Lithocode warns if it detects a key. Lithocode never falls back to cloud when local inference fails.

**Workplace use** requires an approved account, repository and provider configuration. Check billing and data retention with your administrator. A personal subscription does not confer permission to upload work code. API credentials, gateways or environment settings can change where requests go and who pays. Verify the official CLI's status before sending data. See [Codex authentication](https://developers.openai.com/codex/auth/), [Claude Code authentication](https://code.claude.com/docs/en/authentication) and [Claude Code usage terms](https://code.claude.com/docs/en/legal-and-compliance).

## Troubleshooting

| Symptom | First check |
|---|---|
| `litho` is missing | Add Cargo’s bin directory to PATH and reopen the terminal. In VS Code set `lithocode.executable` to the absolute binary path on the workspace host outside the project; use Remote settings for SSH, WSL and containers. |
| No local response | Run `litho --status` in the workspace. Check the server has loaded a model and that the address and context size match. |
| New command or setting is missing | Compare the installed VSIX with the [latest release](https://github.com/cameronfenton/lithocode/releases). Update both components and reload VS Code. |
| Unexpected provider billing | Stop sending prompts. Check [Claude billing mode](#use-the-official-clis) and the official client’s active account. |

`litho --doctor` offers offline checks. Remove secrets and private paths before [reporting a bug](https://github.com/cameronfenton/lithocode/issues/new/choose). Use the [security policy](SECURITY.md) for vulnerabilities.

## CLI reference

<details>
<summary>Settings, task lists and JSON automation</summary>

## CLI configuration

Use `litho --help` to inspect flags. You can pipe text to a one-shot command.

`litho --bench` measures model throughput and writes calibration data. Use `--context 32 --save-default` to persist a 32K working budget. Settings live under `LITHO_HOME`, defaulting to `~/.lithocode` with legacy settings support. In `config.json`, project overrides take precedence over defaults. Explicit CLI flags win.

```json
{"defaults":{"budget":64,"mode":"low","tools":"read"},"projects":{"E:/work/app":{"budget":32}},"session_cache":"E:/cache/litho-sessions"}
```

The optional `session_cache` field sets a local directory for session history caches. Relative paths are resolved against `LITHO_HOME`. When unset, the default `<LITHO_HOME>/sessions` is used.

The optional `image_output_dir` field sets the default output directory for the `image_gen` tool. Relative paths are resolved against the workspace root. When unset, the default is `generated`.

Run `litho-editor --help` for the newline-delimited JSON-RPC bridge. Start with `{"jsonrpc":"2.0","id":1,"method":"initialize"}`. The editor allows only none or read access. Cancellation tests cover stalled model health checks, token counts and streamed responses.

### Tasks and automation

- Use `/task TEXT`, `/tasks`, `/done ID`, `/reopen ID` and `/drop ID` for the current project's local checklist.
- Ctrl+Z and Ctrl+Y undo and redo draft edits. Ctrl+R recalls the latest matching prompt, then tries fuzzy matching.
- `litho --ephemeral` disables automatic session restore, conversation persistence and stored task commands. It still honors configuration and records auto-approval audit entries.
- `litho --no-color` disables ANSI color. `litho --tasks` prints the project task list. `litho --autopilot --task-file tasks.txt` runs tasks from a file without the TUI.
- `--output-last-message PATH` atomically writes the final local answer, replacing the selected file on success. Use `--json` or `--jsonl` for machine-readable errors and check the process exit code.

</details>

<details>
<summary>Read-only workers, surveys, task dependencies and MCP</summary>

## Local workflows in v0.5.13

- Use `/survey TASK` for up to four clarification questions from the local model. Only the task goes to the question generator. Choose with arrows and Enter, type `=` followed by a custom answer, or cancel with Esc. Review the assembled draft, add corrections and press Enter to send. No tools run during the survey.
- Set per-worker limits with `/spawn --steps 3 --tokens 512 Inspect startup`. Each read-only worker has at most eight steps and 2,048 output tokens per generation. The parent's context budget still applies. See active limits in `/jobs`.
- Rename a checklist item with `/edit-task 2 Run tests`. Use `/depends 2 1` to require task 1 before task 2, and `/unlink-task 2 1` to remove the dependency. Cycles and premature completion are rejected.
- Run the checklist hands-off with `/persist [verify_cmd]`. It repeatedly picks the lowest-ID open task whose dependencies are done, resets context between tasks, hands completed-task titles forward and stops a failing task after three attempts. The optional verification command (default `cargo +stable test --lib`) runs after each successful turn; its output is fed back into the retry prompt and blocks `/done` until it passes. Example: `/persist cargo +stable clippy --locked` after building a list with `/task Add parser`, `/task Add tests`, `/depends 2 1`.
- Manage the same list with `/task TEXT` to add an item, `/tasks` to list IDs, status and dependencies, `/drop ID` to delete one (rejected while another task depends on it) and `/done ID` / `/reopen ID` to change status. Example: `/task Fix login bug`, `/tasks`, `/done 1`, `/drop 2`.
- In ask mode, separated changes within one replacement can be approved individually. Large changes and edits with more than 24 hunks use one approval. Lithocode checks for file changes before writing and records the approved changes together for `/undo`. A changed local policy blocks further tool calls in an existing workspace. Restart to load the new policy.

### Local MCP servers

Use the [stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) with a trusted server you installed. Add `mcp.json` under your private Lithocode home outside the workspace. Replace the placeholder with an absolute executable path and configure only trusted arguments.

```json
{"notes":{"command":"/absolute/path/to/server","args":[],"readTools":["lookup"]}}
```

`litho mcp` lists configured names without starting servers. Run `litho mcp notes tools`, `litho mcp notes resources` or `litho mcp notes call lookup '{"q":"example"}'` to start a temporary process. Interactive `/mcp` accepts the same arguments. No model server is needed for the standalone commands. Use `litho mcp notes prompts` to discover named prompts. Discovery follows up to 16 pages and limits the catalogue to 1 MiB. Remove a grant from `readTools` to revoke it. Calls require a matching read-only annotation and recheck configuration before dispatch.

**Trust the executable and every argument.** Servers run under your OS account and can access files and networks. Annotations are declarations, not isolation. Avoid secrets in command-line arguments. Results display locally and are never automatically sent to the model. Responses are limited to 1 MiB per line with a ten-second session timeout.

**Image generation.** The `image_gen` workspace tool calls an MCP image server. Add the server's generation tool to its `imageTools` list. The tool takes a `prompt`, writes a PNG under the workspace, and returns the saved path.

**Video generation.** The `video_gen` workspace tool mirrors `image_gen` against an MCP video server. Add its generation tool to the server's `videoTools` list and set `LITHO_VIDEO_MODEL` for the model name. The tool takes a `prompt`, writes an MP4 under the workspace `generated` directory (configurable with `video_output_dir`), and returns the saved path. Without a configured video server it returns a clear error.

</details>

<details>
<summary>Screenshots, long prompts, keyboard shortcuts and Markdown</summary>

## Reading replies in v0.5.13

The interactive terminal keeps a multiline draft above the permission and context line. Replies stream with styled headings, lists, quotes, pipe rows and fenced code. Press PgUp and PgDn to browse recent output or use `/history` for retained turns. Set `NO_COLOR=1` for plain Markdown. One-shot text keeps tool progress on stderr. JSONL adds a `toolResult` event with a name and optional error. The [VS Code sidebar](vscode/README.md) formats completed replies.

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
| PgUp / PgDn | Scroll recent output, including while a reply streams |
| Tab | Complete a slash command, choose a file after @ or cycle context budgets |

```sh
litho -i before.png -i after.png -p "Compare these screenshots"
litho --jsonl --max-steps 8 -p "Explain the test failures"
```

Attach up to four images. JSONL writes one event per line and ends successful turns with a result event.

</details>

<details>
<summary>Instructions, skills, Git review and session recovery</summary>

## Reusable instructions and side questions

Load a trusted project guide explicitly with `litho --instructions AGENTS.md` or `/instructions FILE`. Check the file before loading it. Use `/instructions` to inspect the active guidance, `/instructions auto` to reload the default file, and `/instructions off` to clear it. When no `--instructions` file is given, Litho automatically loads `AGENTS.md` from the workspace root, falling back to `CLAUDE.md` when `AGENTS.md` is absent. Pass `--no-instructions` to skip this automatic loading.

Save a reusable Markdown prompt as `skills/check/SKILL.md` in the settings directory. Discover it with `litho --list-skills` or `/skills`. Use `litho --skill check -p "Review this project"` or `/skill check Review this project`. Skills provide prompt text for one turn and do not grant extra permissions.

Use `/btw QUESTION` for a read-only side question with the current context. The answer appears in the terminal and the main conversation stays intact. Use `/copy` for the latest saved assistant reply. `/rewind 2` removes two conversation turns from memory. Use `/save` to persist the result. Rewind does not undo file edits.

## Sessions and review

| In chat | Effect |
|---|---|
| `/save NAME`, `/branch NAME`, `/sessions`, `/load NAME` | Save a named snapshot, list snapshots or restore one for this project and model |
| `/delete NAME` | Delete a saved session and its sidecar files |
| `/compact N` | Keep the latest N turns with their tool results |
| `/search TEXT`, `/export NAME` | Search the active conversation or save Markdown with images omitted |
| `/git`, `/changes`, `/staged`, `/branch`, `/branches` | Inspect local Git state |
| `/review` | Run a read-only review of bounded staged and unstaged diffs |
| `@src/main.rs` in a typed prompt | Include a file through the workspace read tool |

Named snapshots and exports are under `sessions` in the settings directory by default. Set `session_cache` in `config.json` to use a different local directory for session history. A snapshot is a copy of conversation state. It does not create a Git branch or restore files. Review may omit files in large diffs.


## Recovery and review from source

Source builds validate named and automatic session files before replacing conversation history. Legacy snapshots with complete turns still load. Unknown versions, missing tool results and snapshots over 32 MB are rejected. Restoring a snapshot does not execute tools or undo disk changes.

Set `LITHO_RECOVER_DRAFT=1` to save unsent text locally after 300 ms of inactivity. Each project shares one plaintext draft under the Lithocode home directory. Avoid entering secrets with this enabled. Ctrl+U or submission clears the saved draft. Image drafts, text over 8 MB and ephemeral sessions are excluded. Recovered slash commands are treated as pasted data.

When context fills up, Lithocode tries one local summary of older turns before eviction. It retains the latest completed turn and current request when the summary fits. An unusable summary falls back to whole-turn eviction.

In the VS Code extension, run **Lithocode: Review Active File Changes** to compare staged or unstaged changes in a trusted workspace.

Use `/history` to browse retained messages. Scroll with arrows, j/k, Page Up or Page Down. Home and End jump to either end. Press t to show or hide tool results and q to return to the prompt. Ctrl+R first finds the latest matching prompt, then tries fuzzy matching.

Use `/propose FILE TASK` to draft a replacement for a single file in the background. `/apply ID` checks that the file is unchanged and asks for approval even in auto mode.

Use `/spawn TASK` for an independent read-only worker, `/jobs` for progress, `/result ID` for output and `/cancel ID` to stop a job. Up to three workers can run at once. Use `/summarize N` to condense older messages while retaining N recent turns.

Run `litho cloud codex --doctor` or `litho cloud claude --doctor` for a redacted CLI status check. A successful check does not establish paid access.

</details>

## Documentation

- [VS Code extension guide](vscode/README.md)
- [Shared mobile client](mobile/README.md)
- [Roadmap](ROADMAP.md) and [progress](PROGRESS.md)
- [Contributing guide](CONTRIBUTING.md) and [security policy](SECURITY.md)
- [GitHub SEO and discovery guide](docs/github-seo.md)

## Development

The [project toolchain](rust-toolchain.toml) uses stable Rust with rustfmt and Clippy. Run `rustup update stable` to update an existing installation. The CLI and mobile crate use the [Rust 2024 language edition](https://doc.rust-lang.org/edition-guide/editions/index.html).

Contributions target `dev`. See the [roadmap](ROADMAP.md), [progress](PROGRESS.md), [contributing guide](CONTRIBUTING.md) and [security policy](SECURITY.md). Source-only changes are labeled throughout this guide.

For repeatable local timings, run `cargo build --release --locked`, then `python bench/timing.py target/release/litho.exe` on Windows. The [benchmark driver](bench/timing.py) reports samples for help, status and a short reply. Compare runs only with the same model and cache conditions.

The pixel red panda from the CLI banner is the shared theme for the Android launcher icon, VS Code icon and README banner. In the terminal, a small pixel red panda also walks along the free rows above the composer after about a second of idle time and hides while you type. It stays out of prompts and transcripts. Narrow views hide it. Set `NO_COLOR=1` to hide terminal artwork.

## License

GNU Affero General Public License v3.0 only. See [LICENSE](LICENSE).
