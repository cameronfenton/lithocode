# <img src="media/lithocode.png" width="42" alt="Lithocode pixel red panda logo"> Lithocode for VS Code

Use a local model to explain selected code or review Git changes from VS Code. The sidebar runs the Lithocode Rust CLI on the workspace host.

With a CLI built from source after 0.4.0, user-local [workspace policy](../README.md#select-permissions) can restrict model tools. Explicit editor selections and Git review text are sent separately.

Open the Lithocode activity bar icon or run **Lithocode: Open Assistant**. Ask a single question with Ctrl+Enter or choose **Ask About Selection** from the editor context menu. Selected text appears in an editable draft. Only clicking Ask or using the shortcut submits it. Use Terminal for a full interactive session.

![Lithocode VS Code sidebar showing a local model reviewing the Android client](media/local-review.png)

*v0.4.0 sidebar preview with a real local model response. The current source build uses the Red Panda theme and header.*

## Reading replies from source

After v0.4.0, the sidebar streams plain text and formats headings, ordered and unordered lists, emphasis, inline code, fenced blocks and simple pipe tables when the request ends. Use a language label such as `rust`, `js`, `ts` or `python` for basic keyword and string highlighting. HTML stays literal. Replies over 64,000 UTF-16 code units stay plain to limit rendering work. The sidebar keeps the provider choice, draft and visible question history for the workspace across VS Code window reloads. New Chat clears the visible history. Claude cloud replies are parsed from streamed JSONL events so text and read-tool cards render like local replies; Codex output stays plain text.

## Review changes from source

Run **Lithocode: Review Active File Changes** for a tracked file in a trusted Git workspace. If both staged and unstaged changes exist, choose the comparison. This command is in the source build after v0.4.0.

## Claude subscription without a local server

Source builds add **Open Claude Code**. The published 0.4.0 VSIX lacks this button. Install the new VSIX and [Claude Code by Anthropic](https://marketplace.visualstudio.com/items?itemName=anthropic.claude-code) in VS Code. Open a trusted folder and enable `lithocode.allowCloud` in user settings if permitted. Choose **Open Claude Code** in Lithocode and confirm. Sign in with your Claude subscription and enter prompts in Anthropic's panel. If the Marketplace opens, install or enable the extension and repeat the action.

This command needs no Basalt server, Rust binary or separate CLI. It passes no draft or credentials. Check the account and provider in Claude Code before sending project data. A configured API key or gateway can change billing. See [Anthropic authentication](https://code.claude.com/docs/en/authentication). The provider dropdown and **Sign in** button are separate CLI workflows.

**Billing guard in source after 0.4.0** — rebuild both the VSIX and CLI. By default, Lithocode removes `ANTHROPIC_API_KEY` from Claude CLI launches. The panel and confirmation show **Claude sign-in**. To allow **API key** billing, set `lithocode.claudeUseApiKey` on the workspace host. This machine setting defaults to off and requires `lithocode.allowCloud` and an existing key in the host environment. Keep keys out of settings and prompts.

Check the CLI mode with `litho cloud claude --doctor` or `litho cloud claude --doctor --use-api-key`. The flag applies to one command. These labels indicate the chosen environment, and provider configuration still determines charges. Lithocode warns if it detects a key before opening Anthropic’s separate extension. It cannot control that extension’s billing.

## Install or update

Install the latest published [v0.4.0 VSIX](https://github.com/cameronfenton/lithocode/releases/download/v0.4.0/lithocode-0.4.0.vsix) and [SHA-256 checksum](https://github.com/cameronfenton/lithocode/releases/download/v0.4.0/lithocode-0.4.0.vsix.sha256), or build the current source tree (v0.5.5) with Node.js 22 or later. From the repository root, run `cd vscode` then `npx @vscode/vsce package --no-dependencies`. The published v0.4.0 package predates the billing guard and Red Panda UI refresh.

Use **Extensions: Install from VSIX…** to install over an existing copy, then **Developer: Reload Window**. For a same-version replacement, run `code --install-extension path/to/lithocode.vsix --force`. In a Remote SSH, WSL or container window, install the extension and CLI on the remote host and check the extension is installed there. [VSIX updates are manual by default](https://code.visualstudio.com/docs/configure/extensions/extension-marketplace#_install-from-a-vsix).

Build the matching Rust executable from [Lithocode](https://github.com/cameronfenton/lithocode) with `cargo install --locked --path .`. Install the VSIX in VS Code and open a trusted project folder. On Linux and Windows the extension checks `CARGO_HOME/bin`, defaulting to `~/.cargo/bin`. A small red panda appears beside the title when the panel has room. Test a Linux package with `bash vscode/test/installed.sh /path/to/package.vsix` in a desktop session with Code and Node on PATH. Set `lithocode.executable` in user settings for a different absolute path outside the workspace. For SSH, WSL and containers, install the CLI on the workspace host and set it in Remote settings (for example **Remote [SSH: host] → Settings**). An executable inside the workspace is refused.

Local sidebar requests use read tools and require a running [local model server](../README.md#local-model-setup). Windows with Basalt 0.8.0 and Qwen4-35B-A3B is the tested setup. Each question starts a fresh conversation. The terminal uses your normal CLI settings.

## Optional provider CLIs

Cloud is disabled by default. If allowed by your organization, install Codex or Claude Code on the workspace host and enable `lithocode.allowCloud` in user or Remote settings. In SSH, WSL and container windows use Remote settings for the workspace host. Codex and Claude CLIs inside the workspace are ignored; install them outside the project. Choose that provider and sign in using its official CLI. No local model server is required for these providers. The extension does not store provider credentials or bundle either CLI.

Cloud requests require confirmation. They can include project context, local instructions and configured integrations. The provider's active account and configuration determine billing, retention and available features. Verify the active account first. See [Codex sign-in](https://developers.openai.com/codex/auth/) and [Claude Code authentication](https://code.claude.com/docs/en/authentication).

This independent extension is distributed under AGPL-3.0-only.
