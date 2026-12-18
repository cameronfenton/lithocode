# Contributing to Lithocode

Search [existing issues](https://github.com/cameronfenton/lithocode/issues) first. For a vulnerability, follow the [private reporting instructions](SECURITY.md).

Branch from `dev` and target `dev` in your pull request. Keep the change focused. Include the smallest reproduction, a regression test and any user-facing documentation. Remove private code, paths, keys, pairing tokens and transcripts.

Run `rustup update stable` to refresh the compiler selected by [rust-toolchain.toml](rust-toolchain.toml). Use stable Rust, a native linker, Git and Node.js 22 or later. Run the checks for your change from the repository root. These tests use fixtures and need no model or paid account. For single-feature work, keep diffs minimal, inspect files with `read_file` rather than shell one-liners, run only the narrowest relevant test once, and stop after a failure instead of repeating the same command or edit.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm --prefix vscode test
```

For an editor change, describe the VS Code version, host, theme and workflows you actually checked. List untested environments. See [setup](README.md#quickstart) and the [extension guide](vscode/README.md).
