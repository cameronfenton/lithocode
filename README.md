# Lithocode

Run a coding agent against a local model server from a terminal or editor. The Rust library handles token budgets, streamed replies and tools. The two binaries share that library.

## Getting started

Install stable Rust and start a loopback HTTP server with a loaded model, at least 16K context, and the Basalt health, token counting and streaming Messages endpoints. The default address is `http://127.0.0.1:8080`. Set `LITHO_URL` to change it.

```sh
cargo test --locked
cargo install --locked --path .
litho --status
litho -p "Describe this project"
litho --tools none --mode fast --json -p "Reply with OK"
litho
```

Use `litho --help` for flags and `/help` in chat. One-shot mode accepts piped text and defaults to read access. Only an explicit --yolo flag enables one-shot changes. Use `none` to disable tools. Interactive `ask` requires confirmation for changes and commands. **Auto mode runs commands with your full account privileges.** File filters do not sandbox commands. Only use auto in a trusted, isolated environment. Sessions and auto-approval logs are plaintext and may contain source code and command output. Keep the settings directory private.

`litho --bench` measures model throughput and writes calibration data. Use `--context 32 --save-default` to persist a 32K working budget. Settings live under `LITHO_HOME`, defaulting to `~/.lithocode` with legacy settings support. Example `config.json` with project overrides and higher-priority CLI flags

```json
{"defaults":{"budget":64,"mode":"low","tools":"read"},"projects":{"E:/work/app":{"budget":32}}}
```

Run `litho-editor --help` for the newline-delimited JSON-RPC bridge. Start with `{"jsonrpc":"2.0","id":1,"method":"initialize"}`. The editor allows only none or read access. Cancellation is cooperative and can be delayed while waiting for a blocking server read.

## Select permissions

Use `litho --plan` or `/plan` for a read-only implementation plan. Use `/plan off` to return to approval prompts.

**YOLO mode** automatically approves edits and unsandboxed commands under your OS account. Use it only in an isolated environment you trust. Run `litho --yolo`, or explicitly opt in for one task with `litho --yolo --max-steps 8 -p "Run the tests and fix the failure"`. In chat, `/yolo` toggles the mode and `/yolo off` returns to ask. The prompt shows the active mode. Auto-approved actions are recorded in the project-specific `*.actions.log` beneath the settings directory. A failed log write blocks the action. The flag never modifies the defaults. Editor requests cannot select YOLO.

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
| Tab | Cycle available context budgets |

```sh
litho -i before.png -i after.png -p "Compare these screenshots"
litho --jsonl --max-steps 8 -p "Explain the test failures"
```

Attach up to four images. JSONL writes one event per line and ends successful turns with a result event.


## Measurements

Windows, local Qwen4-35B-A3B, 128K capacity. Median wall time in milliseconds including process startup. Each command ran once to warm up and ten times for measurement.

| Task | Previous TypeScript CLI | Rust release | Speedup |
|---|---:|---:|---:|
| Help | 46.64 | 6.81 | 6.85Ãƒâ€” |
| Status JSON | 66.81 | 11.95 | 5.59Ãƒâ€” |
| Short fast-mode reply | 98.22 | 38.60 | 2.54Ãƒâ€” |

Run `cargo build --release --locked` then `python bench/timing.py target/release/litho.exe` on Windows. The same driver took `node dist/cli.js` for the previous build. It checks the short reply and prints all samples. These sequential measurements include warm caches. Longer generation, editing quality and model throughput need separate evaluation.

See [the roadmap](ROADMAP.md) for current limitations and planned work.

## License

GNU Affero General Public License v3.0 only. See [LICENSE](LICENSE).
