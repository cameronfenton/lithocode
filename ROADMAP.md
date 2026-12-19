# Lithocode Roadmap

## Active Blockers
- **v0.5.5 Release Assets (`github-smoke` failing):** The `v0.5.5` GitHub release has no attached assets and predates `release.yml`, causing `tools/github_smoke.py` to fail with `v0.5.5: missing apk`.
  - **Resolution:** Upload `lithocode-0.5.5.apk` and `.vsix` (with matching `.sha256` files and README links) or unpublish the empty `v0.5.5` release so a fresh tag triggers `release.yml` (requires owner approval).

## Up Next
1. **Remote SSH Verification:** Verify Remote SSH guidance, workspace executable guards, and docs on a live Remote SSH host.
2. **D · Compatibility:** Complete remaining compatibility milestones and acceptance checks.
3. **Signed Android Release Packaging:** Add signed APK packaging steps to `release.yml` (requires owner approval for signing secrets).
