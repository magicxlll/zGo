# Gemini / Antigravity Context — zGo (`zgo`)

- Read `AGENTS.md` and `MEMORY.md` first before making changes.
- Query shared ecosystem knowledge cleanly with `zapp-brain query "<từ khóa>" --budget 1500` instead of reading `$HOME/.zapp-brain` broadly.
- Per-app knowledge lives at `$HOME/.zapp-brain/05-Apps-Knowledge/zgo/` (`zgo-PROFILE.md`, `zgo-LESSONS.md`, `zgo-CASES.md`).
- **Mandatory Post-Debug Workflow:**
  1. Bump the patch version via `bash scripts/bump-version.sh` after every debug/fix cycle.
  2. Record new RCA/lessons in `docs/LESSONS_LEARNED.md` (tag `[GLOBAL:security|uiux|audio|git]` for shared lessons) and ADR cases (`### Case: ...`) in `docs/ARCHITECTURE_DECISIONS.md`; update `MEMORY.md`.
  3. Verify with `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and rebuild `./scripts/build-windows.sh` (and/or `./scripts/build-macos.sh`) when UI/platform code changes.
  4. Sync knowledge back to `zapp-brain` via `bash scripts/sync_to_brain.sh`, then `git commit` and `git push origin main`.
- Never track `xkey/`, `dist/`, or `.orca/`. Never place third-party brand names or emojis inside `crates/zgo-ui` HTML bundles.
- Release secret gate: every release artifact must pass `python3 scripts/release_scan.py` (no skip flag; missing scanner or any non-zero exit must stop the release) before uploading or publishing.
