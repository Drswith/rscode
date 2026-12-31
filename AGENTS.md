# AGENTS.md — Drswith/rscode

`rscode` (`Apache-2.0`) is a lightweight, **100% pure-CPU software-rendered** code editor built on `DEEIX-AI/cpui` (`=0.4.3`), referencing clean-room headless `Apache-2.0` primitives from `DEEIX-AI/Winc` strictly capped at `v0.1.970` (`b16b8282`), with 100% `Code - OSS` (VS Code) six-zone UX, keychords, JSONC themes, and Codicons/Seti/SVG icons.

## 1. Work Intake Gate (Coordinator vs. Worker Contract)

Before writing code, classify the request:

- **Direct Worker Execution (proceed immediately)**:
  - Implementing scoped milestone features/fixes within frozen crate boundaries (`docs/ARCHITECTURE.md`).
  - Decomposing oversized `.rs` files (ratcheting down `scripts/file-size-exceptions.txt`).
  - Adding unit tests, `cpui-test` headless frame assertions, or steady-frame zero-allocation checks.
- **Gate-Blocked Changes (STOP — update `docs/ADR-*.md` & Linear `P-DRS-15` spec first)**:
  - Adding, upgrading, or unpinning external crates in `Cargo.toml` or weakening `deny.toml`.
  - Changing crate DAG direction, `#![forbid(unsafe_code)]`, or `cpui*` dependency isolation.
  - Altering default VS Code Command IDs, two-key chord semantics, or theme/extension schemas.
  - Touching extension marketplace domains or plugin sandbox capabilities (`ADR-0002`).

**Single Source of Progress**: Architectural truth lives in `docs/ARCHITECTURE.md` and `docs/ADR-*.md`. Task status lives in **Linear `P-DRS-15`** and Git history. **Never** commit repo-local `todo.md`, `notes.md`, or scratch progress files.

## 2. Crate Topology & Isolation Boundaries

| Crate | `#![forbid(unsafe_code)]` | `cpui*` Allowed | Role |
| :--- | :---: | :---: | :--- |
| `rscode-core` | Yes | No | Rope buffer (`cr_lines`), multi-cursor transactions, undo/redo, aligned line/char diff |
| `rscode-syntax` | Yes | No | Background `tree-sitter` incremental parsing, folds, breadcrumbs (+ M7 `syntect` `default-fancy`) |
| `rscode-theme` | Yes | No | VS Code JSONC `"include"` loader, syntax palette, Codicons/Seti/SVG `zeno` raster cache |
| `rscode-workspace` | Yes | No | Virtual file tree, fuzzy `Cmd+P`, streaming regex search, JSONC settings, Git porcelain v2 SCM |
| `rscode-terminal` | `pty/` only | No | `vte` screen grid + controlled OS Unix PTY / Windows ConPTY FFI (isolated in `src/pty/`) |
| `rscode-lsp` | Yes | No | Original `stdio` JSON-RPC 2.0 LSP supervisor, UTF-16 bridge, pure-CPU Markdown hover blocks |
| `rscode-workbench` | Yes | **Yes** | Six-zone VS Code shell, `Frame::cell_*` editor/diff/terminal canvases, `cpui-test` harness |
| `rscode` | `macos_menu/` only | **Yes** | CLI launcher, `cpui-desktop::SingleInstance` (`io.github.drswith.rscode`) & macOS `NSMenu` bridge |

## 3. Five Non-Negotiable Redlines (Never-Do List)

1. **Zero Main-Thread Blocking & Zero Settled-Frame Allocations**:
   - `cpui` is immediate-mode (`ui()` has no Tokio runtime). **Never** run disk I/O, directory walks, JSONC parsing, regex search, `tree-sitter`/`syntect` parsing, SVG XML parsing, PTY reads, LSP/DAP `stdio`, `git` subprocesses, `.vsix` unpacking, or `wasmi` execution inside `ui()`.
   - Run heavy work on dedicated `std::thread` workers, publish immutable snapshots over bounded channels, and trigger `Waker::wake`. Settled frames must perform **`0` heap allocations** (`crates/rscode-workbench/tests/m3_steady_zero_alloc.rs`).
2. **100% Pure-CPU & Zero System WebView**:
   - Lock `cpui = "=0.4.3"` and `cpui-render = "=0.4.3"` (never downgrade to `0.4.1`/`0.4.2` DXGI builds).
   - Never introduce GPU crates (`wgpu`, `metal`, `d3d12`, `vulkano`, `glow`, `vello`, `skia-safe`) or system WebViews (`wry`, `tao`, `webkit2gtk`, `webview2-com`, `objc2-web-kit`), enforced by `deny.toml`.
3. **Clean-Room GPL-3.0 & Marketplace Redline**:
   - **Never** inspect, diff, or port any `DEEIX-AI/Winc` code from `PR #634` (`v0.2.0`) onward (`GPL-3.0-or-later`). Headless reference is strictly frozen at `v0.1.970` (`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`).
   - **Never** connect to `marketplace.visualstudio.com`; online `.vsix` discovery/downloads (M7) must strictly target `open-vsx.org` or offline `.vsix` files. Keep `NOTICE` updated for all permissive attributions.
4. **Pure-Rust Minimalist Stack & Cross-Platform Path Hygiene**:
   - Git uses `git` porcelain v2 subprocesses (no `libgit2`); M7 TextMate grammars use `syntect` (`default-features = false, features = ["default-fancy"]`, zero C `Oniguruma`); M9 extensions use `wasmi` interpreter (zero `wasmtime` Cranelift JIT).
   - Keep `ropey` on `cr_lines` (never `unicode_lines`) so line numbers match `rustc`/`git`/`rg`. Strip Windows `\\?\` prefixes before passing paths to external child processes (`git`, LSP, DAP, tasks).
5. **100% VS Code Keymap & File/Folder Shape Ratchet**:
   - Never map JetBrains defaults (`Cmd/Ctrl+D` = add next match selection, **never** duplicate line; `Cmd/Ctrl+W` = close active tab, **never** expand selection).
   - Keep non-test `.rs` files `<= 600` lines (soft warn) and `<= 1,200` lines (hard error). Grandfathered files in `scripts/file-size-exceptions.txt` are on a strict downward-only ratchet (decompose `crates/rscode-workbench/src/lib.rs` into focused submodules whenever touching it). Never use `use crate::*;`, and move `>= 3` `foo_*.rs` sibling files into `foo/`.

## 4. Deterministic Verification Gates

Run `./scripts/guardrails.sh` (instant zero-Cargo check) and `mise run gate` before finishing any task:

```sh
./scripts/guardrails.sh
mise exec -- cargo deny check licenses bans
mise exec -- cargo check --workspace --all-targets
mise exec -- cargo test --workspace --no-fail-fast
mise exec -- cargo clippy --workspace --all-targets -- -D warnings
```

## 5. On-Demand Reference & Skill Map

- Architecture & V1.0–V2.0 (`M0–M9`) blueprint: `docs/ARCHITECTURE.md`
- Pure-CPU pipeline & clean-room baselines (`B1–B6`): `docs/ADR-0001-pure-cpu-and-clean-room-baselines.md`
- Zero-JS `.vsix` + `syntect` dual-track & 3-tier `wasmi` plugin funnel: `docs/ADR-0002-declarative-vsix-and-three-tier-plugin-architecture.md`
- Cross-platform `cargo xtask dist` desktop packaging, dual-mode CLI shims & signing pipeline: `docs/ADR-0003-cross-platform-desktop-packaging-and-release-pipeline.md`
- V2.1–V2.5 (`M10–M14`) `Code - OSS 1.151.1` parity (split-group close & 2Hz cursor blink, `WhenExpr` context menus/warm tooltips, 3-tier honest lossless JSONC CST settings, `Dark/Light 2026` + `Modern UI` shell, 6-axis `Customize Layout`, Command Center/Keybindings recorder & Vanilla VS Code golden UI parity): `docs/ADR-0004-v2-1-modern-ui-settings-layout-and-context-ux.md`
- V2.6–V2.8 (`M15–M17`) zero-rework 1:1 DOM geometry gate & `vsc_ui` locked primitives, cross-platform Menu Bar (`NSMenu` / custom `menuBarVisibility`), Notifications Center/progress Toasts, Explorer `PaneView` accordion (`Outline`/`Timeline`) & Multi-Root `.code-workspace`: `docs/ADR-0005-zero-rework-1-to-1-ui-menubar-notifications-and-multi-root.md`
- V2.9 (`M18` / `DRS-331–DRS-335`) anti-cheat live Electron DOM & 16 golden-crop truth (`specs/vscode-1.151.1-live-dom.json` + `specs/golden-crops/`), ~95-token direct `WorkbenchColors -> VscPalette` plumbing, 100% zero `cpui`-skinned widgets (`VscTextInput`, `VscButton`, `VscBreadcrumbs`, `VscKeybindingLabel`, `VscHoverTooltip`, symmetric `35px` Command Center & hover-brightened `VscFloatingMenu`), and two-sided RGB swatch + `1px` BBox + region SSIM `visual-audit` gate: `docs/ADR-0006-v2-9-anti-cheat-live-electron-truth-zero-cpui-skin-and-visual-diff-gate.md`
- V3.0 (`M19` / `DRS-336–DRS-339`) zero-JS Open VSX language pack NLS engine (`contributes.localizations` + `package.nls.<locale>.json` + `xtask nls-audit`), one-click settings/keybindings/themes/language-pack import from VS Code/Cursor/VSCodium, and 442-part machine-verified coverage ledger (`xtask ledger-check`) + `compactFolders` / tree `TypeNavigation` / `Local History`: `docs/ADR-0007-v3-0-openvsx-nls-language-packs-coverage-ledger-and-vscode-import.md`
- V3.1 (`M20` / `DRS-340–DRS-344`) 18-widget `cpui` visual wrapper ban (`VscScrollArea`, stateful `VscHoverTooltip`, `VscBadge`, split single-key `VscKeybindingLabel`), 42-frame × 3-mode full-`WorkbenchApp` interactive `ui-pair` harness (click/right-click/hover/submenu/focus/blur/scroll), and unmasked `<0.5%` structural pixel diff + `<=1.5px` glyph-centroid `cargo test` gate: `docs/ADR-0008-v3-1-18-widget-cpui-skin-ban-42-frame-ui-pair-and-unmasked-pixel-gate.md`
- V3.2 (`M21` / `DRS-346–DRS-352`) Task #0 `scripts/ref-dump/` live Electron truth dump (`specs/vscode-1.151.1-ref/{ref-dom-boxes,ref-menus,ref-commands-and-keys,ref-core-settings}.json`, zero hand-tuned sizes or hand-written menu builders, central data-driven `MenuRegistry`) + permanent ban on `rscode-baseline` self-snapshots + `1280×800` full-window dual-app `pixel-check` / `ui-pair` engine, `300px` factory geometry & caret/inline-shortcut `VscHoverTooltip`, breadcrumb file/symbol tree pickers & full `MenuId` context menus (`Split & Move >`, `StatusBarContext`, single-ring right-click focus), true side-by-side multi-pane `Split Terminal` & connected Panel tabs, 1:1 overhaul of all 5 Activity Bar views, `1.151.1` floating modal `Settings`/`Keyboard Shortcuts` shell (`1024×612`, `[Open JSON | Dock to Editor | Maximize | ×]`) + centered keybinding recorder, and **4-Pillar `180/180` (`60×3`) `1280×800` live-Electron hard CI gate** (`ADR-0009` Rev 3, `v0.3.2`): `docs/ADR-0009-v3-2-ban-self-baseline-full-activity-panels-true-split-terminal-and-180-frame-live-gate.md`
- V3.3 (`M22` / `DRS-353–DRS-355`) pixel-level margins, `4px` sidebar list insets, modified folder `•` dot, consistent tree indent guides, Modern `8px` accordion dividers, `12px` SCM/search margins, `20px` sidebar header padding, Modern left-aligned Command Center (no search icon), roomy tabs + trailing `⋯`, `16px` breadcrumbs, `28px` status bar `pb(4)`, bottom panel `8px/12px` & `panel_tab_bar.rs` split, terminal `10px/8px` padding, modal header divider/border, full-width `Settings` search & inset TOC, `26px` `Keyboard Shortcuts` row insets, and **Pass 5 Pillar 4 downward ratchet** (`med=5.49% <= 6.0%`, `max=29.22%`, `FloatingModalPrefs <= 32.5%`, `v0.3.3`): `docs/ADR-0010-v3-3-pixel-margins-spacing-and-modal-micro-typography-parity.md`
- V3.4 (`M23` / `ADR-0011`): Read-only `$VSCODE_SRC` (`./scripts/bootstrap-vscode-src.sh`, `Code - OSS 1.151.1` MIT) direct `.css`/`.ts`/`.test.ts` porting (zero screenshot eyeballing), deterministic macOS dual-real-window `CGEvent` driver & connected-component auto diff-cluster slicer (`scripts/macos-cua-pair/` + `cargo xtask cua-pair`), complete removal of `h.app.*` test backdoors and full-line editor/terminal masks, `126/126` `assert!(live_metrics.passed)` widget-crop enforcement + ratcheting all `180/180` `1280×800` `FullWindowCategory` ceilings down from `16.5%–32.5%` to `<= 0.5%` (`missing_ink_boxes == 0`), and `scripts/gate-lock.sha256` immutable gate lock: `docs/ADR-0011-v3-4-vscode-src-direct-porting-macos-cua-pair-auto-diff-and-immutable-gate-lock.md`
- V3.5 (`M24` / `ADR-0012` — Historical, superseded by `ADR-0014`): Mandatory physical `$VSCODE_SRC` (`$HOME/.cache/rscode/vscode-1.151.1`) presence check, expansion to **`144/144` (`48×3`) zero-blindspot unmasked widget crops** (`<= 0.5%` per crop, `missing_ink_boxes == 0`, zero subset sampling), `1.0px` live DOM bounding-box & `2/255` surface RGB swatch assertions (removing `modern.rs` 28%-black tray blend, fixing Modern `25px` editor tab / `22px` panel tab inset hover capsules with `0px` tab shift, off-thread `42×42` PNG/SVG extension icon `Bitmap` cache, `searchview.css` dual-row chevron & `Codicon` toggles/`replace-all`, `scm.css` `26px` single-line autogrow commit input & `[✓ Commit | ▾]` split button, and `#1E1E1F` `VscFloatingMenu` across all 10 zones), automatic 3-up triptych diff PNG diagnostics (`target/visual-audit/triptychs/`), and **strict ban on worker edits to `docs/ADR-0012-*.md` or upward threshold edits**: `docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md`
- V3.6 (`M25` / `ADR-0013` — Historical deterministic fixes preserved; Electron pixel-diff locks superseded by `ADR-0014`): Official ratification of `ADR-0012 Route B` cross-engine physical pixel tolerances (`MAX_FG_PEAK_DELTA = 30`, two-sided `1px` tight glyph AA ring, `1.6%–2.5%` text-dense full-window ceilings — zero physical deadlock) paired with 9 deterministic desktop fixes & unit/geometry/token gates (symmetric `22×22` terminal `+` button, `${process}` vs OSC `${sequence}` terminal title split, background `git log` pure-CPU SCM `Graph` swimlanes + 100% valid `Codicon` table gate + centered header actions, pointerless Explorer hover & same-frame zero-jitter `render_caret`, global `workbench.hover.delay` `1500ms` macOS / `500ms` Win-Linux per-bar `HoverGroup`, hidden `|` dividers adjacent to hovered Modern panel tabs, fixed-width Explorer Seti icon column alignment, unified desktop `SF Pro` / `12px Menlo` font activation, and `statusBarItem.hoverForeground` plumbing): `docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md`
- **V4.0 (`M32` / `ADR-0014` — ACTIVE COORDINATOR-LOCKED HARD RULE)**: Route B architectural convergence — preserves `Apache-2.0` pure-CPU core, `2026 Modern UI` layered floating cards (`4px` gap, `8px` radius, `1px` `card_border`), 100% dynamic `.vsix` Color/File-Icon/Product-Icon themes & `settings.json`/`keybindings.json` (zero hardcoded UI colors/icons), and 100% of the 6-axis free-form `Customize Layout` engine (`SideBar Left/Right`, `ActivityBar Default/Top/Bottom/Hidden`, `SecondarySideBar`, `Panel Bottom/Top/Left/Right` + `Alignment`, cross-slot `Move View` drag-and-drop); de-fragilizes Modern UI by unifying editor & panel tabs on symmetric 4-corner `Modern Pill` capsules (removing `concave_shoulder` cutouts & `|` tab dividers) and pointerless viewport-adaptive `1.5s` delayed tooltips (removing `vsc_ui/tooltip/glass.rs` CPU blur & `render_caret` tails, fixing right-docked/horizontal Activity Bar tooltip placement); freezes half-baked secondary UI surfaces (`Ports` removed; `RunAndDebug`, `DebugConsole`, `Remote SSH` UI, and `wasmi` `ExtensionTree` UI hidden by default via `workbench.experimental.enableFrozenViews = false`); and **retires all static/replay Electron screenshot pixel-diff harnesses** (`vsc_ui_pair_parity_gate`, `m21_fullwindow_live_gate`, `visual_audit`, `rokartur` 240m CI job) in favor of the fast pure-Rust `v4_layout_permutation_matrix_gate` (`>= 48` layout permutations × 3 theme profiles): `docs/ADR-0014-v4-0-modern-pill-defragilization-free-layout-matrix-and-honest-feature-freeze.md`
- Specialized workflows (loaded on demand):
  - `.agents/skills/cpui-pure-cpu-ui/SKILL.md` — `cpui 0.4.3` widgets, `Frame::cell_*` grid canvases, zero-alloc & `cpui-test`
  - `.agents/skills/clean-room-gatekeeper/SKILL.md` — `deny.toml`, `NOTICE`, `Winc v0.1.970` ceiling & `open-vsx.org` checks
  - `.agents/skills/milestone-verification-sop/SKILL.md` — full gate execution, ratchet updates & Linear `P-DRS-15` closeout
