# Lithocode development

- When you use a useful agent capability, skill, MCP integration, automation or tool workflow while working here, check the capability table in ROADMAP.md. Add missing workflows or update existing rows with current support and a testable next step. Distinguish development tools from shipped features.
- Keep the root and VS Code READMEs accurate for the source tree and label differences from packaged releases. After pushes, check the rendered GitHub pages for dev and main, including mobile layout, navigation, logos and release links. Use tools/github_smoke.py to check tags and asset hashes.
- Start on dev. Test each change and follow the GitHub run through completion. Merge tested commits to main and check that branch too. Preserve unrelated local changes and keep pairing tokens out of version control.

## Ownership and delegation

- The lead owns the roadmap, design, billing, credentials, permissions, security and final review. Check available models. Use the cheapest suitable GPT for searches, summaries, docs and mechanical edits and a mid-tier GPT for scoped code and tests. Move up one tier after two failures. Keep small tasks local.
- Give each agent a goal, allowed files, constraints, acceptance check and short report limit. Use separate worktrees for code writers and run agents in parallel only for disjoint files. Agents send permission blockers to the lead. They must never ask the user for escalation, handle credentials, push, merge or change settings. The lead reviews diffs and reruns tests.

## Delivery

- Check status and fetch first. Reproduce each issue, make one focused change and add tests. Use fake Claude for automation. Keep inference local and cloud off by default. Require explicit approval for paid requests. Require real editor checks for UI verification.
- Update roadmap status, remaining work, resume point, progress (date, change, tests, limitations and next task) and affected guides together. Before pushing check formatting, lint, relevant tests and diffs for secrets, transcripts and private paths.
- Commit and push tested work to origin/dev promptly. Follow Actions to completion and repair failures before continuing. Stop after two failed fixes. Merge each completed green letter or visibility part into main and check its push too. Never force-push or rewrite published history. Obtain approval for tags, releases, remote branch deletion, repository settings and public posts.
