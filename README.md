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

Use `litho --help` for flags and `/help` in chat. One-shot mode accepts piped text. It defaults to read access. Use `none` to disable tools. Interactive `ask` requires confirmation for changes and commands. **Auto mode runs commands with your full account privileges.** File filters do not sandbox commands. Only use auto in a trusted, isolated environment. Sessions and auto-approval logs are plaintext and may contain source code and command output. Keep the settings directory private.

`litho --bench` measures model throughput and writes calibration data. Use `--context 32 --save-default` to persist a 32K working budget. Settings live under `LITHO_HOME`, defaulting to `~/.lithocode` with legacy settings support. Example `config.json` with project overrides and higher-priority CLI flags

```json
{"defaults":{"budget":64,"mode":"low","tools":"read"},"projects":{"E:/work/app":{"budget":32}}}
```

Run `litho-editor --help` for the newline-delimited JSON-RPC bridge. Start with `{"jsonrpc":"2.0","id":1,"method":"initialize"}`. The editor allows only none or read access. Cancellation is cooperative and can be delayed while waiting for a blocking server read.

## Measurements

Windows, local Qwen4-35B-A3B, 128K capacity. Median wall time in milliseconds including process startup. Each command ran once to warm up and ten times for measurement.

| Task | Previous TypeScript CLI | Rust release | Speedup |
|---|---:|---:|---:|
| Help | 46.64 | 6.81 | 6.85× |
| Status JSON | 66.81 | 11.95 | 5.59× |
| Short fast-mode reply | 98.22 | 38.60 | 2.54× |

Run `cargo build --release --locked` then `python bench/timing.py target/release/litho.exe` on Windows. The same driver took `node dist/cli.js` for the previous build. It checks the short reply and prints all samples. These sequential measurements include warm caches. Longer generation, editing quality and model throughput need separate evaluation.

See [the roadmap](ROADMAP.md) for current limitations and planned work.

## License

GNU Affero General Public License v3.0 only. See [LICENSE](LICENSE).
