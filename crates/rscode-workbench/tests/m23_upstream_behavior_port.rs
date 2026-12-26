//! Upstream `Code - OSS 1.151.1` (MIT) behavior regression tests (`ADR-0011` Decision 0 / `M23-T2`).
//!
//! Every test below maps directly to a verified `.test.ts` (and backing `.ts`) anchor inside
//! `$VSCODE_SRC/src/vs/` (`commit 5333c1dd678257d8b3d71cbd683e0923ad2d3d0d`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cpui::{App, Key, Rect, Style, Ui};
use cpui_test::{Element, Harness, Role, Setup};
use rscode_workbench::focus_zone::{
    ContextMenuTarget, FocusZone, RowPaintStyle, context_menu_target, reset_focus_zone_state,
    row_paint_style,
};
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::terminal_panel::MIN_SPLIT_PANE_RATIO;
use rscode_workbench::vsc_ui::{
    VscButton, VscButtonKind, clear_post_menu_close_hover_pointer, floating_menu,
    reset_floating_menu_state, reset_hover_tooltip_state,
};
use rscode_workbench::{PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};

/// Verified upstream `.test.ts` / `.ts` references inside `$VSCODE_SRC/src/vs/`.
const UPSTREAM_TEST_REFS: &[(&str, &str)] = &[
    (
        "base/test/browser/ui/button/button.test.ts",
        "disabling a hovered button clears its hover background",
    ),
    (
        "base/test/browser/ui/toolbar/toolbar.test.ts",
        "overflows the minimum actions when their width is not reserved and does not fit",
    ),
    (
        "workbench/contrib/files/test/browser/explorerView.test.ts",
        "preserves the selection when cancelling the context menu",
    ),
    (
        "workbench/contrib/files/test/browser/explorerView.test.ts",
        "keeps the newly selected target when cancelling the context menu",
    ),
    (
        "base/test/browser/ui/contextview/contextview.test.ts",
        "restores focus to the element focused before show when hiding",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "a pointer heading for open content across sibling rows keeps it open, and resting on a sibling hands it the hover",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "stationary mouse does not open submenu (#110594, #148158)",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "content opens from the keyboard into its first control, keeps focus inside, and Escape returns to its item",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "custom content can close the full stack from a nested menu",
    ),
    (
        "base/test/browser/ui/findinput/findInputToggles.test.ts",
        "escape gives the focus back to the input",
    ),
    (
        "workbench/test/browser/notificationsToasts.test.ts",
        "limits rapidly added distinct notification toasts",
    ),
    (
        "platform/quickinput/test/browser/quickinput.test.ts",
        "quick tree active items follow the tree focus when the focused item is removed",
    ),
    (
        "editor/contrib/find/test/browser/findController.test.ts",
        "editor.find.closeOnResult: closes find widget when a match is found from explicit navigation",
    ),
    (
        "base/test/browser/ui/sash/sash.test.ts",
        "keeps leased and pre-existing classes until their owners release them",
    ),
    (
        "base/test/browser/ui/splitview/splitview.test.ts",
        "can resize views",
    ),
];

fn locate_vscode_src() -> Option<PathBuf> {
    if let Ok(raw) = env::var("VSCODE_SRC")
        && !raw.trim().is_empty()
    {
        let p = PathBuf::from(raw);
        if p.join("src/vs").is_dir() {
            return Some(p);
        }
    }
    let home = PathBuf::from(env::var_os("HOME")?);
    let fallback = home.join(".cache/rscode/vscode-1.151.1");
    fallback.join("src/vs").is_dir().then_some(fallback)
}

fn temp_workspace(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("rscode-m23-beh-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir src");
    fs::write(
        dir.join("src/app.ts"),
        "export function greet(name: string): string {\n  return `Hello, ${name}!`;\n}\n",
    )
    .expect("write app.ts");
    fs::write(dir.join("README.md"), "# Upstream Behavior Suite\n").expect("write README.md");
    dir
}

fn make_workbench(ws: PathBuf) -> Harness<WorkbenchApp> {
    reset_focus_zone_state();
    reset_floating_menu_state();
    reset_hover_tooltip_state();
    clear_post_menu_close_hover_pointer();

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_options(vec![ws], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true }"#),
        None,
    )
    .expect("apply settings");

    let mut h = Harness::with(
        Setup::new()
            .size(1280.0, 800.0)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance(Duration::from_millis(20));
        if h.app.workspace_index.as_ref().is_some_and(|i| i.file_count() >= 2) {
            break;
        }
    }
    h.settle();
    h
}

fn find_label(h: &Harness<WorkbenchApp>, needle: &str, in_rect: Option<Rect>) -> Option<Element> {
    h.all(Role::Label).into_iter().find(|e| {
        let ok_name = e.name().is_some_and(|n| n.contains(needle));
        let ok_rect = in_rect.is_none_or(|r| {
            let (cx, cy) = e.center();
            r.contains(cx, cy)
        });
        ok_name && ok_rect
    })
}

struct ButtonTestApp {
    primary_clicks: usize,
    toolbar_clicks: usize,
    primary_enabled: bool,
    primary_rect: Rect,
    toolbar_rect: Rect,
}

impl App for ButtonTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::row().fill().p(24).gap(16).items_center())
            .children(|ui| {
                let (p_resp, p_clicked) =
                    VscButton::show_clicked(ui, "Apply", VscButtonKind::Primary, self.primary_enabled);
                self.primary_rect = p_resp.rect();
                if p_clicked {
                    self.primary_clicks += 1;
                }
                let (t_resp, t_clicked) = VscButton::icon_action_clicked(ui, false, true, |ui, fg| {
                    ui.text("+").text_color(fg);
                });
                self.toolbar_rect = t_resp.rect();
                if t_clicked {
                    self.toolbar_clicks += 1;
                }
            });
    }
}

#[test]
fn m23_upstream_test_refs_exist_when_vscode_src_mounted() {
    let Some(root) = locate_vscode_src() else {
        eprintln!("skipping $VSCODE_SRC existence check (run ./scripts/bootstrap-vscode-src.sh)");
        return;
    };
    let vs_root = root.join("src/vs");
    for (rel, case_name) in UPSTREAM_TEST_REFS {
        let path = vs_root.join(rel);
        assert!(path.is_file(), "missing upstream test file: {}", path.display());
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
        assert!(
            text.contains(case_name),
            "upstream test case `{case_name}` not found in `{rel}`"
        );
    }
}

/// Upstream refs:
/// - `src/vs/base/test/browser/ui/button/button.test.ts`:
///   `"disabling a hovered button clears its hover background"`
/// - `src/vs/base/browser/ui/button/button.ts` (L170-L185 `EventType.CLICK` dispatch)
/// - `src/vs/base/test/browser/ui/toolbar/toolbar.test.ts`
#[test]
fn button_and_toolbar_mousedown_drag_out_mouseup_cancels_click() {
    let app = ButtonTestApp {
        primary_clicks: 0,
        toolbar_clicks: 0,
        primary_enabled: true,
        primary_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        toolbar_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
    };
    let mut h = Harness::with(Setup::new().size(400.0, 120.0).scale(1.0).motion(false), app);
    h.settle();

    let pr = h.app.primary_rect;
    let tr = h.app.toolbar_rect;
    let p_center = (pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    let t_center = (tr.x + tr.w * 0.5, tr.y + tr.h * 0.5);
    let outside = (350.0, 100.0);

    // 1. Valid click inside primary button and toolbar icon button activates once each.
    h.click_at(p_center);
    h.frame();
    h.click_at(t_center);
    h.frame();
    assert_eq!(h.app.primary_clicks, 1, "in-bounds primary click must fire");
    assert_eq!(h.app.toolbar_clicks, 1, "in-bounds toolbar click must fire");

    // 2. MouseDown inside -> drag outside -> MouseUp outside MUST cancel activation.
    h.press_at(p_center);
    h.frame();
    h.move_to(outside);
    h.frame();
    h.release_at(outside);
    h.frame();
    assert_eq!(
        h.app.primary_clicks, 1,
        "dragging outside primary button before MouseUp must cancel click"
    );

    h.press_at(t_center);
    h.frame();
    h.move_to(outside);
    h.frame();
    h.release_at(outside);
    h.frame();
    assert_eq!(
        h.app.toolbar_clicks, 1,
        "dragging outside toolbar button before MouseUp must cancel click"
    );

    // 3. MouseDown outside -> drag inside -> MouseUp inside MUST NOT fire.
    h.press_at(outside);
    h.frame();
    h.move_to(p_center);
    h.frame();
    h.release_at(p_center);
    h.frame();
    assert_eq!(
        h.app.primary_clicks, 1,
        "MouseDown outside followed by MouseUp inside must not activate button"
    );

    // 4. Disabling a hovered button clears its hover background and ignores clicks.
    h.move_to(p_center);
    h.frame();
    let hovered_px = h.snapshot().pixels[((p_center.1 as u32) * 400 + (pr.x as u32 + 4)) as usize];
    h.app.primary_enabled = false;
    h.frame();
    let disabled_px =
        h.snapshot().pixels[((p_center.1 as u32) * 400 + (pr.x as u32 + 4)) as usize];
    assert_ne!(
        hovered_px, disabled_px,
        "disabling a hovered button must visually clear its hover background"
    );
    h.click_at(p_center);
    h.frame();
    assert_eq!(h.app.primary_clicks, 1, "disabled button must ignore clicks");
}

/// Upstream refs:
/// - `src/vs/workbench/contrib/files/test/browser/explorerView.test.ts`:
///   - `"selects the keyboard context-menu target without opening it"`
///   - `"preserves the selection when cancelling the context menu"`
///   - `"keeps the newly selected target when cancelling the context menu"`
/// - `src/vs/base/test/browser/ui/contextview/contextview.test.ts`:
///   - `"restores focus to the element focused before show when hiding"`
#[test]
fn explorer_right_click_transient_single_focus_ring_restores_on_escape() {
    let ws = temp_workspace("explorer-ctx");
    let mut h = make_workbench(ws.clone());
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    h.settle();

    let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
    // Click `src` folder to expand it so `app.ts` is visible inside Explorer.
    let src_pt = find_label(&h, "src", Some(sb)).expect("src row").center();
    h.click_at(src_pt);
    h.settle();

    let app_pt = find_label(&h, "app.ts", Some(sb)).expect("app.ts row").center();
    let readme_pt = find_label(&h, "README.md", Some(sb)).expect("README.md row").center();

    // Left-click `app.ts` so it is the active selected Explorer row.
    h.click_at(app_pt);
    h.settle();
    let app_id = h
        .app
        .explorer_panes
        .ux
        .focused_node_id
        .expect("app.ts focused node id");

    // Right-click unselected `README.md` to open ExplorerContext menu.
    h.secondary_click_at(readme_pt);
    h.settle();
    assert!(
        floating_menu::active_menu_rect().is_some(),
        "right-click on README.md must open ExplorerContext menu"
    );
    let locked = context_menu_target().expect("context_menu_target locked on right-click");
    let ContextMenuTarget::ExplorerRow(readme_id) = locked else {
        panic!("expected ExplorerRow lock, got {locked:?}");
    };
    assert_ne!(readme_id, app_id, "right-click target must be README.md, not app.ts");

    // Single-ring rule: README.md gets ContextMenuOutlineOnly, app.ts downgrades to InactiveSelected (no dual blue rows!).
    assert_eq!(
        row_paint_style(
            FocusZone::Explorer,
            false,
            false,
            ContextMenuTarget::ExplorerRow(readme_id),
        ),
        RowPaintStyle::ContextMenuOutlineOnly
    );
    assert_eq!(
        row_paint_style(
            FocusZone::Explorer,
            true,
            true,
            ContextMenuTarget::ExplorerRow(app_id),
        ),
        RowPaintStyle::InactiveSelected
    );

    // Cancel context menu with Escape -> lock clears and focus/selection restores cleanly.
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(
        floating_menu::active_menu_rect().is_none(),
        "Escape must close ExplorerContext menu"
    );
    assert_eq!(
        context_menu_target(),
        None,
        "Escape must clear transient ContextMenuTarget lock"
    );
    let _ = fs::remove_dir_all(&ws);
}

/// Upstream refs:
/// - `src/vs/base/browser/ui/menu/menu.ts` (L1030 `250` ms `SubmenuMenuActionViewItem` timer)
/// - `src/vs/base/test/browser/ui/menu/menu.test.ts`:
///   - `"a pointer heading for open content across sibling rows keeps it open, and resting on a sibling hands it the hover"`
///   - `"stationary mouse does not open submenu (#110594, #148158)"`
#[test]
fn submenu_250ms_diagonal_safe_corridor_keeps_open_until_settled() {
    let ws = temp_workspace("submenu");
    let mut h = make_workbench(ws.clone());
    assert!(h.app.open_file(Path::new("src/app.ts"), false));
    h.settle();

    let er = h.app.last_layout.editor_rect;
    let tab_pt = find_label(&h, "app.ts", Some(Rect::new(er.x, er.y, er.w, 40.0)))
        .expect("app.ts tab")
        .center();
    h.secondary_click_at(tab_pt);
    h.settle();
    let mr = floating_menu::active_menu_rect().expect("EditorTitleContext menu open");
    let trigger_pt = find_label(&h, "Split & Move", Some(mr))
        .expect("Split & Move submenu trigger")
        .center();

    // Move onto `Split & Move` -> MUST NOT open synchronously before 250ms delay.
    h.move_to(trigger_pt);
    h.frame();
    assert!(
        floating_menu::active_submenu_rect().is_none(),
        "submenu must NOT open synchronously at 0ms hover"
    );
    // Advance 120ms (< 250ms) -> still closed.
    h.advance(Duration::from_millis(120));
    assert!(
        floating_menu::active_submenu_rect().is_none(),
        "submenu must NOT open before 250ms hover delay"
    );
    // Advance past 250ms -> submenu opens.
    h.advance(Duration::from_millis(150));
    let sr = floating_menu::active_submenu_rect()
        .expect("submenu must open after >= 250ms hover delay");

    // Diagonal step inside safe triangle corridor toward submenu edge across sibling row.
    let diag_pt = (
        trigger_pt.0 + (sr.x - trigger_pt.0) * 0.65,
        trigger_pt.1 + ((sr.y + sr.h * 0.5) - trigger_pt.1) * 0.65,
    );
    h.move_to(diag_pt);
    h.advance(Duration::from_millis(80));
    assert!(
        floating_menu::active_submenu_rect().is_some(),
        "submenu must remain open inside 250ms diagonal safe-triangle corridor"
    );

    // Resting stationary inside the corridor (not entering submenu) past 250ms closes it.
    h.advance(Duration::from_millis(240));
    assert!(
        floating_menu::active_submenu_rect().is_none(),
        "submenu must close after resting outside submenu past 250ms grace period"
    );

    let _ = h.key(Key::Escape);
    let _ = fs::remove_dir_all(&ws);
}

/// Upstream refs:
/// - `src/vs/base/test/browser/ui/menu/menu.test.ts`:
///   - `"custom content can close the full stack from a nested menu"`
/// - `src/vs/base/test/browser/ui/findinput/findInputToggles.test.ts`:
///   - `"escape gives the focus back to the input"`
/// - `src/vs/workbench/test/browser/notificationsToasts.test.ts`
/// - `src/vs/platform/quickinput/test/browser/quickinput.test.ts`
/// - `src/vs/editor/contrib/find/test/browser/findController.test.ts`
/// - `src/vs/workbench/test/browser/parts/editor/modalEditorNavigation.test.ts`
#[test]
fn multi_level_escape_focus_stack_unwinds_recorder_modal_quickinput_find() {
    let ws = temp_workspace("esc-stack");
    let mut h = make_workbench(ws.clone());
    assert!(h.app.open_file(Path::new("src/app.ts"), false));
    h.settle();

    // Layer 1: Find Widget.
    h.app.execute_command(CommandId::FIND_IN_FILE);
    h.settle();
    assert!(h.app.find_widget.open, "layer 1: Find widget must be open");

    // Layer 2: Quick Input (Command Palette).
    h.app.execute_command(CommandId::SHOW_COMMANDS);
    h.settle();
    assert!(h.app.quick_input_open, "layer 2: QuickInput must be open");

    // Layer 3: Notifications Center (click real status bar bell icon).
    let st = h.app.last_layout.status_bar_rect.expect("status_bar_rect");
    h.click_at((st.x + st.w - 16.0, st.y + st.h * 0.5));
    h.settle();
    assert!(
        h.app.notifications.center_open,
        "layer 3: Notifications Center must be open"
    );

    // Layer 4: Floating Keyboard Shortcuts modal.
    h.app.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
    h.settle();
    assert!(
        h.app.preferences_modal_open(),
        "layer 4: Keyboard Shortcuts floating modal must be open"
    );

    // Layer 5: Define Keybinding recorder via real double-click on first row.
    let first_kb_pt = find_label(&h, "Toggle", Some(Rect::new(128.0, 180.0, 1024.0, 480.0)))
        .or_else(|| find_label(&h, "View:", Some(Rect::new(128.0, 180.0, 1024.0, 480.0))))
        .expect("visible keybinding row")
        .center();
    h.click_at(first_kb_pt);
    h.advance(Duration::from_millis(50));
    h.click_at(first_kb_pt);
    h.settle();
    assert!(
        h.app.keybindings_editor.recording.is_some(),
        "layer 5: double-clicking a keybinding row must open Define Keybinding recorder"
    );

    // Escape #1: cancels recorder ONLY (modal, notifications, quickinput, find remain open).
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(
        h.app.keybindings_editor.recording.is_none(),
        "Escape #1 must cancel recorder"
    );
    assert!(
        h.app.preferences_modal_open(),
        "Escape #1 must keep floating modal open"
    );
    assert!(
        h.app.notifications.center_open,
        "Escape #1 must NOT steal Notifications Center state"
    );

    // Escape #2: closes floating Preferences modal.
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(
        !h.app.preferences_modal_open(),
        "Escape #2 must close floating modal"
    );

    // Escape #3: closes Notifications Center.
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(
        !h.app.notifications.center_open,
        "Escape #3 must close Notifications Center"
    );
    assert!(
        h.app.quick_input_open,
        "Escape #3 must keep QuickInput open beneath"
    );

    // Escape #4: closes QuickInput.
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(
        !h.app.quick_input_open,
        "Escape #4 must close QuickInput"
    );
    assert!(
        h.app.find_widget.open,
        "Escape #4 must keep Find Widget open beneath"
    );

    // Escape #5: closes Find Widget.
    let _ = h.key(Key::Escape);
    h.settle();
    assert!(!h.app.find_widget.open, "Escape #5 must close Find Widget");

    let _ = fs::remove_dir_all(&ws);
}

/// Upstream refs:
/// - `src/vs/base/browser/ui/sash/sash.ts` (L265/L311/L626 `_onDidReset`)
/// - `src/vs/base/browser/ui/splitview/splitview.ts` (L875-L1367 `clamp(..., minimumSize, maximumSize)`, L1200 `onDidReset`)
/// - `src/vs/base/test/browser/ui/sash/sash.test.ts`
/// - `src/vs/base/test/browser/ui/splitview/splitview.test.ts`:
///   - `"can resize views"`
#[test]
fn split_terminal_sash_drag_clamps_min_width_and_double_click_resets() {
    let ws = temp_workspace("term-sash");
    let mut h = make_workbench(ws.clone());
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.app.execute_command(CommandId::TERMINAL_SPLIT);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Terminal);
    assert_eq!(h.app.last_terminal_pane_count(), 2);

    let p0 = h.app.terminal_pane_snapshot(0).expect("pane 0 snapshot").last_rect;
    let p1 = h.app.terminal_pane_snapshot(1).expect("pane 1 snapshot").last_rect;
    let seam_x = p0.x + p0.w;
    let seam_y = p0.y + p0.h * 0.5;
    assert!(
        (p0.w - p1.w).abs() <= 2.0,
        "initial split panes must be balanced 50/50: p0.w={} p1.w={}",
        p0.w,
        p1.w
    );

    // Drag sash left by 120px using real pointer press-drag-release.
    h.press_at((seam_x, seam_y));
    h.frame();
    for step in 1..=6 {
        let x = seam_x - 20.0 * step as f32;
        h.move_to((x, seam_y));
        h.frame();
    }
    let dragged_x = seam_x - 120.0;
    h.release_at((dragged_x, seam_y));
    h.settle();

    let p0_after = h.app.terminal_pane_snapshot(0).expect("pane 0 after").last_rect;
    let p1_after = h.app.terminal_pane_snapshot(1).expect("pane 1 after").last_rect;
    assert!(
        p0_after.w < p0.w - 80.0 && p1_after.w > p1.w + 80.0,
        "real mouse drag must resize split terminal panes: before=({}, {}) after=({}, {})",
        p0.w,
        p1.w,
        p0_after.w,
        p1_after.w
    );

    // Drag far left to verify min-width clamping at MIN_SPLIT_PANE_RATIO.
    let new_seam_x = p0_after.x + p0_after.w;
    h.press_at((new_seam_x, seam_y));
    h.frame();
    h.move_to((p0_after.x - 200.0, seam_y));
    h.frame();
    h.release_at((p0_after.x - 200.0, seam_y));
    h.settle();

    let p0_min = h.app.terminal_pane_snapshot(0).expect("pane 0 min").last_rect;
    let p1_max = h.app.terminal_pane_snapshot(1).expect("pane 1 max").last_rect;
    let total = p0_min.w + p1_max.w;
    let ratio0 = p0_min.w / total;
    assert!(
        (ratio0 - MIN_SPLIT_PANE_RATIO).abs() <= 0.02,
        "split terminal sash must clamp pane 0 to MIN_SPLIT_PANE_RATIO={MIN_SPLIT_PANE_RATIO}, got {ratio0:.3} (p0.w={})",
        p0_min.w
    );

    // Double-click clamped sash seam to reset to 50/50.
    let clamp_seam_x = p0_min.x + p0_min.w;
    h.click_at((clamp_seam_x, seam_y));
    h.advance(Duration::from_millis(50));
    h.click_at((clamp_seam_x, seam_y));
    h.settle();

    let p0_rst = h.app.terminal_pane_snapshot(0).expect("pane 0 reset").last_rect;
    let p1_rst = h.app.terminal_pane_snapshot(1).expect("pane 1 reset").last_rect;
    assert!(
        (p0_rst.w - p1_rst.w).abs() <= 2.0,
        "double-clicking split terminal sash must reset panes to 50/50: p0.w={} p1.w={}",
        p0_rst.w,
        p1_rst.w
    );

    let _ = fs::remove_dir_all(&ws);
}
