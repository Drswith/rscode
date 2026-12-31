//! M21 Wave 1C (`DRS-349`) integration tests:
//! - True side-by-side multi-canvas `TerminalSplitGroup` + `1px` vertical draggable sash
//! - Independent per-pane `(cols, rows)` resize and `┌ / ├ / └` tree connectors
//! - Modern bottom panel concave-shoulder connected tabs + `screen-full` maximize button
//! - `Problems` 2-level collapsible tree + `Filter` input
//! - `Output` & `Debug Console` channel dropdown + filter + scroll-lock/clear actions

use std::path::PathBuf;

use cpui_test::{Harness, Role, Setup};
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use rscode_workbench::debug::{DebugOutputKind, DebugOutputLine};
use rscode_workbench::terminal_panel::TerminalSplitGroup;
use rscode_workbench::{PanelTab, WorkbenchApp};

fn make_harness() -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None)
        .expect("enable frozen views for debug panel coverage");
    app.set_font_kinds(kinds);
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();
    harness
}

fn has_label(h: &Harness<WorkbenchApp>, text: &str) -> bool {
    h.find(Role::Label, text).is_some()
}

#[test]
fn side_by_side_split_terminal_renders_disjoint_multi_canvas_viewports() {
    let mut h = make_harness();
    assert_eq!(h.app.last_terminal_pane_count(), 1);
    let single_snap = h
        .app
        .terminal_pane_snapshot(0)
        .expect("single terminal snapshot");
    let single_w = single_snap.last_rect.w;
    assert!(
        single_w > 500.0,
        "expected full-width terminal, got {single_w}"
    );

    // Split into 2 side-by-side panes inside the same group.
    h.app.split_terminal(None);
    h.frame();
    h.frame();
    h.frame();

    assert_eq!(h.app.last_terminal_pane_count(), 2);
    assert_eq!(h.app.terminal_split_pairs().len(), 1);
    let group = h
        .app
        .active_terminal_group()
        .expect("active split group")
        .clone();
    assert_eq!(group.len(), 2);
    assert!((group.ratios[0] - 0.5).abs() < 1e-4);
    assert!((group.ratios[1] - 0.5).abs() < 1e-4);

    let s0 = h.app.terminal_pane_snapshot(0).expect("pane 0 snapshot");
    let s1 = h.app.terminal_pane_snapshot(1).expect("pane 1 snapshot");
    assert!(
        s1.last_rect.x >= s0.last_rect.x + s0.last_rect.w - 0.5,
        "split panes must sit physically side-by-side: pane0={:?} pane1={:?}",
        s0.last_rect,
        s1.last_rect
    );
    assert!(
        (s0.last_rect.y - s1.last_rect.y).abs() < 1.0,
        "split panes must share top y edge"
    );
    assert!(
        s0.last_rect.w < single_w * 0.65 && s1.last_rect.w < single_w * 0.65,
        "each split pane must be narrower than single unsplit pane"
    );

    // Split pane 0 again -> 3 panes in same group with `┌ / ├ / └` connectors.
    h.app.split_terminal(Some(0));
    h.frame();
    h.frame();
    h.frame();
    assert_eq!(h.app.last_terminal_pane_count(), 3);
    assert_eq!(TerminalSplitGroup::tree_connector(0, 3), Some("┌"));
    assert_eq!(TerminalSplitGroup::tree_connector(1, 3), Some("├"));
    assert_eq!(TerminalSplitGroup::tree_connector(2, 3), Some("└"));
    assert!(has_label(&h, "┌"));
    assert!(has_label(&h, "├"));
    assert!(has_label(&h, "└"));

    // Drag sash 0 to widen pane 0 and narrow pane 1, verifying independent pixel widths.
    let before_0 = h.app.terminal_pane_snapshot(0).unwrap().last_rect.w;
    let before_1 = h.app.terminal_pane_snapshot(1).unwrap().last_rect.w;
    assert!(h.app.drag_terminal_split_sash(0, 0, 0.15));
    h.frame();
    h.frame();
    let after_0 = h.app.terminal_pane_snapshot(0).unwrap().last_rect.w;
    let after_1 = h.app.terminal_pane_snapshot(1).unwrap().last_rect.w;
    assert!(
        after_0 > before_0 + 40.0,
        "pane 0 must widen after sash drag: before={before_0} after={after_0}"
    );
    assert!(
        after_1 < before_1 - 40.0,
        "pane 1 must narrow after sash drag: before={before_1} after={after_1}"
    );

    // Reset ratios to equal 1/3 widths.
    h.app.reset_terminal_split_ratios(0);
    let eq_group = h.app.active_terminal_group().unwrap();
    for r in &eq_group.ratios {
        assert!((*r - 1.0 / 3.0).abs() < 1e-4);
    }

    // Kill one pane -> 2 panes remain and ratios still sum to 1.0.
    h.app.kill_terminal_at(1);
    h.frame();
    h.frame();
    assert_eq!(h.app.last_terminal_pane_count(), 2);
    let sum: f32 = h.app.active_terminal_group().unwrap().ratios.iter().sum();
    assert!((sum - 1.0).abs() < 1e-4);
}

#[test]
fn terminal_sash_pointer_drag_resizes_panes_interactively() {
    let mut h = make_harness();
    h.app.split_terminal(None);
    h.frame();
    h.frame();
    h.frame();

    let s0 = h.app.terminal_pane_snapshot(0).expect("pane 0");
    let s1 = h.app.terminal_pane_snapshot(1).expect("pane 1");
    let sash_x = s0.last_rect.x + s0.last_rect.w + 0.5;
    let sash_y = s0.last_rect.y + s0.last_rect.h * 0.5;
    let start_w0 = s0.last_rect.w;
    let start_w1 = s1.last_rect.w;

    // The right pane must not cover its half of the sash.
    let edge = s0.last_rect.right() + 1.;
    for dx in [-3., -2., -1., 0., 1., 2.] {
        assert_eq!(h.move_to((edge + dx, sash_y)).cursor == cpui::CursorIcon::ResizeColumn,
            (-2.0..2.0).contains(&dx), "{dx}: {:?} {:?}", s0.last_rect, s1.last_rect);
    }
    assert_eq!(h.move_to((sash_x, sash_y)).cursor, cpui::CursorIcon::ResizeColumn);
    h.secondary_click_at((edge, sash_y));
    h.settle();
    assert!(h.find(Role::Label, "Kill Terminal").is_some());
    h.key(cpui::Key::Escape);
    h.settle();
    let sash_x = edge + 1.;
    h.press_at((sash_x, sash_y));
    h.frame();
    h.move_to((sash_x + 80.0, sash_y));
    h.frame();
    h.release_at((sash_x + 80.0, sash_y));
    h.frame();
    h.frame();

    for i in 0..2 {
        assert!(h.app.terminal_pane_snapshot(i).unwrap().selection.is_none());
    }
    let end_w0 = h.app.terminal_pane_snapshot(0).unwrap().last_rect.w;
    let end_w1 = h.app.terminal_pane_snapshot(1).unwrap().last_rect.w;
    assert!(
        end_w0 > start_w0 + 50.0,
        "pointer drag on terminal sash must widen left pane: {start_w0} -> {end_w0}"
    );
    assert!(
        end_w1 < start_w1 - 50.0,
        "pointer drag on terminal sash must narrow right pane: {start_w1} -> {end_w1}"
    );
}

#[test]
fn canvas_right_click_split_terminal_creates_real_split_group() {
    let mut h = make_harness();
    // Per VS Code 1.151.1 `ref-menus.json`, `Split Terminal` lives in `TerminalTabContext`
    // (right-clicking a terminal list entry in the right pane), not `TerminalInstanceContext`.
    h.app.new_terminal();
    h.settle();
    let pn = h.app.last_layout.panel_rect.expect("panel rect");
    let tab_pt = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("shell") && pn.contains(e.center().0, e.center().1))
        .expect("terminal tab label")
        .center();

    h.secondary_click_at(tab_pt);
    h.frame();
    assert!(
        has_label(&h, "Split Terminal"),
        "TerminalTabContext menu must show Split Terminal"
    );
    h.click(Role::Label, "Split Terminal");
    h.frame();
    h.frame();
    h.frame();

    assert_eq!(
        h.app.terminal_split_pairs().len(),
        1,
        "TerminalTabContext Split Terminal must create split relationship, not standalone new_terminal()"
    );
    assert_eq!(
        h.app.active_terminal_group().map(TerminalSplitGroup::len),
        Some(2),
        "TerminalTabContext Split Terminal must add sibling into same TerminalSplitGroup"
    );
}

#[test]
fn modern_panel_tabs_and_problems_output_debug_console_upgrades() {
    let mut h = make_harness();
    assert!(h.app.shell_metrics().is_modern());

    // Populate Problems diagnostics across 2 files.
    let root = PathBuf::from("workspace");
    h.app.diagnostics_mut_for_test().set_diagnostics(
        root.join("src/alpha.rs"),
        Some(&root),
        vec![
            Diagnostic {
                range: Range::new(Position::new(1, 2), Position::new(1, 5)),
                severity: Some(DiagnosticSeverity::ERROR),
                message: "alpha boom".into(),
                ..Default::default()
            },
            Diagnostic {
                range: Range::new(Position::new(4, 0), Position::new(4, 3)),
                severity: Some(DiagnosticSeverity::WARNING),
                message: "alpha warn".into(),
                ..Default::default()
            },
        ],
    );
    h.app.diagnostics_mut_for_test().set_diagnostics(
        root.join("src/beta.rs"),
        Some(&root),
        vec![Diagnostic {
            range: Range::new(Position::new(9, 1), Position::new(9, 4)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "beta failure".into(),
            ..Default::default()
        }],
    );

    assert_eq!(h.app.diagnostics().file_groups().len(), 2);
    assert_eq!(h.app.diagnostics().file_groups()[0].count_label, "2");
    assert_eq!(h.app.diagnostics().file_groups()[1].count_label, "1");

    // Switch to Problems tab -> verify 2-level tree renders file headers + messages.
    h.app.panel_tab = PanelTab::Problems;
    h.frame();
    h.frame();
    assert!(has_label(&h, "alpha.rs"));
    assert!(has_label(&h, "beta.rs"));
    assert!(has_label(&h, "alpha boom"));
    assert!(has_label(&h, "beta failure"));

    // Collapse alpha.rs -> hides its child diagnostic rows while keeping file header.
    h.app
        .diagnostics_mut_for_test()
        .toggle_file_collapsed("src/alpha.rs");
    h.frame();
    assert!(has_label(&h, "alpha.rs"));
    assert!(!has_label(&h, "alpha boom"));
    assert!(has_label(&h, "beta failure"));

    // Filter to "boom" after expanding.
    h.app.diagnostics_mut_for_test().expand_all_files();
    h.app.diagnostics_mut_for_test().set_filter_text("boom");
    h.frame();
    assert!(has_label(&h, "alpha boom"));
    assert!(!has_label(&h, "beta failure"));

    // Switch to Output tab -> verify channel selector & Filter toolbar render cleanly.
    h.app.panel_tab = PanelTab::Output;
    h.frame();
    h.frame();
    assert!(has_label(&h, "Tasks"));

    // Switch to Debug Console tab -> verify channel dropdown, filter, and REPL render cleanly.
    h.app.debug.console_output.push(DebugOutputLine {
        kind: DebugOutputKind::Stdout,
        text: "hello stdout".into(),
    });
    h.app.debug.console_output.push(DebugOutputLine {
        kind: DebugOutputKind::Stderr,
        text: "oops stderr".into(),
    });
    h.app.panel_tab = PanelTab::DebugConsole;
    h.frame();
    h.frame();
    assert!(has_label(&h, "All Output"));
    assert!(has_label(&h, "hello stdout"));
    assert!(has_label(&h, "oops stderr"));

    h.app.debug.console_ui.active_channel = "Stderr".into();
    h.frame();
    assert!(!has_label(&h, "hello stdout"));
    assert!(has_label(&h, "oops stderr"));
}

#[test]
fn connected_panel_items_keep_their_edges_across_hover_click_and_context_menu() {
    let mut h = make_harness();
    // Leave all four tabs visible even beside the wider Output toolbar.
    h.resize(1500, 800);
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let labels = ["Problems", "Output", "Debug Console", "Terminal"];
    let positions = |h: &Harness<WorkbenchApp>| {
        labels.map(|name| {
            h.all(Role::Label)
                .into_iter()
                .find(|el| el.name() == Some(name) && panel.contains(el.center().0, el.center().1))
                .unwrap()
                .rect()
                .x
        })
    };
    let initial = positions(&h);
    assert_eq!(initial[0], panel.x + 1.0 + 16.0);
    let y = panel.y + 17.0;
    for (i, expected) in [
        PanelTab::Problems,
        PanelTab::Output,
        PanelTab::DebugConsole,
        PanelTab::Terminal,
    ]
    .into_iter()
    .enumerate()
    {
        // The active predecessor owns the last fractional pixel.
        let start = (initial[i] - 16.0).ceil();
        for x in start as i32..initial[i].floor() as i32 {
            let point = (x as f32, y);
            assert_eq!(h.move_to(point).cursor, cpui::CursorIcon::Pointer);
            h.secondary_click_at(point);
            h.frame();
            assert!(has_label(&h, &format!("Hide '{}'", labels[i])), "x={x}");
            h.key(cpui::Key::Escape);
            h.frame();
        }
        h.click_at((start, y));
        h.settle();
        assert_eq!(h.app.panel_tab, expected);
        assert_eq!(positions(&h), initial);
        if i == 0 {
            for j in [2, 3] {
                let point = ((initial[j] - 16.0).floor(), y);
                h.secondary_click_at(point);
                h.frame();
                assert!(has_label(&h, &format!("Hide '{}'", labels[j])));
                h.key(cpui::Key::Escape);
                h.frame();
            }
        }
    }
}

#[test]
fn output_selection_keeps_the_terminal_tab_and_never_renders_ports() {
    let mut h = make_harness();
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let label = |h: &Harness<WorkbenchApp>, name: &str| {
        h.all(Role::Label).into_iter()
            .find(|el| el.name() == Some(name) && el.rect().y >= panel.y && el.rect().y < panel.y + 32.)
            .map(|el| el.rect())
    };
    label(&h, "Terminal").unwrap();
    let output = label(&h, "Output").unwrap();
    h.click_at((output.x + output.w / 2., output.y + output.h / 2.));
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Output);
    assert!(label(&h, "Terminal").is_some());
    assert!(label(&h, "Ports").is_none());
    assert!(h.all(Role::Label).into_iter().all(|el| el.name() != Some("Ports")));
}

#[test]
fn output_overflow_owns_the_hidden_tab_hit_area_and_switches_to_it() {
    use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;

    let mut h = make_harness();
    h.resize(1100, 800);
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let label = |h: &Harness<WorkbenchApp>, name: &str| {
        h.all(Role::Label).into_iter()
            .find(|el| el.name() == Some(name) && el.rect().y >= panel.y && el.rect().y < panel.y + 32.)
            .map(|el| el.rect())
    };
    let terminal = label(&h, "Terminal").unwrap();
    let output = label(&h, "Output").unwrap();
    h.click_at((output.x + output.w / 2., output.y + output.h / 2.));
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Output);
    assert!(label(&h, "Terminal").is_none());
    assert!(label(&h, "Ports").is_none());
    use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
    let ellipsis = VsCodeIconTheme::builtin().codicon_char("ellipsis").unwrap().to_string();
    let more = label(&h, &ellipsis).unwrap();
    let left = (more.x + more.w / 2. - 14.).floor();
    let y = more.y + more.h / 2.;
    for x in [left, left + 14., left + 27.] {
        assert_eq!(h.move_to((x, y)).cursor, cpui::CursorIcon::Pointer);
        h.secondary_click_at((x, y));
        h.frame();
        assert_eq!(active_menu_rect(), None);
    }
    h.click_at((left + 14., y));
    h.frame();
    let menu = active_menu_rect().unwrap();
    let entry = h.all(Role::Label).into_iter()
        .find(|el| el.name() == Some("Terminal") && menu.contains(el.center().0, el.center().1))
        .unwrap().center();
    assert!(h.all(Role::Label).iter().any(|el| el.name() == Some("Debug Console")
        && menu.contains(el.center().0, el.center().1)));
    assert!(h.all(Role::Label).iter().all(|el| el.name() != Some("Ports")));
    h.click_at(entry);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Terminal);
    assert_eq!(label(&h, "Terminal"), Some(terminal));
    assert!(label(&h, "Ports").is_none());
}
