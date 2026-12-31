---
name: milestone-verification-sop
description: Run the complete rscode V4.0 local quality gate suite (guardrails, cargo-deny, zero-alloc, deterministic 6-axis layout permutation matrix gate), ratchet file-size exceptions downward, and prepare milestone completion artifacts for Linear P-DRS-15.
---

# Milestone Verification & Closeout SOP (`V4.0` / `ADR-0014`)

Run this checklist before declaring any milestone task (`DRS-xxx`) complete or opening/merging a PR.

## 1. Structural & Hygiene Pre-Check (Zero-Cargo, < 2s)

```sh
./scripts/guardrails.sh
```

- Confirms production `.rs` line budgets (`<= 600` warn / `<= 1,200` error, or `<= ceiling` for grandfathered entries in `scripts/file-size-exceptions.txt`).
- If you refactored and shrank a grandfathered file, tighten the ceiling immediately:
  ```sh
  ./scripts/guardrails.sh --update-exceptions
  ```
- Confirms folder-shape hygiene, zero `use crate::*;` wildcards, `#![forbid(unsafe_code)]` / `cpui*` boundaries, 18-widget raw `cpui` visual wrapper ban (`VscTextInput`, `VscScrollArea`), zero leaked local paths (`/Users/...`), zero `marketplace.visualstudio.com` references in `crates/`, and coordinator-locked `ADR-0014` integrity.

## 2. Full Compiler, Compliance, Zero-Alloc & Layout Matrix Gate (`mise run gate`)

```sh
mise run gate
```

This executes all four required workspace gates under the pinned `mise.toml` Rust toolchain:
1. `cargo deny check licenses bans` (exit `0`, zero Copyleft & zero GPU/WebView crates)
2. `cargo check --workspace --all-targets` (zero warnings)
3. `cargo test --workspace --no-fail-fast` — includes:
   - `architecture_dag_gate` & `m3_steady_zero_alloc` (`0` heap allocations on settled frames)
   - 100% valid `@vscode/codicons` lookup gate (`is_some()`, zero `[?]` tofu glyphs)
   - `v4_layout_permutation_matrix_gate` (`ADR-0014` §2.3: `>= 48` 6-axis `Customize Layout` permutations × 3 theme/icon profiles verifying zero card overlap, `4px` inter-card gaps, Left/Right compound-card mirroring, sash hit-testing without button occlusion, pointerless viewport-clamped tooltips, and cross-slot `Move View` round-trips)
4. `cargo clippy --workspace --all-targets -- -D warnings` (zero warnings)

## 3. Retired Legacy Electron Pixel-Diff Harnesses (`ADR-0014` Supersedes `ADR-0006`–`ADR-0013` Pixel Locks)

- Per `docs/ADR-0014-v4-0-modern-pill-defragilization-free-layout-matrix-and-honest-feature-freeze.md`, static/replay Electron screenshot pixel-diff gates (`vsc_ui_pair_parity_gate`, `m21_fullwindow_live_gate`, `vsc_visual_parity_gate`, `cargo xtask visual-audit`, `cargo xtask cua-pair`, and `scripts/rokartur/` screenshot replay) are **officially retired** beginning in `M32-T0`.
- Do **not** re-introduce Electron screenshot pixel-diff gates, `concave_shoulder` tab cutouts, `glass.rs` CPU Gaussian blur backdrops, or `render_caret` tooltip tails. Verify all UI work via deterministic pure-Rust geometry, token-plumbing, state-machine, and multi-layout permutation assertions plus real desktop dogfooding.

## 4. Documentation & Linear `P-DRS-15` Sync Rules

- Never modify coordinator-locked `docs/ADR-0014-*.md` or `scripts/guardrails.sh` without explicit user approval.
- If architectural scope or crate interfaces change (per the Work Intake Gate in `AGENTS.md`), update `docs/ARCHITECTURE.md` / `docs/ADR-*.md` first, then mirror to Linear `P-DRS-15` native Project Documents.
- Record concrete verification receipts (test counts, layout matrix permutation count, zero-alloc frame readout, `cargo-deny` exit status) in the Linear issue completion comment.
