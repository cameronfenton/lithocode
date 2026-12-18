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

## Delivery

- Check status and fetch first. Reproduce each issue, make one focused change and add tests. Use fake Claude for automation. Keep inference local and cloud off by default. Require explicit approval for paid requests. Require real editor checks for UI verification.
- Update roadmap status, remaining work, resume point, progress (date, change, tests, limitations and next task) and affected guides together. Before pushing check formatting, lint, relevant tests and diffs for secrets, transcripts and private paths.
- Commit and push tested work to origin/dev promptly. Follow Actions to completion and repair failures before continuing. Stop after two failed fixes. Merge each completed green letter or visibility part into main and check its push too. Never force-push or rewrite published history. Obtain approval for tags, releases, remote branch deletion, repository settings and public posts.
