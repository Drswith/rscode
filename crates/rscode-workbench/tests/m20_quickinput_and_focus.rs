//! Headless integration tests for `DRS-343` (`M20 [V3.1]` Wave 2):
//! 1. `QuickInput` `>View:` bold match-character highlights (`list.highlightForeground` /
//!    `list.focusHighlightForeground`) + trailing `codicon-gear` action opening
//!    `KeybindingsEditor` filtered to that command ID.
//! 2. Global `FocusZone` 3-state list focus/blur (`activeSelectionBackground` + `1px` `focusBorder`
//!    vs `inactiveSelectionBackground` with no `focusBorder`) and right-click `ContextMenuTarget`
//!    `1px` `focusBorder` lock while the context menu stays open.
//! 3. Explorer workspace root header hover revealing 4 action buttons (`new-file`, `new-folder`,
//!    `refresh`, `collapse-all`) and hiding them when the pointer leaves Explorer.

use std::fs;
use std::path::PathBuf;

use cpui::{Key, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_workbench::focus_zone::{
    ContextMenuTarget, FocusZone, RowVisualState, clear_context_menu_target, context_menu_target,
    current_focus_zone, list_focus_colors_for_theme, lock_context_menu_target,
    reset_focus_zone_state, row_visual_state, set_focus_zone,
};
use rscode_workbench::quick_input::{QuickInputAction, QuickInputMode, compute_match_mask};
use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
use rscode_workbench::vsc_ui::reset_floating_menu_state;
use rscode_workbench::{InlineEditKind, TabKind, WorkbenchApp, WorkbenchFontKinds};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m20-drs343-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir src");
    fs::write(dir.join("src/app.ts"), "export const x = 1;\n").expect("write app.ts");
    fs::write(dir.join("README.md"), "# Test Workspace\n").expect("write README.md");
    dir
}

fn has_rgb_near(
    snap: &Snapshot,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    target: (u8, u8, u8),
    tol: i16,
) -> bool {
    let xe = x1.min(snap.width);
    let ye = y1.min(snap.height);
    for y in y0.min(ye)..ye {
        for x in x0.min(xe)..xe {
            let argb = snap.pixels[(y * snap.width + x) as usize];
            let r = ((argb >> 16) & 0xFF) as i16;
            let g = ((argb >> 8) & 0xFF) as i16;
            let b = (argb & 0xFF) as i16;
            if (r - target.0 as i16).abs() <= tol
                && (g - target.1 as i16).abs() <= tol
                && (b - target.2 as i16).abs() <= tol
            {
                return true;
            }
        }
    }
    false
}

fn count_diff_pixels(
    a: &[u32],
    b: &[u32],
    width: u32,
    height: u32,
    (x0, y0, x1, y1): (u32, u32, u32, u32),
) -> usize {
    let xe = x1.min(width);
    let ye = y1.min(height);
    let mut diffs = 0usize;
    for y in y0.min(ye)..ye {
        for x in x0.min(xe)..xe {
            let i = (y * width + x) as usize;
            let pa = a[i];
            let pb = b[i];
            let dr = (((pa >> 16) & 0xFF) as i16 - ((pb >> 16) & 0xFF) as i16).abs();
            let dg = (((pa >> 8) & 0xFF) as i16 - ((pb >> 8) & 0xFF) as i16).abs();
            let db = ((pa & 0xFF) as i16 - (pb & 0xFF) as i16).abs();
            if dr > 8 || dg > 8 || db > 8 {
                diffs += 1;
            }
        }
    }
    diffs
}

fn codicon_char(name: &str) -> char {
    rscode_workbench::vsc_ui::codicon_glyph(name).unwrap_or(match name {
        "gear" => char::from_u32(0xeaf8).expect("gear"),
        "new-file" => char::from_u32(60031).expect("new-file"),
        "new-folder" => char::from_u32(60032).expect("new-folder"),
        "refresh" => char::from_u32(60215).expect("refresh"),
        "collapse-all" => char::from_u32(60101).expect("collapse-all"),
        _ => panic!("unknown codicon {name}"),
    })
}

#[test]
fn quick_input_view_prefix_highlights_and_gear_opens_keybindings_editor() {
    reset_focus_zone_state();
    reset_floating_menu_state();

    // Unit check: exact VS Code 1.151.1 match mask behavior for ">View: Close All".
    let m_exact = compute_match_mask("View: Close All Editor Groups", "View: Close All");
    for i in 0.."View: Close All".len() {
        assert!(m_exact.is_set(i));
    }
    let split_label = "View: Close Editor in All Groups";
    let m_split = compute_match_mask(split_label, "View: Close All");
    for i in 0.."View: Close".len() {
        assert!(m_split.is_set(i));
    }
    let all_idx = split_label.find("All").expect("All");
    assert!(m_split.is_set(all_idx) && m_split.is_set(all_idx + 1) && m_split.is_set(all_idx + 2));

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.open_quick_input(QuickInputMode::Commands, ">View:".to_owned());

    let mut h = Harness::with(setup, app);
    h.settle();

    let items = h.app.quick_input_items();
    assert!(!items.is_empty(), "expected >View: commands");
    let first_cmd_id = match &items[0].action {
        QuickInputAction::RunCommand(cmd) => *cmd,
        other => panic!("expected RunCommand, got {other:?}"),
    };

    // Unfocused row must paint `list.highlightForeground` (#48A0C7 in 2026 Dark) pixels.
    let qi_rect = h.app.quick_input_rect().expect("quick input rect");
    let img = h.snapshot();
    let list_colors = list_focus_colors_for_theme(h.app.active_theme());
    assert!(
        has_rgb_near(
            img,
            qi_rect.x as u32,
            (qi_rect.y + 44.0) as u32,
            (qi_rect.x + qi_rect.w) as u32,
            (qi_rect.y + qi_rect.h) as u32,
            (0x48, 0xA0, 0xC7),
            24,
        ),
        "expected non-focused matched chars in 2026 Dark `list.highlightForeground` (#48A0C7), got {:?}",
        list_colors.highlight_fg
    );

    // Focused row must render trailing `codicon-gear` icon.
    let gear_glyph = codicon_char("gear").to_string();
    let gear_el = h
        .all(Role::Label)
        .into_iter()
        .find(|el| {
            el.name() == Some(gear_glyph.as_str())
                && el.rect().x > qi_rect.x + qi_rect.w * 0.65
                && el.rect().y > qi_rect.y + 30.0
                && el.rect().y < qi_rect.y + 80.0
        })
        .expect("focused QuickInput row should render trailing codicon-gear");

    // Clicking the gear opens KeybindingsEditor filtered to that command ID instead of executing it.
    h.click_at(gear_el.center());
    h.settle();
    assert!(!h.app.quick_input_open, "QuickInput should close on gear click");
    // Default in VS Code 1.151.1: clicking gear opens the floating Keyboard Shortcuts modal.
    assert!(h.app.keybindings_editor.modal_open, "Keyboard Shortcuts modal should open on gear click");
    assert_eq!(h.app.keybindings_editor.query, first_cmd_id.0);
    assert_eq!(current_focus_zone(), FocusZone::Keybindings);
    // Docking transitions it into a standard TabKind::KeybindingsEditor tab.
    h.app.dock_keybindings_editor_to_tab();
    let active_tab = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .expect("active tab");
    assert_eq!(active_tab.kind, TabKind::KeybindingsEditor);

    // Also verify Light 2026 Modern highlight token (#0069CC).
    h.app.commit_theme("2026-light");
    h.app.open_quick_input(QuickInputMode::Commands, ">View:".to_owned());
    h.settle();
    let qi_light = h.app.quick_input_rect().expect("quick input light rect");
    let img_light = h.snapshot();
    assert!(
        has_rgb_near(
            img_light,
            qi_light.x as u32,
            (qi_light.y + 44.0) as u32,
            (qi_light.x + qi_light.w) as u32,
            (qi_light.y + qi_light.h) as u32,
            (0x00, 0x69, 0xCC),
            24,
        ),
        "expected non-focused matched chars in 2026 Light `list.highlightForeground` (#0069CC)"
    );
}

#[test]
fn explorer_focus_blur_and_context_menu_target_lock() {
    reset_focus_zone_state();
    reset_floating_menu_state();

    let dir = temp_dir("focus-blur");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.commit_theme("2026-light");
    app.side_bar_visible = true;
    app.panel_visible = false;
    if let Some(idx) = &mut app.workspace_index {
        idx.expand_ancestors(std::path::Path::new("src/app.ts"));
    }

    let mut h = Harness::with(setup, app);
    h.settle();

    let app_ts_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("app.ts") && e.rect().x > 40.0 && e.rect().x < 280.0)
        .expect("app.ts row in Explorer");
    let app_row_y = app_ts_el.rect().y;

    // 1. Click Explorer row -> FocusZone::Explorer + 1px focusBorder (#0069CC in 2026 Light).
    h.click_at(app_ts_el.center());
    h.settle();
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
    let focused_node = h.app.explorer_panes.ux.focused_node_id.expect("focused node id");
    assert_eq!(
        row_visual_state(
            FocusZone::Explorer,
            true,
            true,
            ContextMenuTarget::ExplorerRow(focused_node),
        ),
        RowVisualState::ActiveFocused
    );
    let img_active = h.snapshot();
    assert!(
        has_rgb_near(
            img_active,
            44,
            (app_row_y - 8.0).max(0.0) as u32,
            260,
            (app_row_y + 24.0) as u32,
            (0x00, 0x69, 0xCC),
            20,
        ),
        "expected 1px `focusBorder` (#0069CC) outline on focused Explorer row"
    );

    // 2. Click Editor canvas -> FocusZone::Editor, Explorer row downgrades to inactiveSelectionBackground with NO focusBorder.
    let rects = h.app.last_layout;
    let editor_pt = (
        rects.editor_content_rect.x + 120.0,
        rects.editor_content_rect.y + 120.0,
    );
    h.click_at(editor_pt);
    h.settle();
    assert_eq!(current_focus_zone(), FocusZone::Editor);
    assert_eq!(
        row_visual_state(
            FocusZone::Explorer,
            true,
            true,
            ContextMenuTarget::ExplorerRow(focused_node),
        ),
        RowVisualState::InactiveBlurred
    );
    let img_blurred = h.snapshot();
    assert!(
        !has_rgb_near(
            img_blurred,
            48,
            (app_row_y - 6.0).max(0.0) as u32,
            245,
            (app_row_y + 20.0) as u32,
            (0x00, 0x69, 0xCC),
            12,
        ),
        "blurred Explorer row must NOT retain 1px focusBorder outline"
    );

    // 3. Right-click README.md row -> locks ContextMenuTarget + 1px focusBorder while menu is open.
    let readme_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("README.md") && e.rect().x > 40.0 && e.rect().x < 280.0)
        .expect("README.md row in Explorer");
    let readme_y = readme_el.rect().y;
    h.secondary_click_at(readme_el.center());
    h.settle();
    assert!(active_menu_rect().is_some(), "context menu should be open");
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
    assert!(matches!(
        context_menu_target(),
        Some(ContextMenuTarget::ExplorerRow(_))
    ));
    let img_ctx = h.snapshot();
    assert!(
        has_rgb_near(
            img_ctx,
            44,
            (readme_y - 8.0).max(0.0) as u32,
            260,
            (readme_y + 24.0) as u32,
            (0x00, 0x69, 0xCC),
            20,
        ),
        "right-clicked Explorer row must lock 1px focusBorder while context menu stays open"
    );

    // Closing context menu with Escape clears ContextMenuTarget lock.
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none(), "context menu should close on Escape");
    assert_eq!(context_menu_target(), None);

    // Verify 3-state lock helper on SCM & Keybindings targets too.
    set_focus_zone(FocusZone::Editor);
    assert_eq!(
        row_visual_state(FocusZone::Scm, true, true, ContextMenuTarget::ScmRow(42)),
        RowVisualState::InactiveBlurred
    );
    lock_context_menu_target(FocusZone::Scm, ContextMenuTarget::ScmRow(42));
    assert_eq!(
        row_visual_state(FocusZone::Scm, false, false, ContextMenuTarget::ScmRow(42)),
        RowVisualState::ActiveFocused
    );
    clear_context_menu_target();
    set_focus_zone(FocusZone::Keybindings);
    assert_eq!(
        row_visual_state(
            FocusZone::Keybindings,
            true,
            true,
            ContextMenuTarget::KeybindingsRow(3)
        ),
        RowVisualState::ActiveFocused
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn explorer_workspace_actions_keep_their_commands_when_hidden_and_restored() {
    reset_focus_zone_state();
    reset_floating_menu_state();
    let dir = temp_dir("header-context");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    let mut h = Harness::with(setup, app);
    h.settle();
    let header = h.app.explorer_panes.stack.header_rects[0];
    let title = (header.x + 40., header.y + header.h * 0.5);
    let icon = |h: &Harness<WorkbenchApp>, name| {
        let glyph = h.app.icon_theme().codicon_char(name).unwrap().to_string();
        h.all(Role::Label).into_iter()
            .find(|e| e.name() == Some(glyph.as_str()) && header.contains(e.center().0, e.center().1))
            .map(|e| e.center())
    };
    let open = |h: &mut Harness<WorkbenchApp>, name| {
        h.move_to(title);
        h.settle();
        h.secondary_click_at(icon(h, name).expect("workspace button"));
        h.settle();
    };
    for (name, label) in [
        ("new-file", "New File..."),
        ("new-folder", "New Folder..."),
        ("refresh", "Refresh Explorer"),
        ("collapse-all", "Collapse Folders in Explorer"),
    ] {
        open(&mut h, name);
        assert!(h.find(Role::Label, &format!("Hide '{label}'")).is_some(), "{name}");
        h.key(Key::Escape);
        h.settle();
    }
    open(&mut h, "new-file");
    h.click(Role::Label, "Hide 'New File...'");
    h.settle();
    h.move_to(title);
    h.settle();
    assert!(icon(&h, "new-file").is_none());
    h.click_at(icon(&h, "ellipsis").expect("hidden actions"));
    h.settle();
    let create = h.find(Role::Label, "New File...").unwrap().center();
    h.move_to(create);
    h.settle();
    h.click_at(create);
    h.settle();
    assert_eq!(h.app.explorer_inline.as_ref().map(|e| e.kind), Some(InlineEditKind::NewFile));
    h.key(Key::Escape);
    h.settle();

    open(&mut h, "ellipsis");
    h.click(Role::Label, "Reset Menu");
    h.settle();
    h.move_to(title);
    h.settle();
    assert!(icon(&h, "new-file").is_some());
    assert!(icon(&h, "ellipsis").is_none());
    h.secondary_click_at(title);
    h.settle();
    assert!(h.find(Role::Label, "Hide 'Folders'").is_some());
    assert!(h.find(Role::Label, "Configure Keybinding").is_none());
    h.key(Key::Escape);
    h.settle();

    open(&mut h, "refresh");
    h.click(Role::Label, "Configure Keybinding");
    h.settle();
    assert_eq!(h.app.keybindings_editor.query, "workbench.files.action.refreshFilesExplorer");
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explorer_workspace_header_hover_reveals_and_hides_four_actions() {
    reset_focus_zone_state();
    reset_floating_menu_state();

    let dir = temp_dir("header-hover");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.side_bar_visible = true;
    app.panel_visible = false;
    if let Some(idx) = &mut app.workspace_index {
        idx.expand_ancestors(std::path::Path::new("src/app.ts"));
    }

    let mut h = Harness::with(setup, app);
    h.settle();

    // Pointer parked outside Explorer (Status Bar center).
    h.move_to((640.0, 786.0));
    h.settle();
    let hdr_rect = h.app.explorer_panes.stack.header_rects[0];
    assert!(hdr_rect.w > 100.0 && hdr_rect.h >= 20.0, "Folders pane header rect missing");
    let img_idle_pixels = h.snapshot().pixels.clone();
    let img_idle_w = h.snapshot().width;
    let img_idle_h = h.snapshot().height;

    let has_new_file = |h: &Harness<WorkbenchApp>| {
        let g = codicon_char("new-file").to_string();
        h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some(g.as_str())
                && e.rect().y >= hdr_rect.y - 2.0
                && e.rect().y <= hdr_rect.y + hdr_rect.h + 2.0
        })
    };
    let has_collapse = |h: &Harness<WorkbenchApp>| {
        let g = codicon_char("collapse-all").to_string();
        h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some(g.as_str())
                && e.rect().y >= hdr_rect.y - 2.0
                && e.rect().y <= hdr_rect.y + hdr_rect.h + 2.0
        })
    };
    assert!(!has_new_file(&h), "new-file button must be hidden when unhovered");
    assert!(!has_collapse(&h), "collapse-all button must be hidden when unhovered");

    // Move pointer onto Explorer workspace root header -> reveals all 4 buttons.
    h.move_to((hdr_rect.x + 60.0, hdr_rect.y + hdr_rect.h * 0.5));
    h.settle();
    assert!(has_new_file(&h), "new-file button must appear on header hover");
    assert!(has_collapse(&h), "collapse-all button must appear on header hover");
    let img_hover = h.snapshot();
    let right_diffs = count_diff_pixels(
        &img_idle_pixels,
        &img_hover.pixels,
        img_idle_w,
        img_idle_h,
        (
            (hdr_rect.x + hdr_rect.w * 0.4) as u32,
            hdr_rect.y as u32,
            (hdr_rect.x + hdr_rect.w) as u32,
            (hdr_rect.y + hdr_rect.h) as u32,
        ),
    );
    assert!(
        right_diffs > 20,
        "hovering Explorer header must paint the 4 action icons (diff_pixels={right_diffs})"
    );

    // Clicking `collapse-all` collapses `src/` without collapsing the Folders pane itself.
    let collapse_glyph = codicon_char("collapse-all").to_string();
    let collapse_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some(collapse_glyph.as_str())
                && e.rect().y >= hdr_rect.y - 2.0
                && e.rect().y <= hdr_rect.y + hdr_rect.h + 2.0
        })
        .expect("collapse-all button");
    h.click_at(collapse_el.center());
    h.settle();
    assert!(
        h.app
            .explorer_panes
            .is_expanded(rscode_workbench::ExplorerPaneId::Folders),
        "clicking header toolbar icon must NOT collapse the Folders pane"
    );
    assert!(
        h.app
            .workspace_index
            .as_ref()
            .expect("index")
            .expanded_paths()
            .is_empty(),
        "collapse-all must collapse expanded folders"
    );

    // Clicking `new-file` opens inline create input at workspace root.
    let new_file_glyph = codicon_char("new-file").to_string();
    let new_file_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some(new_file_glyph.as_str())
                && e.rect().y >= hdr_rect.y - 2.0
                && e.rect().y <= hdr_rect.y + hdr_rect.h + 2.0
        })
        .expect("new-file button");
    h.click_at(new_file_el.center());
    h.settle();
    assert_eq!(
        h.app.explorer_inline.as_ref().map(|e| e.kind),
        Some(InlineEditKind::NewFile)
    );

    // Leaving Explorer hides the 4 action buttons again.
    h.move_to((640.0, 400.0));
    h.settle();
    assert!(!has_new_file(&h), "new-file button must hide after pointer leaves Explorer");
    assert!(!has_collapse(&h), "collapse-all button must hide after pointer leaves Explorer");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn goto_line_only_commits_a_valid_editor_target() {
    let (setup, kinds) = make_setup(1024, 768);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    while app.active_buffer_entry().is_some() {
        app.editor_groups.close_active_tab_or_group();
    }
    let mut h = Harness::with(setup, app);
    let prompt = |app: &WorkbenchApp| app.quick_input_items().remove(0).label;
    h.app.open_quick_input(QuickInputMode::GotoLine, ":2".into());
    h.settle();
    assert_eq!(prompt(&h.app), "Open a text editor first to go to a line or an offset.");
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();

    h.app.open_memory_buffer("go.txt".into(), "a\n\t文x\n😀z", false);
    h.app.goto_line_in_active_tab(3, Some(2));
    h.app.open_quick_input(QuickInputMode::GotoLine, ":".into());
    h.settle();
    for input in ["", "bad"] {
        h.type_text(input);
        h.settle();
        assert_eq!(prompt(&h.app), "Type a line number to go to (from 1 to 3).");
        h.key(Key::Enter);
        h.settle();
        assert!(h.app.quick_input_open);
        assert!(h.app.quick_input_peek.is_none());
        assert_eq!(h.app.active_buffer_entry().unwrap().buffer.selections().primary().head, 7);
    }
    h.key(Key::Escape);
    h.settle();
    h.app.open_quick_input(QuickInputMode::GotoLine, ":2:".into());
    h.settle();
    assert!(prompt(&h.app).ends_with("(from 1 to 8)."));
    h.type_text("7");
    h.settle();
    assert_eq!(prompt(&h.app), "Press 'Enter' to go to line 2 at column 7.");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.selections().primary().head, 4);
    h.app.open_quick_input(QuickInputMode::GotoLine, "::9".into());
    h.settle();
    assert_eq!(prompt(&h.app), "Press 'Enter' to go to line 3 at column 3.");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.selections().primary().head, 7);
}

#[test]
fn goto_line_centers_the_wrapped_row_without_consuming_the_origin() {
    let (setup, kinds) = make_setup(1024, 768);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{"editor.wordWrap":"wordWrapColumn","editor.wordWrapColumn":20}"#), None,
    ).unwrap();
    app.open_memory_buffer("wrap.txt".into(), &format!("{}\nnext", "x".repeat(2000)), false);
    let mut h = Harness::with(setup, app);
    h.settle();
    let origin = h.app.active_tab_view().unwrap().scroll_y;
    h.app.open_quick_input(QuickInputMode::GotoLine, ":2".into());
    h.settle();
    let view = h.app.active_tab_view().unwrap();
    assert!(view.scroll_y > view.last_rect.h);
    let preview = view.scroll_y;
    h.key(Key::Escape);
    h.settle();
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, origin);
    h.app.open_quick_input(QuickInputMode::GotoLine, ":2".into());
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, preview);
}
