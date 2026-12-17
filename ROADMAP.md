# CLI harness roadmap

The initial Rust release targets local inference. The comparison covers the [Codex CLI](https://developers.openai.com/codex/cli/features/) and [Claude Code extension model](https://code.claude.com/docs/en/features-overview). Recheck each reference when implementing a milestone. These are capability targets, with independent implementation and tests.

| Priority | Current boundary | Deliverable and release check |
|---|---|---|
| P0 | Local read, search, edit, create, shell and single-file undo | Test approval refusal, indirect paths, interrupted writes, changed files and shell termination on Windows and Unix. Add isolated command execution, network policy, scoped permissions and reviewable audit records. Verify denied operations leave no changes. |
| P0 | Single conversation with token counting and turn eviction | Restore interrupted turns safely, migrate saved conversations, add explicit session selection, branching and compact summaries. Replay fixtures at each context limit without orphaned tool results. |
| P0 | Blocking model transport and editor requests | Make cancellation immediate during connection, streaming and tool execution. Reject overlapping turns. Add versioned event schemas, exit codes, retry limits and machine-readable errors. Test with a stalled server. |
| P0 | Interactive terminal and JSON-RPC bridge | Exercise keyboard navigation, paste, resize, Unicode, session recovery, calibration and approval previews in real PTYs. Check compatibility against previous editor transcripts. |
| P1 | Basic file tools and diffs | Add patch sets, transactional review, checkpoints, Git status, worktree isolation and review of staged changes. Prove rollback preserves unrelated user edits. |
| P1 | Simple config and system instructions | Add hierarchical project instructions, trust prompts, named profiles, plan-only execution, custom commands and reusable skills. Test precedence and malicious repository fixtures. |
| P1 | Fixed built-in tools | Add permissioned MCP clients, hooks, plugin manifests, typed tool discovery and resource limits. Test hostile output and disconnected servers. |
| P1 | One local agent | Schedule read-only research workers and isolated write workers with budgets, cancellation, ownership and merge review. Measure conflict rate and time to verified completion. |
| P2 | Text input and a single model endpoint | Add optional image input, file references, model selection, provider adapters, opt-in search and network controls. Verify offline mode sends no external requests. |
| P2 | One-shot JSON and stdio | Add streaming JSON for CI, schema-constrained final answers, SDK examples, IDE adapters, background jobs, notifications and explicit remote handoff. Test reconnect and secret redaction. |
| P2 | Local timing and calibration | Add task suites measuring correctness, tool latency, memory, long-context performance and cold start. Publish reproducible platform builds, dependency notices, SBOM and signed updates. |

Keep model-dependent benchmarks separate from deterministic tests. Require an explicit trust decision before enabling integrations that can send workspace data off-device.
