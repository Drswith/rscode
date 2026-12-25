---
name: milestone-verification-sop
description: Run the complete rscode local quality gate suite, ratchet file-size exceptions downward, and prepare milestone completion artifacts for Linear P-DRS-15.
---

# Milestone Verification & Closeout SOP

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
- Confirms folder-shape hygiene, zero `use crate::*;` wildcards, `#![forbid(unsafe_code)]` / `cpui*` boundaries, zero leaked local paths (`/Users/...`), and zero `marketplace.visualstudio.com` references in `crates/`.

## 2. Full Compiler, Compliance & Headless UI Gate (`mise run gate`)

```sh
mise run gate
```

This executes all four required workspace gates under the pinned `mise.toml` Rust toolchain:
1. `cargo deny check licenses bans` (exit `0`, zero Copyleft & zero GPU/WebView crates)
2. `cargo check --workspace --all-targets` (zero warnings)
3. `cargo test --workspace --no-fail-fast` (includes `architecture_dag_gate` and `m3_steady_zero_alloc`)
4. `cargo clippy --workspace --all-targets -- -D warnings` (zero warnings)

## 3. Documentation & Linear `P-DRS-15` Sync Rules

- If architectural scope, ADRs, or crate interfaces changed (per the Work Intake Gate in `AGENTS.md`), update `docs/ARCHITECTURE.md` / `docs/ADR-*.md` in the repository first, then mirror to Linear `P-DRS-15` native Project Documents.
- Record concrete verification receipts (test counts, zero-alloc frame readout, `cargo-deny` exit status) in the Linear issue completion comment.

## 4. Two-Sided Visual Parity Audit Gate (`ADR-0006` — Mandatory for UI Tasks)

- Before closing any `rscode-workbench` or `rscode-theme` UI task, verify two-sided parity against real `Code - OSS 1.151.1` golden crops (`specs/golden-crops/`) and live DOM computed styles (`specs/vscode-1.151.1-live-dom.json`) — never single-sided `--rscode-only` screenshots or self-authored spec constants:
  - `<= 1.0px` bounding-box & symmetry gate (e.g., Title Bar `35px`, Command Center `|center_x - win_w/2| <= 0.5px`).
  - `<= 2/255` per-channel RGB swatch audit across idle/border/hover/focus pixels and `layout_ssim >= 0.96` across all 16 golden UI regions (`cargo xtask visual-audit` + `vsc_visual_parity_gate`).

## 5. Unmasked Interactive `ui-pair` Gate (`ADR-0008` — Replaces Masked Static SSIM)

- Never mask out text, icons, or rounded corners with `glyph_interior_mask`. All `3 modes × 42 interactive frames = 126` full-`WorkbenchApp` `ui-pair` frames must pass unmasked structural pixel diff (`< 0.5%` outside `1px` glyph AA ring, channel tolerance `<= 3/255`) and glyph/icon bounding-box centroid projection (`<= 1.5px` position delta, `<= 8/255` foreground peak delta) directly inside `cargo test --workspace` (`mise run gate`).
