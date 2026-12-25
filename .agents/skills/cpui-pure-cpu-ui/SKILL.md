---
name: cpui-pure-cpu-ui
description: Design, implement, and test pure-CPU immediate-mode UI views, Frame::cell_* monospace canvases, and zero-allocation steady frames in rscode-workbench.
---

# Pure-CPU `cpui 0.4.3` Workbench & `Frame::cell_*` Skill

Use this skill whenever working on `crates/rscode-workbench` or `crates/rscode`.

## 1. Dual-Layer Pure-CPU Rendering Split

- **Shell & Overlays (`cpui` immediate-mode controls)**:
  - Use `cpui` built-in layout/widgets for Title Bar, Activity Bar (`48px`), resizable Side Bar / Bottom Panel splitters, Tab Bar (`35px`), Breadcrumbs (`22px`), virtualized trees (Explorer, Search, SCM, Extensions, Debug), Quick Input (`600px` modal), completion popups, and pure-CPU Markdown hover cards.
- **High-Throughput Monospace Canvases (`ui.custom_area` + `cpui-render::Frame::cell_*`)**:
  - Code Editor viewport, Side-by-Side Diff viewport (with `zeno` Bézier connector bands and wavy diagnostic underlines), and Integrated Terminal viewport MUST draw visible rows only (`O(visible_cells)`) via `Frame::cell_char`, `cell_ascii_run`, `cell_text`, and `cell_ligatures`.
  - Rasterize SVG file icons and vector paths offscreen via `zeno` into `SvgIconCache` bitmaps; never re-parse SVG XML during `ui()`.

## 2. Non-Blocking Main-Thread & Zero-Allocation Settled Frames

1. **Snapshot-Only `ui()`**: All disk I/O, `notify` watches, fuzzy/regex search, `tree-sitter`/`syntect` parsing, `git` porcelain v2 calls, PTY reads, and LSP/DAP JSON-RPC framing run on background `std::thread` workers communicating over bounded channels + `Waker::wake`.
2. **Zero Steady-Frame Heap Allocations**:
   - Avoid `format!(...)` -> `String`, `.to_owned()`, or temporary `Vec` allocations inside hot `ui()` paths when state is unchanged; reuse scratch buffers on `WorkbenchApp` or sub-view state structs.
   - Verify with the counting global allocator gate (set `CPUI_ALLOC_TRACE=1` to dump allocation backtraces if non-zero):
     ```sh
     CPUI_ALLOC_TRACE=1 mise exec -- cargo test -p rscode-workbench --test m3_steady_zero_alloc -- --nocapture
     ```
   - Settled frames must assert `output.repaint == false` (`0%` idle CPU).

## 3. Windowless Pure-CPU UI Testing (`cpui-test`)

- `cpui-test` runs **100% headless in-memory on CPU** using `cpui::Offscreen::with_fonts(..., &cpui_test::fonts())`—no display server or `xvfb-run` is needed on macOS, Linux, or Windows.
- Every new workbench panel, chord flow, or canvas overlay must include a deterministic headless test under `crates/rscode-workbench/tests/`.

## 4. Monolith Ratchet Rule (`crates/rscode-workbench/src/lib.rs`)

- `crates/rscode-workbench/src/lib.rs` is a grandfathered exception in `scripts/file-size-exceptions.txt`.
- Never dump new feature subsystems directly into `lib.rs`; place new views/state machines (`enum State` + `step(&mut State, Event) -> Effects`) in focused submodules (`<= 600` target / `<= 1,200` max non-test lines) and run `./scripts/guardrails.sh --update-exceptions` whenever `lib.rs` shrinks.

## 5. Zero `cpui`-Skinned Widget Rule & Live-DOM Truth (`ADR-0006`)

- **Never** use opinionated `cpui` skinned widgets (`ui.context_menu`, `ui.menu_bar`, `ui.tabs`, `ui.select`, `ui.checkbox`, `ui.text_input`, `ui.button`, `ui.breadcrumb`, `ui.kbd`, `ui.tooltip`) in workbench views; always render through `crates/rscode-workbench/src/vsc_ui/` primitives backed directly by `rscode-theme::WorkbenchColors` (`VscPalette::from_workbench_colors`, never reverse-derived from `cpui::Theme` or hardcoded hex fallbacks).
- **Never** hand-author or synthesize guessed geometry/color numbers in `specs/`; all layout bounds (`<= 1.0px`) and surface/border/hover RGBA swatches (`<= 2/255`) must match live Playwright `_electron.launch` captures in `specs/vscode-1.151.1-live-dom.json` and `specs/golden-crops/`.

## 6. 18-Widget `cpui` Visual Wrapper Ban & Full-Workbench `ui-pair` Rule (`ADR-0008`)

- Never call `ui.tooltip_with(`, raw `ui.scroll(`, `ui.badge(`, `ui.resizable(`, `ui.menu_item(`, `ui.menu_separator(`, `.shadow_lg(`, or `.shadow_md(` outside their single designated `vsc_ui/` primitive (`VscHoverTooltip`, `VscScrollArea`, `VscBadge`, `WorkbenchSash`, `VscFloatingMenu`).
- Never use synthetic `IsolatedWidgetApp` harnesses for visual parity tests; drive full `WorkbenchApp` through interactive `specs/ui-pairs/*.steps.json` sequences covering hover, active/pressed, left-click focus, editor-click blur downgrade, 10-zone right-click context menus, submenu diagonal corridors, and scrollbars.
