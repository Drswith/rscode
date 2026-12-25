//! Integration tests for `DRS-328` (`M17 [V2.8]`):
//! 1. Default Explorer shows `Folders` + `Outline` + `Timeline` accordion (`Open Editors` hidden);
//!    expanding `Outline`, clicking a symbol jumps line, `Follow Cursor` tracks cursor move,
//!    nested LSP `DocumentSymbol` + `tree-sitter` fusion, `Sort By: Name` / `Category`, and `Filter`.
//! 2. Dragging the accordion sash adjusts height ratios and persists/restores
//!    `pane_ratios` / `pane_expanded` / `pane_visible` across `session.rs` roundtrip.
//! 3. Relocating `Outline` (and `Timeline`) to `Secondary Side Bar` removes it from Explorer stack,
//!    and `Reset View Locations` returns it cleanly.
//! 4. Explorer header `...` menu toggles `Open Editors` visibility.
//! 5. Background `git log --follow` Timeline worker loads commit history and opens commit vs
//!    working-tree diff inside the pure-CPU dual-pane Diff editor.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use cpui_test::{Harness, Role, Setup};
use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};
use rscode_workbench::outline_view::{
    filter_outline_nodes, find_follow_cursor_row, flatten_outline_tree, fuse_outline_sources,
    sort_outline_nodes,
};
use rscode_workbench::vsc_ui::{
    PaneDescriptor, compute_pane_heights, reset_floating_menu_state,
};
use rscode_workbench::{
    DiffSource, ExplorerPaneId, OutlineSortMode, TabKind, ViewContainerId, ViewSlot, WorkbenchApp,
    WorkbenchFontKinds,
};
use rscode_workspace::{CommandId, Platform};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m17-pane-stack-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[allow(deprecated)]
fn doc_sym(
    name: &str,
    kind: SymbolKind,
    start_line: u32,
    end_line: u32,
    children: Option<Vec<DocumentSymbol>>,
) -> DocumentSymbol {
    let range = Range {
        start: Position::new(start_line, 0),
        end: Position::new(end_line, 1),
    };
    DocumentSymbol {
        name: name.to_owned(),
        detail: None,
        kind,
        tags: None,
        deprecated: None,
        range,
        selection_range: range,
        children,
    }
}

#[test]
fn default_explorer_accordion_outline_jump_follow_sort_and_filter() {
    reset_floating_menu_state();
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();

    // Default visible stack: Folders + Outline + Timeline (Open Editors hidden by default).
    assert!(!harness.app.explorer_panes.is_visible(ExplorerPaneId::OpenEditors));
    assert!(harness.app.explorer_panes.is_visible(ExplorerPaneId::Folders));
    assert!(harness.app.explorer_panes.is_visible(ExplorerPaneId::Outline));
    assert!(harness.app.explorer_panes.is_visible(ExplorerPaneId::Timeline));

    // All three headers are exactly 28px high in default Modern UI (`PANE_HEADER_MODERN_HEIGHT`).
    let expected_hdr_h = rscode_workbench::vsc_ui::PANE_HEADER_MODERN_HEIGHT;
    let folders_hdr = harness.app.explorer_panes.stack.header_rects[0];
    let outline_hdr = harness.app.explorer_panes.stack.header_rects[1];
    let timeline_hdr = harness.app.explorer_panes.stack.header_rects[2];
    assert!((folders_hdr.h - expected_hdr_h).abs() <= 1.0);
    assert!((outline_hdr.h - expected_hdr_h).abs() <= 1.0);
    assert!((timeline_hdr.h - expected_hdr_h).abs() <= 1.0);
    assert!(folders_hdr.y < outline_hdr.y && outline_hdr.y < timeline_hdr.y);

    // Folders absorbs remaining space when Outline & Timeline are collapsed.
    let folders_body = harness.app.explorer_panes.stack.body_rects[0];
    assert!(
        (folders_body.h - (harness.app.explorer_panes.stack.last_total_height - 3.0 * expected_hdr_h)).abs() <= 1.0,
        "expanded Folders must auto-fill height when siblings collapse"
    );

    // Inject nested LSP DocumentSymbols for the active tab to exercise fusion, nesting, sort & filter.
    let active_rel = harness
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .expect("active tab")
        .rel_path
        .clone();
    harness.app.outline_state.set_lsp_symbols(
        active_rel,
        vec![
            doc_sym("zeta_fn", SymbolKind::FUNCTION, 1, 3, None),
            doc_sym(
                "AlphaStruct",
                SymbolKind::STRUCT,
                4,
                14,
                Some(vec![
                    doc_sym("run", SymbolKind::METHOD, 6, 10, None),
                    doc_sym("alpha_field", SymbolKind::FIELD, 12, 13, None),
                ]),
            ),
            doc_sym("beta_const", SymbolKind::CONSTANT, 16, 16, None),
        ],
    );

    // Click Outline header to expand it.
    harness.click_at((outline_hdr.x + 40.0, outline_hdr.y + outline_hdr.h * 0.5));
    harness.frame();
    harness.frame();
    assert!(harness.app.explorer_panes.is_expanded(ExplorerPaneId::Outline));
    assert!(harness.app.explorer_panes.stack.body_rects[1].h >= 60.0);

    // Verify nested LSP symbols fused cleanly with live tree-sitter symbols.
    let rows = harness.app.outline_state.cached_rows();
    assert!(rows.len() >= 5, "expected fused LSP + tree-sitter rows, got {rows:?}");
    let alpha_idx = rows.iter().position(|r| r.name == "AlphaStruct").expect("AlphaStruct");
    assert!(rows[alpha_idx].has_children);
    assert_eq!(rows[alpha_idx + 1].name, "run");
    assert_eq!(rows[alpha_idx + 1].depth, 1);
    assert_eq!(rows[alpha_idx + 2].name, "alpha_field");
    assert_eq!(rows[alpha_idx + 2].depth, 1);
    assert!(rows.iter().any(|r| r.name == "zeta_fn"));
    assert!(rows.iter().any(|r| r.name == "beta_const"));

    // Clicking a symbol row jumps the active cursor to that line.
    let beta_row = harness.find(Role::Label, "beta_const").expect("beta_const label");
    let ar = beta_row.rect();
    harness.click_at((ar.x + 10.0, ar.y + ar.h * 0.5));
    harness.frame();
    let cursor_line = harness
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .unwrap()
        .cursor_line;
    assert_eq!(cursor_line, 17, "clicking beta_const (0-based line 16) must jump to 1-based line 17");

    // Follow Cursor tracks cursor movement to the deepest enclosing symbol.
    harness.app.goto_line_in_active_tab(8, Some(1));
    harness.frame();
    let followed = harness.app.outline_state.last_followed_row().expect("followed row");
    assert_eq!(harness.app.outline_state.cached_rows()[followed].name, "run");

    // Sort By: Name orders all root siblings case-insensitively (AlphaStruct < beta_const < zeta_fn).
    harness.app.outline_state.set_sort_mode(OutlineSortMode::Name);
    harness.frame();
    let by_name: Vec<&str> = harness
        .app
        .outline_state
        .cached_rows()
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| r.name.as_str())
        .collect();
    for pair in by_name.windows(2) {
        assert!(
            pair[0].to_lowercase() <= pair[1].to_lowercase(),
            "roots not sorted alphabetically: {by_name:?}"
        );
    }
    let pos = |name: &str| by_name.iter().position(|n| *n == name).unwrap();
    assert!(pos("AlphaStruct") < pos("beta_const") && pos("beta_const") < pos("zeta_fn"));

    // Sort By: Category orders Struct -> Function -> Constant.
    harness.app.outline_state.set_sort_mode(OutlineSortMode::Category);
    harness.frame();
    let by_cat: Vec<&str> = harness
        .app
        .outline_state
        .cached_rows()
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| r.name.as_str())
        .collect();
    let cpos = |name: &str| by_cat.iter().position(|n| *n == name).unwrap();
    assert!(
        cpos("AlphaStruct") < cpos("zeta_fn") && cpos("zeta_fn") < cpos("beta_const"),
        "expected Struct < Function < Constant, got {by_cat:?}"
    );

    // Filter keeps matching child plus its ancestor.
    harness.app.outline_state.set_filter_query("alpha_field");
    harness.frame();
    let filtered: Vec<&str> = harness
        .app
        .outline_state
        .cached_rows()
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(filtered, vec!["AlphaStruct", "alpha_field"]);
}

#[test]
fn accordion_sash_drag_adjusts_ratios_and_persists_across_session_roundtrip() {
    reset_floating_menu_state();
    let dir = temp_dir("session");
    let session_path = dir.join("session.jsonc");
    let (setup, kinds) = make_setup(1280, 800);

    let mut app = WorkbenchApp::with_options(
        Vec::new(),
        Platform::host(),
        None,
        Some(session_path.clone()),
        false,
    );
    app.set_font_kinds(kinds);
    app.explorer_panes.set_expanded(ExplorerPaneId::Outline, true);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();

    let orig_folders_ratio = harness.app.explorer_panes.ratio(ExplorerPaneId::Folders);
    let orig_outline_ratio = harness.app.explorer_panes.ratio(ExplorerPaneId::Outline);
    let sash_rect = harness.app.explorer_panes.stack.sash_rects[0].expect("sash between Folders and Outline");
    let sx = sash_rect.x + sash_rect.w * 0.5;
    let sy = sash_rect.y + sash_rect.h * 0.5;

    // Drag sash UP by 80px -> shrinks Folders, enlarges Outline.
    harness.drag_at((sx, sy), (sx, sy - 80.0));
    harness.frame();

    let new_folders_ratio = harness.app.explorer_panes.ratio(ExplorerPaneId::Folders);
    let new_outline_ratio = harness.app.explorer_panes.ratio(ExplorerPaneId::Outline);
    assert!(
        new_folders_ratio < orig_folders_ratio,
        "dragging up must shrink Folders ratio: {orig_folders_ratio} -> {new_folders_ratio}"
    );
    assert!(
        new_outline_ratio > orig_outline_ratio,
        "dragging up must grow Outline ratio: {orig_outline_ratio} -> {new_outline_ratio}"
    );

    // Toggle Open Editors on and save session.
    harness.app.explorer_panes.set_visible(ExplorerPaneId::OpenEditors, true);
    harness.app.save_session_now().expect("save session");

    let saved_json = fs::read_to_string(&session_path).expect("read session");
    assert!(saved_json.contains("\"pane_ratios\""));
    assert!(saved_json.contains("\"pane_expanded\""));
    assert!(saved_json.contains("\"pane_visible\""));

    // Restore into a fresh WorkbenchApp and assert exact restoration.
    let (setup2, kinds2) = make_setup(1280, 800);
    let mut restored = WorkbenchApp::with_options(
        Vec::new(),
        Platform::host(),
        None,
        Some(session_path),
        false,
    );
    restored.set_font_kinds(kinds2);
    let mut h2 = Harness::with(setup2, restored);
    h2.frame();

    assert!(h2.app.explorer_panes.is_visible(ExplorerPaneId::OpenEditors));
    assert!(h2.app.explorer_panes.is_expanded(ExplorerPaneId::Outline));
    assert!(!h2.app.explorer_panes.is_expanded(ExplorerPaneId::Timeline));
    assert!((h2.app.explorer_panes.ratio(ExplorerPaneId::Folders) - new_folders_ratio).abs() < 0.001);
    assert!((h2.app.explorer_panes.ratio(ExplorerPaneId::Outline) - new_outline_ratio).abs() < 0.001);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn relocating_outline_detaches_from_explorer_and_reset_returns_it() {
    reset_floating_menu_state();
    let (setup, kinds) = make_setup(1440, 900);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();

    assert_eq!(harness.app.explorer_panes.stack.last_count, 3);

    // Relocate Outline -> Secondary Side Bar.
    harness.app.move_view_to_slot(ViewContainerId::Outline, ViewSlot::SecondarySideBar);
    harness.frame();
    harness.frame();

    assert_eq!(
        harness.app.view_containers.slot_of(&ViewContainerId::Outline),
        ViewSlot::SecondarySideBar
    );
    assert_eq!(
        harness.app.explorer_panes.stack.last_count, 2,
        "Explorer accordion must detach Outline when relocated to Secondary Side Bar"
    );
    assert!(harness.app.last_layout.secondary_side_bar_rect.is_some());

    // Reset View Locations docks Outline right back at Explorer bottom.
    harness.app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
    harness.frame();
    harness.frame();
    assert_eq!(
        harness.app.view_containers.slot_of(&ViewContainerId::Outline),
        ViewSlot::PrimarySideBar
    );
    assert_eq!(harness.app.explorer_panes.stack.last_count, 3);
}

#[test]
fn explorer_more_menu_toggles_open_editors_visibility() {
    reset_floating_menu_state();
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();

    assert!(!harness.app.explorer_panes.is_visible(ExplorerPaneId::OpenEditors));
    assert_eq!(harness.app.explorer_panes.stack.last_count, 3);

    // Open Explorer header `...` menu.
    let sb = harness.app.last_layout.side_bar_rect.expect("sidebar rect");
    harness.click_at((sb.x + sb.w - 22.0, sb.y + 17.0));
    harness.frame();

    // Click `Open Editors` inside the dropdown menu.
    let item = harness.find(Role::Label, "Open Editors").expect("Open Editors menu item");
    let ir = item.rect();
    harness.click_at((ir.x + 20.0, ir.y + ir.h * 0.5));
    harness.frame();
    harness.frame();

    assert!(harness.app.explorer_panes.is_visible(ExplorerPaneId::OpenEditors));
    assert_eq!(harness.app.explorer_panes.stack.last_count, 4);
}

#[test]
fn timeline_worker_loads_git_log_follow_and_opens_commit_diff() {
    let dir = temp_dir("timeline-git");
    run_git(&dir, &["init"]);
    run_git(&dir, &["config", "user.name", "Test User"]);
    run_git(&dir, &["config", "user.email", "test@example.com"]);

    let file = dir.join("hello.rs");
    fs::write(&file, "fn main() { println!(\"v1\"); }\n").unwrap();
    run_git(&dir, &["add", "hello.rs"]);
    run_git(&dir, &["commit", "-m", "First version"]);

    fs::write(&file, "fn main() { println!(\"v2\"); }\n").unwrap();
    run_git(&dir, &["add", "hello.rs"]);
    run_git(&dir, &["commit", "-m", "Second version"]);

    // Working tree modification so diff against commit 1 shows real change.
    fs::write(&file, "fn main() { println!(\"v3\"); }\n").unwrap();

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(vec![dir.clone()], Platform::host());
    app.set_font_kinds(kinds);
    assert!(app.open_file(Path::new("hello.rs"), false));
    app.explorer_panes.set_expanded(ExplorerPaneId::Timeline, true);

    let mut harness = Harness::with(setup, app);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        harness.app.poll_background_updates();
        harness.frame();
        if harness.app.timeline_state.commits().len() == 2 {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for git log --follow commits");
        std::thread::sleep(Duration::from_millis(20));
    }

    let commits = harness.app.timeline_state.commits();
    assert_eq!(commits[0].subject, "Second version");
    assert_eq!(commits[1].subject, "First version");

    // Click the older commit row ("First version") to load blob off-thread and open Diff editor.
    let row = harness.find(Role::Label, "First version").expect("First version commit row");
    let rr = row.rect();
    harness.click_at((rr.x + 12.0, rr.y + rr.h * 0.5));

    let diff_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        harness.app.poll_background_updates();
        harness.frame();
        if let Some(tab) = harness
            .app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            && matches!(tab.kind, TabKind::Diff { .. })
        {
            let diff = harness.app.active_diff_tab().expect("active diff state");
            assert_eq!(diff.source, DiffSource::Timeline);
            assert!(diff.left_rope.to_string().contains("v1"));
            break;
        }
        assert!(Instant::now() < diff_deadline, "timed out waiting for timeline diff tab");
        std::thread::sleep(Duration::from_millis(20));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pure_helpers_pane_heights_and_outline_fusion_edge_cases() {
    // Collapsing siblings gives 100% of remaining space to the single expanded pane.
    let panes = [
        PaneDescriptor { key: "a", title: "A", expanded: false, ratio: 0.2, min_body_h: 50.0 },
        PaneDescriptor { key: "b", title: "B", expanded: true, ratio: 0.5, min_body_h: 50.0 },
        PaneDescriptor { key: "c", title: "C", expanded: false, ratio: 0.3, min_body_h: 50.0 },
    ];
    let mut out = [0.0; 3];
    compute_pane_heights(466.0, 22.0, &panes, &mut out);
    assert_eq!(out, [0.0, 400.0, 0.0]);

    // Outline helper functions verify sort/filter/follow on fused symbols.
    let nodes = fuse_outline_sources(
        Some(&[doc_sym("Outer", SymbolKind::STRUCT, 0, 10, Some(vec![doc_sym("inner", SymbolKind::METHOD, 2, 5, None)]))]),
        &[],
        &[],
    );
    let mut sorted = nodes.clone();
    sort_outline_nodes(&mut sorted, OutlineSortMode::Name);
    let filtered = filter_outline_nodes(&sorted, "inner");
    let mut flat = Vec::new();
    flatten_outline_tree(&filtered, &std::collections::HashSet::new(), true, &mut flat);
    assert_eq!(flat.len(), 2);
    assert_eq!(find_follow_cursor_row(&flat, 4), Some(1));
}
