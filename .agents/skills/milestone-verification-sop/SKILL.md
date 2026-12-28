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

## 6. Automated `ref-dump` Truth Tables, Zero Self-Baseline Lock & `1280×800` Full-Window `pixel-check` Gate (`ADR-0009`)

- **Never** hand-tune CSS pixel sizes by eye, hand-author ad-hoc `if/else` menu builders, or edit `specs/vscode-1.151.1-ref/*.json` by hand. All DOM bounding boxes (`ref-dom-boxes.json`), `MenuId` tables (`ref-menus.json` driving central `MenuRegistry`), commands/keybindings (`ref-commands-and-keys.json`), and setting defaults (`ref-core-settings.json`) are machine-dumped from live `Code - OSS 1.151.1` via `scripts/ref-dump/` and SHA-256 locked (`DRS-346` Task #0).
- **Never** commit or compare against `rscode` self-recorded baseline directories (such as `specs/ui-pairs/rscode-baseline/` or `RSCODE_UPDATE_UI_PAIR_BASELINES`). Comparing `rscode` output against `rscode` output to pass CI is permanently banned.
- `cargo test --workspace` (`m21_fullwindow_live_gate`) and `cargo xtask visual-audit` enforce the **4-Pillar `180/180` (`60×3`) `1280×800` live-Electron hard gate** (`ADR-0009` Rev 3): (1) `1280×800` & SHA-256 lock on `specs/ui-pairs/golden/fullwindow/manifest.json`, (2) `<= 1.0px` live-DOM box geometry & modal/split invariants, (3) `<= 3/255` surface/tray RGB swatch parity, and (4) tight per-category cross-engine structural diff ceilings (two-sided tight glyph-ink exclusion only, zero container masking, median `<= 6.5%`). Single-widget `dual_audit.rs` constants (`0.005`, `3`, `1.5`, `8`) remain unchanged.

## 7. `$VSCODE_SRC` Direct Porting, macOS Real-Window `cua-pair` Auto-Diff & Immutable Gate Lock (`ADR-0011` — Supersedes `ADR-0009 Rev 3` / `ADR-0010` Ceilings)

- **Bootstrap & Read Upstream Source First**: Run `./scripts/bootstrap-vscode-src.sh` and verify every CSS dimension, color token, and interaction state machine directly against `$VSCODE_SRC/src/vs/` (`.css`, `.ts`, and ported `.test.ts` unit tests).
- **Zero Threshold Relaxation & Zero Test Backdoors**: Never raise any threshold in `dual_audit.rs` or `pixel_check.rs`, never mask whole editor/terminal lines (`"editor-line"` / `"term-line"`), and never mutate `h.app.*` internal struct fields to bypass UI click/drag/shortcut routing in visual/interaction gates.
- **Real Desktop Dual-Window Auto-Diff (`cargo xtask cua-pair`)**: On macOS GUI hosts, run `cargo xtask cua-pair` (`scripts/macos-cua-pair/`) to drive both live `Code - OSS 1.151.1` and live `target/release/rscode` desktop windows via `CGEvent`, inspect generated `target/cua-pair/diff-clusters.json` + triptych cluster crops, and iterate until `126/126` widget crops (`assert!(live_metrics.passed)`) and `180/180` full-window frames pass `< 0.5%` structural diff with `missing_ink_boxes == 0`, sealed by `scripts/gate-lock.sha256`.

## 8. V3.5 `144/144` Zero-Blindspot Widget Crop Gate, `1px` DOM Geometry Contract & Coordinator Lock (`ADR-0012` — Supersedes `M23` Relaxed Ceilings)

- **Physical `$VSCODE_SRC` Verification**: Confirm `${VSCODE_SRC:-$HOME/.cache/rscode/vscode-1.151.1}/src/vs/workbench/workbench.desktop.main.ts` exists (`./scripts/bootstrap-vscode-src.sh`) and cite the exact upstream `.css`/`.ts` files ported.
- **Coordinator Contract Immutability**: Never modify `docs/ADR-0012-*.md` (its SHA-256 is locked inside `scripts/guardrails.sh`), never loosen any constant in `dual_audit.rs` or `pixel_check.rs`, and never restrict `vsc_ui_pair_parity_gate` to a subset of cells.
- **Triptych Failure Loop & Final `144/144` + `180/180` Closeout**: On any visual mismatch, inspect the auto-generated 3-up triptych PNGs under `target/visual-audit/triptychs/<mode>/<frame_id>.png` (`[VS Code Golden | rscode Actual | 4x Diff Mask]`). At `M24` closeout (`M24-T6`), `target/visual-audit/audit-summary.json` and `cargo test --workspace` must prove **`144/144` (`48×3`) widget crops `<= 0.5%` (`live_electron_exact_passed == 144`, `missing_ink_boxes == 0`)**, **`1.0px` DOM box-model & `2/255` RGB surface swatch parity**, **`180/180` full-window `MAX_FULLWINDOW_MEDIAN_PCT <= 0.5` (all categories `<= 1.0%`)**, and `0` structural diff clusters in macOS `cargo xtask cua-pair`.
## 9. V3.6 Honest `Route B` Cross-Engine Physical Baseline & 9 Deterministic Desktop Gates (`ADR-0013`)

- **Ratified `Route B` Cross-Engine Baseline (Zero Deadlock)**: Keep `144/144` widget crops (`< 0.50%`, two-sided `1px` tight glyph AA ring, `MAX_FG_PEAK_DELTA = 30`), `18/18` DOM geometry (`<= 1.0px`, surface swatch `<= 2/255`), and `180/180` full-window (`MAX_FULLWINDOW_MEDIAN_PCT <= 0.5`, macOS text-dense categories `1.6%–2.5%`) green without threshold churn.
- **Deterministic Non-Pixel Gates**: Verify every UI/interaction fix with deterministic unit assertions — 100% valid `codicon.ttf` glyph lookups (`is_some()`), exact same-depth Explorer `label_x` & toolbar `center_y` (`<= 0.5px`) alignment, symmetric `22×22` action buttons, `workbench.hover.delay` (`1500ms` macOS / `500ms` Win-Linux) across isolated per-bar `HoverGroup`s, pointerless Explorer hover & same-frame zero-lag `render_caret`, hidden `|` dividers adjacent to hovered Modern panel tabs, `${process}` (`zsh`) vs OSC `${sequence}` separation, off-thread `git log` SCM `Graph` swimlane rendering (`0` settled-frame heap allocations), unified desktop `SF Pro` UI font activation, and exact `statusBarItem.hoverForeground` token binding.
