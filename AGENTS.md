# Lithocode development

- When you use a useful agent capability, skill, MCP integration, automation or tool workflow while working here, check the capability table in ROADMAP.md. Add missing workflows or update existing rows with current support and a testable next step. Distinguish development tools from shipped features.
- Keep the root and VS Code READMEs accurate for the source tree and label differences from packaged releases. After pushes, check the rendered GitHub pages for dev and main, including mobile layout, navigation, logos and release links. Use tools/github_smoke.py to check tags and asset hashes.
- Start on dev. Test each change and follow the GitHub run through completion. Merge tested commits to main and check that branch too. Preserve unrelated local changes and keep pairing tokens out of version control.

## Ownership and delegation

- The lead owns the roadmap, design, billing, credentials, permissions, security and final review. Check available models. Use the cheapest suitable GPT for searches, summaries, docs and mechanical edits and a mid-tier GPT for scoped code and tests. Move up one tier after two failures. Keep small tasks local.
- Give each agent a goal, allowed files, constraints, acceptance check and short report limit. Use separate worktrees for code writers and run agents in parallel only for disjoint files. Agents send permission blockers to the lead. They must never ask the user for escalation, handle credentials, push, merge or change settings. The lead reviews diffs and reruns tests.

## Single-feature execution

- Inspect files with `read_file`, not `shell` or `node -e`, whenever possible.
- When no `--instructions` flag is passed, Litho automatically loads `AGENTS.md` from the workspace root, falling back to `CLAUDE.md` when `AGENTS.md` is absent. Use `--no-instructions` to skip this. `/instructions off` clears it for the session; `/instructions auto` reloads the default file.
- Make minimal diffs: change only what the task requires and touch no unrelated lines.
- Run the narrowest relevant test once; if it fails, show the full error output without truncation.
- Stop immediately after a failed command or edit instead of repeating it; report the failure rather than retrying the same action.

## Prompt Decomposition & Context Discipline

- Search for symbols with `search` first instead of reading large files whole; use `read_file` with `start`/`end` only for the relevant region.
- Split broad goals into small single-file `/task` items and execute only one per turn.
- When a test fails, read only Â±30 lines around the failure location instead of the whole file.

## Tool & Context Hygiene

- Use `rg`/`search_code` (or the `search` tool) to locate symbols before `read_file`; never read whole files to find something a search can pinpoint.
- Read targeted line slices with `start`/`end` instead of full files; stop reading as soon as you have enough context to act.
- Batch related shell commands into a single call to stay within the per-turn shell limit.
- Prefer the narrowest test that covers the change; avoid re-reading files you have already inspected this turn.

## Pre-Push CI Verification

Before every `git push`, run the full `.github/workflows/ci.yml` check suite locally so CI failures are caught before they reach GitHub Actions:

- `python3 tools/github_smoke.py` â€” verify main and dev rendered docs, tags and release checksums (skipped for pull_request events in CI).
- `python tools/check_docs.py` â€” check guide links, image descriptions and social preview.
- `npm test` in `vscode/` â€” VS Code extension tests.
- `rustup update stable --no-self-update` and `rustup component add --toolchain stable rustfmt clippy` â€” ensure the stable toolchain with rustfmt and clippy.
- `cargo +stable fmt --all --check` â€” Rust formatting.
- `cargo +stable clippy --locked --all-targets -- -D warnings` â€” lint with warnings as errors.
- `cargo +stable test --locked` â€” Rust test suite.
- Linux only: `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` then `cargo check --locked --manifest-path mobile/Cargo.toml --target aarch64-apple-ios --target aarch64-apple-ios-sim` â€” shared client types for iPhone and simulator.
- `cargo +stable install --locked --path . --root <fresh-dir>` then run the installed CLI outside the checkout: `litho --version` and `litho --help`.
- `python tests/mcp_stdio.py <installed-litho-binary>` â€” verify explicit MCP grants with an offline stdio fixture.
- Linux only: `bash -n android/build.sh`, `bash -n vscode/test/installed.sh`, and `bash tests/linux_pairing.sh` â€” pairing and shell script checks.
- Linux only: `python3 tests/mobile_ssh.py <installed-litho-binary>` â€” mobile SSH window changes in a Linux PTY.
- Linux only: `python3 tests/restart_pty.py <installed-litho-binary>` â€” restart after an interrupted file edit in a Linux PTY.
- Android shared client: `rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android`, `cargo fmt --manifest-path mobile/Cargo.toml --check`, `cargo test --manifest-path mobile/Cargo.toml --locked`.
- Java to Rust interface: `cargo build --locked --manifest-path mobile/Cargo.toml`, then `javac --release 8 -d mobile/target android/src/dev/lithocode/MobileCore.java android/test/MobileCoreTest.java` and `java "-Djava.library.path=mobile/target/debug" -cp mobile/target dev.lithocode.MobileCoreTest`.
- Android build (Linux): install SDK components (`platforms;android-35`, `build-tools;35.0.0`, `ndk;27.2.12479018`) then `bash android/build.sh --unsigned`.
- Android build (Windows): `./android/build.ps1 -Unsigned` â€” build and verify alignment without signing credentials.

## Delivery

- Check status and fetch first. Reproduce each issue, make one focused change and add tests. Use fake Claude for automation. Keep inference local and cloud off by default. Require explicit approval for paid requests. Require real editor checks for UI verification.
- Update roadmap status, remaining work, resume point, progress (date, change, tests, limitations and next task) and affected guides together. Before pushing check formatting, lint, relevant tests and diffs for secrets, transcripts and private paths.
- Commit and push tested work to origin/dev promptly. Follow Actions to completion and repair failures before continuing. Stop after two failed fixes. Merge each completed green letter or visibility part into main and check its push too. Never force-push or rewrite published history. Obtain approval for tags, releases, remote branch deletion, repository settings and public posts.

## Local /persist Overrides (Qwen4-35B)

- **Never repeat identical tool arguments:** If ead_file, edit_file, or shell fails or is blocked, immediately change the line range, inspect cargo check --message-format=short, or extract a pure helper function instead of retrying the same call.
- **Read wider slices once:** When editing src/terminal.rs, read 150-250 lines around the target in a single call instead of small repeated slices.
- **Avoid closure borrow conflicts in 	urn_observed:** Use std::cell::RefCell or pure helper functions rather than sharing &mut borrows across multiple closures passed to gent.turn_observed(...).
- **Fast local verification for /persist:** When a /task specifies a verification command (such as cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --lib), run only that exact command before committing and pushing to dev—do not run iOS, Android NDK, github_smoke.py, or fresh cargo install suites unless explicitly asked.
- **Keep working tree clean:** Never leave temporary files (	mp_*, 	est_out.txt) in the repo.
