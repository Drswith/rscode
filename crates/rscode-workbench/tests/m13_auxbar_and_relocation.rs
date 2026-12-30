//! Integration tests for `DRS-319` (`M13 [V2.4]`):
//! - Mirror-side `Secondary Side Bar` / `Auxiliary Bar` (`Cmd/Ctrl+Alt+B`) opposite `sideBar.location`
//! - `ViewContainerId` cross-pane relocation (`Outline` & `Source Control` -> `SecondarySideBar`),
//!   session persistence (`session.rs`) restoring exact 4-column layout & view ownership, and
//!   `Reset View Locations`
//! - Real pure-CPU `Outline` view rendering active buffer `tree-sitter` / seeded symbols
//! - Title Bar `Customize Layout` popover toggling `Primary Side Bar Position = Right`,
//!   `Panel Alignment = Justify`, and `Window Layout Density = Compact`, immediately reflowing
//!   layout rects and persisting losslessly via `SettingsIoWorker` preserving JSONC comments
//! - `AuxiliaryBar` `WorkbenchSash` drag resize + double-click reset.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Mods, Shortcut};
use cpui_test::{Harness, Setup};
use rscode_workbench::{
    CustomizeLayoutAction, DEFAULT_AUXILIARY_BAR_WIDTH, PanelAlignment, QuickInputMode, ShellMode,
    SideBarLocation, ViewContainerId, ViewSlot, WorkbenchApp, WorkbenchFontKinds,
};
use rscode_workspace::{CommandId, Platform};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn cmd_alt_b() -> Shortcut {
    let mut sc = Shortcut::command('b');
    sc.mods = Mods {
        alt: true,
        ..sc.mods
    };
    sc
}

fn temp_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m13-auxbar-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn wait_for_settings_substr(harness: &mut Harness<WorkbenchApp>, path: &std::path::Path, needle: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        harness.app.poll_background_updates();
        let _ = harness.frame();
        if let Ok(content) = fs::read_to_string(path)
            && content.contains(needle)
        {
            return content;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for `{needle}` in {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn sidebar_title_resets_only_the_relocated_container() {
    use cpui_test::Role;
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    let mut h = Harness::with(setup, app);
    let open_title = |h: &mut Harness<WorkbenchApp>| {
        h.settle();
        let r = h.app.last_layout.side_bar_rect.unwrap();
        h.secondary_click_at((r.x + 40., r.y + 14.));
        h.settle();
        let labels: Vec<_> = active_menu_entries().into_iter().filter_map(|item| match item {
            VscMenuEntry::Item { label, .. } | VscMenuEntry::Submenu { label, .. } => Some(label),
            _ => None,
        }).collect();
        assert!(labels.iter().any(|s| s == "Hide Primary Side Bar"));
        assert!(!labels.iter().any(|s| s.starts_with("Move View to ") || s == "Move To" || s == "Reset View Locations"));
        labels.iter().any(|s| s == "Reset Location")
    };

    assert!(!open_title(&mut h));
    h.key(cpui::Key::Escape);
    h.settle();
    h.app.move_view_to_slot(ViewContainerId::Search, ViewSlot::SecondarySideBar);
    h.app.move_view_to_slot(ViewContainerId::Output, ViewSlot::PrimarySideBar);
    assert!(open_title(&mut h));
    h.click(Role::Label, "Reset Location");
    h.settle();
    let views = &h.app.view_containers;
    assert_eq!(views.active_view(ViewSlot::Panel), Some(&ViewContainerId::Output));
    assert_eq!(views.slot_of(&ViewContainerId::Search), ViewSlot::SecondarySideBar);
}

#[test]
fn cmd_alt_b_toggles_auxiliary_bar_opposite_sidebar_location_both_sides() {
    let (setup, kinds) = make_setup(1440, 900);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    assert!(!harness.frame().repaint);
    assert!(!harness.app.auxiliary_bar_visible);

    // Default `sideBar.location = left` -> Auxiliary Bar must dock on the RIGHT.
    harness.shortcut(cmd_alt_b());
    let out = harness.frame();
    assert!(!out.repaint);
    assert!(harness.app.auxiliary_bar_visible);
    let aux_r = harness.app.last_layout.secondary_side_bar_rect.expect("aux rect");
    let ed_r = harness.app.last_layout.editor_content_rect;
    let sb_r = harness.app.last_layout.side_bar_rect.expect("primary rect");
    assert!(sb_r.x < ed_r.x && ed_r.x + ed_r.w <= aux_r.x + 1.0);

    // Flip `workbench.sideBar.location` to `"right"` -> Auxiliary Bar must mirror to LEFT.
    harness
        .app
        .apply_settings_jsonc(Some(r#"{ "workbench.sideBar.location": "right" }"#), None)
        .unwrap();
    harness.frame();
    let aux_l = harness.app.last_layout.secondary_side_bar_rect.expect("aux rect");
    let ed_r2 = harness.app.last_layout.editor_content_rect;
    let sb_r2 = harness.app.last_layout.side_bar_rect.expect("primary rect");
    assert!(aux_l.x < ed_r2.x && ed_r2.x + ed_r2.w <= sb_r2.x + 1.0);

    // Toggle off via `Cmd/Ctrl+Alt+B`.
    harness.shortcut(cmd_alt_b());
    harness.frame();
    assert!(!harness.app.auxiliary_bar_visible);
    assert!(harness.app.last_layout.secondary_side_bar_rect.is_none());
}

#[test]
fn relocating_outline_and_scm_persists_4col_session_and_resets_defaults() {
    let dir = temp_path("session");
    let session_path = dir.join("session.jsonc");
    let (setup, kinds) = make_setup(1440, 900);

    let mut app = WorkbenchApp::with_options(
        Vec::new(),
        Platform::host(),
        None,
        Some(session_path.clone()),
        false,
    );
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Open Panel + relocate `Outline` and `SourceControl` to Secondary Side Bar.
    harness.app.panel_visible = true;
    harness.app.move_view_to_slot(ViewContainerId::SourceControl, ViewSlot::SecondarySideBar);
    harness.app.move_view_to_slot(ViewContainerId::Outline, ViewSlot::SecondarySideBar);
    harness.app.auxiliary_bar_width = 300.0;
    let out = harness.frame();
    assert!(!out.repaint);

    assert_eq!(
        harness.app.view_containers.slot_of(&ViewContainerId::Outline),
        ViewSlot::SecondarySideBar
    );
    assert_eq!(
        harness.app.view_containers.slot_of(&ViewContainerId::SourceControl),
        ViewSlot::SecondarySideBar
    );
    assert_eq!(
        harness.app.view_containers.active_view(ViewSlot::SecondarySideBar),
        Some(&ViewContainerId::Outline)
    );
    // All 4 columns/zones visible simultaneously.
    assert!(harness.app.last_layout.side_bar_rect.is_some());
    assert!(harness.app.last_layout.secondary_side_bar_rect.is_some());
    assert!(harness.app.last_layout.panel_rect.is_some());
    assert!(harness.app.last_layout.editor_content_rect.w > 120.0);

    harness.app.save_session_now().expect("save session");

    // Restart from the saved session file and verify 100% restoration.
    let (setup2, kinds2) = make_setup(1440, 900);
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

    assert!(h2.app.side_bar_visible);
    assert!(h2.app.auxiliary_bar_visible);
    assert!(h2.app.panel_visible);
    assert_eq!(h2.app.auxiliary_bar_width, 300.0);
    assert_eq!(
        h2.app.view_containers.slot_of(&ViewContainerId::Outline),
        ViewSlot::SecondarySideBar
    );
    assert_eq!(
        h2.app.view_containers.slot_of(&ViewContainerId::SourceControl),
        ViewSlot::SecondarySideBar
    );
    assert_eq!(
        h2.app.view_containers.active_view(ViewSlot::SecondarySideBar),
        Some(&ViewContainerId::Outline)
    );

    // Reset View Locations restores defaults cleanly.
    h2.app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
    h2.frame();
    assert_eq!(
        h2.app.view_containers.slot_of(&ViewContainerId::Outline),
        ViewSlot::PrimarySideBar
    );
    assert_eq!(
        h2.app.view_containers.slot_of(&ViewContainerId::SourceControl),
        ViewSlot::PrimarySideBar
    );
    assert_eq!(
        h2.app.view_containers.slot_of(&ViewContainerId::Preview),
        ViewSlot::SecondarySideBar
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn docked_views_render_once_survive_restart_and_reset_to_their_default_containers() {
    use ViewContainerId::{Explorer, Outline, Problems, Search, Timeline};
    use ViewSlot::{Panel, PrimarySideBar, SecondarySideBar};
    use cpui_test::Role;

    let dir = temp_path("docked");
    let workspace = dir.join("project");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("visible.txt"), "hello").unwrap();
    let start = || {
        let (setup, kinds) = make_setup(1440, 900);
        let mut app = WorkbenchApp::with_options(
            vec![workspace.clone()],
            Platform::host(),
            None,
            Some(dir.join("session.jsonc")),
            false,
        );
        app.set_font_kinds(kinds);
        let mut h = Harness::with(setup, app);
        let deadline = Instant::now() + Duration::from_secs(5);
        while h.app.workspace_index.as_ref().is_none_or(|i| i.file_count() != 1) {
            assert!(Instant::now() < deadline, "workspace index timed out");
            h.frame();
            std::thread::sleep(Duration::from_millis(10));
        }
        h.settle();
        h
    };
    let labels = |h: &Harness<WorkbenchApp>, area: cpui::Rect, name: &str| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| area.contains(e.center().0, e.center().1))
            .filter(|e| e.name().is_some_and(|s| s.eq_ignore_ascii_case(name)))
            .count()
    };
    let has_search_input = |h: &Harness<WorkbenchApp>, side: cpui::Rect| {
        h.all(Role::TextInput)
            .into_iter()
            .any(|e| side.contains(e.center().0, e.center().1))
    };
    let mut h = start();
    h.app.move_view_to_slot(Outline, Panel);
    h.settle();
    assert!(labels(&h, h.app.last_layout.panel_rect.unwrap(), "Outline") > 0);
    assert_eq!(labels(&h, h.app.last_layout.side_bar_rect.unwrap(), "Outline"), 0);

    h.app.detach_view_to_slot(Timeline, PrimarySideBar);
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    assert_eq!(h.app.view_containers.container_of(&Timeline), &Timeline);
    assert!(labels(&h, side, "Timeline") > 0);
    assert_eq!(labels(&h, side, "visible.txt"), 0);

    h.app.dock_view_in(Timeline, Problems);
    h.app.dock_view_in(Search, Explorer);
    h.settle();
    let check_docked = |h: &Harness<WorkbenchApp>| {
        let views = &h.app.view_containers;
        for (id, owner, slot) in [
            (Outline, Outline, Panel),
            (Timeline, Problems, Panel),
            (Search, Explorer, PrimarySideBar),
        ] {
            assert_eq!(views.container_of(&id), &owner);
            assert_eq!(views.slot_of(&id), slot);
            let count = [PrimarySideBar, SecondarySideBar, Panel]
                .into_iter()
                .flat_map(|s| views.views_in(s))
                .filter(|view| **view == id)
                .count();
            assert_eq!(count, 1, "{id:?} must have a single location");
        }
        let side = h.app.last_layout.side_bar_rect.unwrap();
        let panel = h.app.last_layout.panel_rect.unwrap();
        assert_eq!(labels(h, side, "visible.txt"), 1);
        assert_eq!(labels(h, side, "Timeline"), 0);
        assert_eq!(labels(h, side, "Outline"), 0);
        assert!(labels(h, panel, "Problems") > 0);
        assert_eq!(labels(h, panel, "Timeline"), 1);
        assert_eq!(labels(h, panel, "Outline"), 1);
        assert!(has_search_input(h, side));
    };
    check_docked(&h);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let header = h.all(Role::Label).into_iter()
        .find(|e| e.name() == Some("Search") && side.contains(e.center().0, e.center().1))
        .unwrap().rect();
    h.click_at((header.x + 2., header.y + header.h / 2.));
    h.settle();
    assert!(!has_search_input(&h, side));
    h.app.execute_command(CommandId::VIEW_SEARCH);
    h.settle();
    check_docked(&h);
    h.app.save_session_now().unwrap();
    drop(h);
    let mut h = start();
    check_docked(&h);

    h.app.execute_command(CommandId("workbench.action.movePanelToSecondarySideBar"));
    h.settle();
    assert!(h.app.last_layout.panel_rect.is_none());
    h.app.execute_command(CommandId::TOGGLE_PANEL);
    h.settle();
    let empty = h.app.last_layout.panel_rect.unwrap();
    assert_eq!(labels(&h, empty, "Drag a view here to display."), 1);
    assert_eq!(labels(&h, empty, "Timeline"), 0);
    h.app.execute_command(CommandId("workbench.action.moveSecondarySideBarToPanel"));
    h.settle();
    check_docked(&h);

    h.app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    for id in [Outline, Timeline] {
        assert_eq!(h.app.view_containers.container_of(&id), &Explorer);
        assert_eq!(labels(&h, side, id.title()), 1);
    }
    assert_eq!(h.app.view_containers.container_of(&Search), &Search);
    assert!(!has_search_input(&h, side));
    drop(h);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn customize_layout_popover_reflows_and_persists_lossless_jsonc_via_worker() {
    let dir = temp_path("popover");
    let settings_path = dir.join("settings.json");
    let initial_jsonc = r#"{
    // Preserve this user comment verbatim
    "editor.fontSize": 14,
}
"#;
    fs::write(&settings_path, initial_jsonc).expect("write initial settings");

    let (setup, kinds) = make_setup(1440, 900);
    let mut app = WorkbenchApp::with_platform_and_settings(
        Vec::new(),
        Platform::host(),
        Some(settings_path.clone()),
    );
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.app.panel_visible = true;
    harness.frame();

    // Open Customize Layout centered scrollable QuickInput via command.
    harness.app.execute_command(CommandId::CUSTOMIZE_LAYOUT);
    harness.frame();
    harness.frame();
    assert!(harness.app.quick_input_open);
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::CustomizeLayout);
    let pop_rect = harness.app.quick_input_rect().expect("quick input rect");
    assert!(pop_rect.w > 300.0 && pop_rect.h > 200.0);
    // Must be horizontally centered!
    assert!(((pop_rect.x + pop_rect.w * 0.5) - 720.0).abs() <= 2.0);

    // 1. Primary Side Bar Position = Right (index 6 in customize_layout_items)
    let select_action = |h: &mut Harness<WorkbenchApp>, target: CustomizeLayoutAction| {
        let items = h.app.quick_input_items();
        let idx = items
            .iter()
            .position(|it| {
                matches!(
                    it.action,
                    rscode_workbench::QuickInputAction::CustomizeLayout(a) if a == target
                )
            })
            .expect("action present in Customize Layout QuickInput");
        h.app.quick_input_selected = idx;
        h.frame();
        h.shortcut(Shortcut::new(cpui::Key::Enter));
        h.frame();
    };

    select_action(&mut harness, CustomizeLayoutAction::SideBarRight);
    assert!(harness.app.quick_input_open, "keep_open_on_select must keep Customize Layout open");
    assert_eq!(harness.app.side_bar_location, SideBarLocation::Right);
    let sb = harness.app.last_layout.side_bar_rect.expect("sb right");
    assert!(sb.x > harness.app.last_layout.editor_content_rect.x);

    // 2. Panel Alignment = Justify
    select_action(&mut harness, CustomizeLayoutAction::PanelAlignJustify);
    assert_eq!(harness.app.panel_alignment, PanelAlignment::Justify);
    let panel = harness.app.last_layout.panel_rect.expect("panel rect");
    let sb_after = harness.app.last_layout.side_bar_rect.expect("sb rect");
    assert!(
        panel.w > harness.app.last_layout.editor_content_rect.w + sb_after.w * 0.5,
        "Justify panel must span full width under sidebar & editor: panel={panel:?} sb={sb_after:?}"
    );

    // 3. Window Layout Density = Compact
    select_action(&mut harness, CustomizeLayoutAction::DensityCompact);
    assert_eq!(harness.app.shell_metrics().mode, ShellMode::ModernCompact);
    assert_eq!(harness.app.last_layout.gap, 0.0);

    // Wait for off-thread SettingsIoWorker lossless CST writes and verify comment preserved.
    let saved = wait_for_settings_substr(&mut harness, &settings_path, "\"window.density.layout\": \"compact\"");
    assert!(saved.contains("// Preserve this user comment verbatim"), "comment lost:\n{saved}");
    assert!(saved.contains("\"editor.fontSize\": 14"), "unrelated key lost:\n{saved}");
    assert!(saved.contains("\"workbench.sideBar.location\": \"right\""), "missing sideBar.location:\n{saved}");
    assert!(saved.contains("\"workbench.panel.alignment\": \"justify\""), "missing panel.alignment:\n{saved}");

    // Escape closes Customize Layout QuickInput.
    harness.shortcut(Shortcut::new(cpui::Key::Escape));
    harness.frame();
    assert!(!harness.app.quick_input_open);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn outline_view_renders_active_buffer_symbols_in_secondary_side_bar() {
    let (setup, kinds) = make_setup(1440, 900);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.app.move_view_to_slot(ViewContainerId::Outline, ViewSlot::SecondarySideBar);
    let out = harness.frame();
    assert!(!out.repaint);
    // Verify active buffer has real Outline symbols (either live tree-sitter or seeded symbols)
    // and Secondary Side Bar renders with non-trivial area.
    let aux = harness.app.last_layout.secondary_side_bar_rect.expect("aux rect");
    assert!(aux.w >= 170.0 && aux.h > 200.0);
    let has_symbols = harness
        .app
        .active_buffer_symbols_for_test();
    assert!(has_symbols, "expected active buffer to expose Outline symbols");
}

#[test]
fn auxiliary_bar_sash_drag_and_double_click_reset() {
    let (setup, kinds) = make_setup(1440, 900);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.app.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
    harness.frame();
    assert_eq!(harness.app.auxiliary_bar_width, DEFAULT_AUXILIARY_BAR_WIDTH);

    // Right-docked Auxiliary Bar: dragging LEFT widens it.
    let slot = harness.app.last_layout.auxiliary_sash.expect("aux sash");
    let seam_x = slot.x + slot.gap * 0.5;
    let seam_y = slot.y + slot.length * 0.5;
    harness.drag_at((seam_x, seam_y), (seam_x - 65.0, seam_y));
    harness.frame();
    assert!(
        harness.app.auxiliary_bar_width > DEFAULT_AUXILIARY_BAR_WIDTH + 35.0,
        "expected drag left to widen right-docked aux bar, got {}",
        harness.app.auxiliary_bar_width
    );

    // Double-click resets back to canonical default width.
    let moved = harness.app.last_layout.auxiliary_sash.expect("moved sash");
    let mx = moved.x + moved.gap * 0.5;
    harness.click_at((mx, seam_y));
    harness.click_at((mx, seam_y));
    harness.frame();
    assert_eq!(harness.app.auxiliary_bar_width, DEFAULT_AUXILIARY_BAR_WIDTH);
}
