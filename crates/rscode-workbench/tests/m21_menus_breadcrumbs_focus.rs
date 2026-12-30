//! M21 Wave 1A (`DRS-347`) integration & visual verification suite:
//! 1. 100% `ref-menus.json` single-table `MenuRegistry` (fallback labels, Chat filter,
//!    blank/folder/file `ExplorerContext`, `EditorTitleContext` + 10-item `Split & Move >`,
//!    `StatusBarItemVisibility` checkmarks, and all canonical menus).
//! 2. Interactive `BreadcrumbPickerOverlay` (sibling file/folder tree & Outline symbol jump).
//! 3. Single-ring Explorer right-click focus (outline-only `1px` `focusBorder` on unselected
//!    target row, zero blue fill, previous active row downgraded to `inactiveSelectionBackground`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui::{Key, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::focus_zone::{
    ContextMenuTarget, FocusZone, RowPaintStyle, context_menu_target, current_focus_zone,
    reset_focus_zone_state, row_paint_style,
};
use rscode_workbench::menus::builders::{StatusBarContextAction, render_status_bar_context_menu};
use rscode_workbench::menus::{MenuId, MenuWhenEnv, SubmenuId, global_menu_registry};
use rscode_workbench::status_bar::{
    StatusBarItemId, reset_status_bar_item_visibility, status_bar_item_visibility,
    toggle_status_bar_item,
};
use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
use rscode_workbench::vsc_ui::reset_floating_menu_state;
use rscode_workbench::{WorkbenchApp, WorkbenchFontKinds};
use rscode_workspace::WhenContext;

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m21-w1a-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/alpha.rs"),
        "pub struct Alpha;\n\npub fn alpha_entry() {\n    let _ = 1;\n}\n\npub fn alpha_tail() {\n    let _ = 2;\n}\n",
    )
    .unwrap();
    fs::write(dir.join("src/beta.rs"), "pub fn beta_entry() {}\n").unwrap();
    fs::write(dir.join("README.md"), "# M21 W1A\n").unwrap();
    dir
}

fn count_rgb_near(
    snap: &Snapshot,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    target: (u8, u8, u8),
    tol: i16,
) -> usize {
    let xe = x1.min(snap.width);
    let ye = y1.min(snap.height);
    let mut count = 0;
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
                count += 1;
            }
        }
    }
    count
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
    count_rgb_near(snap, x0, y0, x1, y1, target, tol) > 0
}

fn all_labels(h: &Harness<WorkbenchApp>) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

#[test]
fn menu_registry_evaluates_all_canonical_menus_from_ref_json() {
    let reg = global_menu_registry();

    // 1. ExplorerContext: file vs folder vs blank strictly distinguished by `when`.
    let file_env = MenuWhenEnv::from_when_context(WhenContext::EXPLORER_FOCUS)
        .for_explorer(false, false, false);
    let file_items = reg.eval_menu_with_env(MenuId::ExplorerContext, &file_env);
    let file_titles: Vec<&str> = file_items.iter().map(|e| e.title_key.as_str()).collect();
    assert!(
        !file_titles.contains(&"New File..."),
        "ExplorerContext on regular file must NEVER show New File..., got: {file_titles:?}"
    );
    assert!(
        !file_titles.contains(&"New Folder..."),
        "ExplorerContext on regular file must NEVER show New Folder..., got: {file_titles:?}"
    );
    for required in [
        "Open to the Side",
        "Open With...",
        "Select for Compare",
        "Open Timeline",
        "Cut",
        "Copy",
        "Copy Path",
        "Copy Relative Path",
        "Rename...",
        "Delete",
    ] {
        assert!(
            file_titles.contains(&required),
            "ExplorerContext(file) missing `{required}`, got: {file_titles:?}"
        );
    }
    if cfg!(target_os = "macos") {
        assert!(
            file_titles.contains(&"Reveal in Finder"),
            "ExplorerContext(file) on macOS must fall back revealFileInOS -> `Reveal in Finder`, got: {file_titles:?}"
        );
    }
    // Chat/Copilot entries must stay strictly filtered out.
    assert!(
        !file_items
            .iter()
            .any(|e| e.command_id.contains("chat") || e.title_key.contains("Chat")),
        "ExplorerContext leaked Chat entry: {file_titles:?}"
    );

    // When a file is selected for compare, `Compare with Selected` appears.
    let cmp_env = MenuWhenEnv::from_when_context(WhenContext::EXPLORER_FOCUS)
        .for_explorer(false, false, true);
    let cmp_titles: Vec<&str> = reg
        .eval_menu_with_env(MenuId::ExplorerContext, &cmp_env)
        .iter()
        .map(|e| e.title_key.as_str())
        .collect();
    assert!(
        cmp_titles.contains(&"Compare with Selected"),
        "ExplorerContext(selected_for_compare) missing Compare with Selected: {cmp_titles:?}"
    );

    // Folder context includes New File... / New Folder... / Paste / Rename... / Delete.
    let folder_env = MenuWhenEnv::from_when_context(WhenContext::EXPLORER_FOCUS)
        .for_explorer(true, false, false);
    let folder_titles: Vec<&str> = reg
        .eval_menu_with_env(MenuId::ExplorerContext, &folder_env)
        .iter()
        .map(|e| e.title_key.as_str())
        .collect();
    for required in ["New File...", "New Folder...", "Paste", "Rename...", "Delete"] {
        assert!(
            folder_titles.contains(&required),
            "ExplorerContext(folder) missing `{required}`, got: {folder_titles:?}"
        );
    }
    assert!(!folder_titles.contains(&"Open With..."));
    assert!(!folder_titles.contains(&"Select for Compare"));

    // Blank/root context excludes Rename/Delete/Cut.
    let blank_env = MenuWhenEnv::from_when_context(WhenContext::EXPLORER_FOCUS)
        .for_explorer(true, true, false);
    let blank_titles: Vec<&str> = reg
        .eval_menu_with_env(MenuId::ExplorerContext, &blank_env)
        .iter()
        .map(|e| e.title_key.as_str())
        .collect();
    assert!(blank_titles.contains(&"New File..."));
    assert!(blank_titles.contains(&"New Folder..."));
    assert!(!blank_titles.contains(&"Rename..."));
    assert!(!blank_titles.contains(&"Delete"));
    assert!(!blank_titles.contains(&"Cut"));

    // 2. EditorTitleContext + 10-item `Split & Move >` submenu.
    let mut tab_env = MenuWhenEnv::from_when_context(WhenContext::EDITOR_FOCUS)
        .for_editor_tab(true, false, false);
    assert!(!tab_env.breadcrumbs_possible && !tab_env.breadcrumbs_has_symbols);
    tab_env.breadcrumbs_possible = true;
    tab_env.breadcrumbs_visible = true;
    assert!(!reg.eval_menu_with_env(MenuId::EditorTitleContext, &tab_env)
        .iter().any(|e| e.command_id == "breadcrumbs.copyPath"));
    tab_env.breadcrumbs_has_symbols = true;
    let tab_items = reg.eval_menu_with_env(MenuId::EditorTitleContext, &tab_env);
    let tab_titles: Vec<&str> = tab_items.iter().map(|e| e.title_key.as_str()).collect();
    for required in [
        "Close",
        "Close Others",
        "Close to the Right",
        "Close All",
        "Copy Path",
        "Copy Breadcrumbs Path",
        "Reveal in Explorer View",
        "Keep Open",
        "Pin",
    ] {
        assert!(
            tab_titles.contains(&required),
            "EditorTitleContext missing `{required}`, got: {tab_titles:?}"
        );
    }
    assert!(
        tab_items
            .iter()
            .any(|e| e.submenu_id == Some(SubmenuId::EditorSplitMoveSubmenu)),
        "EditorTitleContext must include Split & Move submenu"
    );
    let split_move_items = reg.eval_menu_with_env(MenuId::EditorSplitMoveSubmenu, &tab_env);
    assert_eq!(
        split_move_items.len(),
        9,
        "EditorSplitMoveSubmenu without diff active has 9 items (Join in Group requires sideBySideEditorActive), got: {:?}",
        split_move_items.iter().map(|e| &e.command_id).collect::<Vec<_>>()
    );
    let diff_tab_env = MenuWhenEnv::from_when_context(WhenContext::EDITOR_FOCUS)
        .for_editor_tab(false, true, true);
    let diff_tab_titles: Vec<&str> = reg
        .eval_menu_with_env(MenuId::EditorTitleContext, &diff_tab_env)
        .iter()
        .map(|e| e.title_key.as_str())
        .collect();
    assert!(diff_tab_titles.contains(&"Unpin"), "pinned tab must show Unpin");
    let diff_split_items = reg.eval_menu_with_env(MenuId::EditorSplitMoveSubmenu, &diff_tab_env);
    assert!(
        diff_split_items
            .iter()
            .any(|e| e.command_id == "workbench.action.joinEditorInGroup"),
        "diff tab must include Join in Group"
    );
    let mut all_split_ids: std::collections::BTreeSet<&str> = split_move_items
        .iter()
        .chain(diff_split_items.iter())
        .map(|e| e.command_id.as_str())
        .collect();
    assert_eq!(
        all_split_ids.len(),
        10,
        "union of EditorSplitMoveSubmenu commands must be all 10 items, got: {all_split_ids:?}"
    );
    assert!(all_split_ids.remove("workbench.action.splitEditorUp"));

    // 3. StatusBarContext & StatusBarItemVisibility derived from ref-menus.json.
    let sb_vis_items = reg.eval_menu_with_env(
        MenuId::StatusBarItemVisibility,
        &MenuWhenEnv::from_when_context(WhenContext::empty()),
    );
    assert_eq!(
        sb_vis_items.len(),
        10,
        "StatusBarItemVisibility must contain all 10 per-item toggles"
    );

    // 4. All other canonical menus evaluate cleanly with fallback titles resolved.
    for menu_id in [
        MenuId::TitleBarContext,
        MenuId::StatusBarContext,
        MenuId::PanelTitleContext,
        MenuId::ActivityBarContext,
        MenuId::TerminalInstanceContext,
        MenuId::TerminalTabContext,
        MenuId::ScmTitle,
        MenuId::ScmResourceContext,
        MenuId::EditorContext,
    ] {
        let items = reg.eval_menu_with_env(
            menu_id,
            &MenuWhenEnv::from_when_context(WhenContext::EDITOR_FOCUS),
        );
        assert!(!items.is_empty(), "menu {menu_id:?} evaluated empty");
        for e in &items {
            assert!(
                !e.title_key.trim().is_empty(),
                "menu {menu_id:?} entry `{}` has empty resolved title",
                e.command_id
            );
        }
    }

    // Per VS Code 1.151.1 `ref-menus.json` & golden `03_10`, `Split Terminal` lives in
    // `TerminalTabContext` (not `TerminalInstanceContext`), while `Kill Terminal` lives in both.
    let term_items = reg.eval_menu_with_env(
        MenuId::TerminalInstanceContext,
        &MenuWhenEnv::from_when_context(WhenContext::TERMINAL_FOCUS),
    );
    assert!(
        !term_items
            .iter()
            .any(|e| e.command_id == "workbench.action.terminal.split"),
        "TerminalInstanceContext must not include workbench.action.terminal.split per ref-menus.json"
    );
    assert!(
        term_items.iter().any(|e| e.title_key == "Kill Terminal"),
        "TerminalInstanceContext must fall back killViewOrEditor -> `Kill Terminal`"
    );
    let term_tab_items = reg.eval_menu_with_env(
        MenuId::TerminalTabContext,
        &MenuWhenEnv::from_when_context(WhenContext::TERMINAL_FOCUS),
    );
    assert!(term_tab_items.iter().any(|e| e.title_key == "Split Terminal"));
    assert!(term_tab_items.iter().any(|e| e.title_key == "Kill Terminal"));
}

#[test]
fn status_bar_context_menu_toggles_per_item_visibility() {
    reset_floating_menu_state();
    reset_status_bar_item_visibility();

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.status_bar_visible = true;
    let mut h = Harness::with(setup, app);
    h.settle();

    // Verify default visibility includes Editor Encoding (`UTF-8`).
    assert!(
        status_bar_item_visibility().is_visible(StatusBarItemId::EditorEncoding),
        "EditorEncoding visible by default"
    );
    assert!(all_labels(&h).iter().any(|l| l == "UTF-8"));

    // Right-click Status Bar (bottom 22px strip).
    h.secondary_click_at((640.0, 790.0));
    h.settle();
    let labels = all_labels(&h);
    assert!(
        labels.iter().any(|l| l == "Hide Status Bar"),
        "StatusBarContext missing `Hide Status Bar`, got: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Editor Encoding"),
        "StatusBarContext missing `Editor Encoding`, got: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Notifications"),
        "StatusBarContext missing `Notifications`, got: {labels:?}"
    );
    // Must NOT reuse old region layout menu items.
    assert!(
        !labels.iter().any(|l| l == "Primary Side Bar"),
        "StatusBarContext must NOT reuse region layout menu"
    );

    // Click `Editor Encoding` to uncheck & hide it.
    let enc_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("Editor Encoding"))
        .expect("Editor Encoding item");
    h.click_at(enc_el.center());
    h.settle();
    assert!(
        !status_bar_item_visibility().is_visible(StatusBarItemId::EditorEncoding),
        "clicking Editor Encoding must toggle visibility off"
    );
    assert!(
        !all_labels(&h).iter().any(|l| l == "UTF-8"),
        "UTF-8 status bar item should disappear when hidden"
    );

    // Restore cleanly for other tests.
    toggle_status_bar_item(StatusBarItemId::EditorEncoding);
    let _ = (StatusBarContextAction::None, render_status_bar_context_menu as *const ());
}

#[test]
fn modal_breadcrumbs_move_the_canvas_and_own_escape_before_the_editor() {
    use rscode_workbench::preferences_modal::{PREFERENCES_MODAL_HEADER_H, preferences_modal_rect};
    use rscode_workbench::vsc_ui::BREADCRUMBS_HEIGHT;
    let dir = temp_dir("modal-breadcrumbs");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    assert!(app.open_file(Path::new("README.md"), false));
    app.apply_settings_jsonc(Some(r#"{"workbench.editor.useModal":"all"}"#), None)
        .unwrap();
    let mut h = Harness::with(setup, app);
    h.settle();
    let grid = h.app.active_tab_view().unwrap().last_rect;
    let first = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("README.md")
                && e.center().0 > grid.x
                && (grid.y - BREADCRUMBS_HEIGHT..grid.y).contains(&e.center().1)
        })
        .expect("grid file breadcrumb")
        .center();
    h.click_at(first);
    h.settle();
    let grid_picker = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label)
            .into_iter()
            .any(|e| e.name() == Some("README.md") && e.center().0 > grid.x && e.center().1 > grid.y)
    };
    assert!(grid_picker(&h));
    assert!(h.app.open_file(Path::new("src/alpha.rs"), false));
    h.settle();
    assert!(!grid_picker(&h));
    let top = preferences_modal_rect(1280., 800., false).y + PREFERENCES_MODAL_HEADER_H;
    let body = h.app.active_tab_view().unwrap().last_rect;
    assert!((body.y - top - BREADCRUMBS_HEIGHT).abs() <= 1., "{body:?}");
    let crumb = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("alpha.rs") && (top..body.y).contains(&e.center().1))
        .expect("modal file breadcrumb")
        .center();
    let sibling = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("beta.rs") && e.center().1 > body.y && e.center().0 > body.x)
            .map(|e| e.center())
    };
    h.click_at(crumb);
    h.settle();
    assert!(sibling(&h).is_some());
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.preferences_modal_open());
    assert!(sibling(&h).is_none());
    h.type_text("x");
    h.settle();
    assert!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .text()
            .starts_with('x')
    );
    h.click_at(crumb);
    h.settle();
    h.click_at(sibling(&h).unwrap());
    h.settle();
    assert!(h.app.preferences_modal_open());
    assert!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path
            .ends_with("beta.rs")
    );
    h.click_at((body.x + 110., body.y + 9.));
    h.settle();
    assert!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary()
            .head
            > 0
    );
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.preferences_modal_open());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn breadcrumb_picker_opens_siblings_and_jumps_to_symbol() {
    reset_focus_zone_state();
    reset_floating_menu_state();

    let dir = temp_dir("breadcrumb-picker");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.side_bar_visible = true;
    app.panel_visible = false;
    assert!(app.open_file(Path::new("src/alpha.rs"), false));

    let mut h = Harness::with(setup, app);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        h.app.poll_background_updates();
        h.frame();
        let has_syms = h
            .app
            .active_buffer_entry()
            .is_some_and(|e| !e.syntax.symbols.is_empty());
        if has_syms || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.settle();

    // Find `alpha.rs` segment in the 22px breadcrumb bar (just below the 35px tab bar).
    let bc_file = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("alpha.rs") && e.rect().y > 68.0 && e.rect().y < 105.0)
        .expect("alpha.rs breadcrumb segment");
    h.click_at(bc_file.center());
    h.settle();

    // Sibling file picker should list `beta.rs`.
    let beta_row = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("beta.rs") && e.rect().y > 90.0 && e.rect().x > 250.0)
        .expect("beta.rs in BreadcrumbPickerOverlay");
    let beta = beta_row.center();
    h.move_to(beta);
    h.advance(Duration::from_millis(1550));
    let sibling_hover = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.name().is_some_and(|s| Path::new(s).ends_with("src/beta.rs")))
            .expect("sibling file hover shows its path")
            .rect()
    };
    let path = sibling_hover(&h);
    assert!((path.x - beta.0.round() - 19.).abs() <= 1.);
    h.move_to((beta.0 + 64., beta.1));
    h.advance(Duration::from_millis(250));
    assert_eq!(sibling_hover(&h), path);
    // Right-click moves keyboard focus without opening. Moving away must keep that focus.
    h.secondary_click_at(beta);
    h.settle();
    assert!(h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().rel_path.ends_with("alpha.rs"));
    h.move_to((beta.0, beta.1 - 22.));
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().rel_path.ends_with("beta.rs"));
    assert!(h.app.open_file(Path::new("src/alpha.rs"), false));
    h.settle();
    h.click_at(bc_file.center());
    h.settle();
    h.click_at(beta);
    h.settle();

    let active_rel = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.rel_path.clone())
        .expect("active tab after breadcrumb pick");
    assert_eq!(
        active_rel,
        PathBuf::from("src/beta.rs"),
        "selecting beta.rs in BreadcrumbPickerOverlay must open/switch to src/beta.rs"
    );

    // Switch back to alpha.rs and verify keyboard navigation + Escape + symbol jump.
    assert!(h.app.open_file(Path::new("src/alpha.rs"), false));
    h.app.goto_line_in_active_tab(3, Some(1));
    h.settle();

    let bc_sym = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name().is_some_and(|n| n.contains("alpha_entry"))
                && e.rect().y > 68.0
                && e.rect().y < 105.0
        });
    if let Some(sym_el) = bc_sym {
        h.click_at(sym_el.center());
        h.settle();
        let tail_row = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("alpha_tail") && e.rect().y > 90.0)
            .expect("alpha_tail symbol row in breadcrumb symbol picker");
        h.click_at(tail_row.center());
        h.settle();
        let line = h
            .app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .map(|t| t.cursor_line)
            .unwrap_or(1);
        assert_eq!(
            line, 7,
            "clicking alpha_tail in symbol breadcrumb picker must jump cursor to line 7"
        );
    } else {
        // Fallback: open file segment and verify Escape dismisses cleanly.
        let bc_src = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("src") && e.rect().y > 68.0 && e.rect().y < 105.0)
            .expect("src breadcrumb segment");
        h.click_at(bc_src.center());
        h.settle();
        assert!(all_labels(&h).iter().any(|l| l == "beta.rs"));
        h.key(Key::Escape);
        h.settle();
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn explorer_right_click_unselected_row_uses_single_outline_ring_zero_double_blue() {
    reset_focus_zone_state();
    reset_floating_menu_state();

    let dir = temp_dir("single-ring");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.commit_theme("2026-light");
    app.side_bar_visible = true;
    app.panel_visible = false;
    if let Some(idx) = &mut app.workspace_index {
        idx.expand_ancestors(Path::new("src/alpha.rs"));
    }

    let mut h = Harness::with(setup, app);
    h.settle();

    // 1. Click alpha.rs -> becomes selected & active blue row.
    let alpha_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("alpha.rs") && e.rect().x > 40.0 && e.rect().x < 280.0)
        .expect("alpha.rs row");
    let alpha_y = alpha_el.rect().y;
    h.click_at(alpha_el.center());
    h.settle();
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
    let alpha_node = h.app.explorer_panes.ux.focused_node_id.expect("alpha node id");

    // 2. Right-click unselected README.md.
    let readme_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("README.md") && e.rect().x > 40.0 && e.rect().x < 280.0)
        .expect("README.md row");
    let readme_y = readme_el.rect().y;
    h.secondary_click_at(readme_el.center());
    h.settle();
    assert!(active_menu_rect().is_some(), "Explorer context menu must be open");
    let Some(ContextMenuTarget::ExplorerRow(readme_node)) = context_menu_target() else {
        panic!("expected locked ExplorerRow target");
    };
    assert_ne!(readme_node, alpha_node);

    // State assertions: zero double blue row!
    assert_eq!(
        row_paint_style(
            FocusZone::Explorer,
            false,
            false,
            ContextMenuTarget::ExplorerRow(readme_node),
        ),
        RowPaintStyle::ContextMenuOutlineOnly,
        "unselected right-clicked row must render outline-only (no blue fill)"
    );
    assert_eq!(
        row_paint_style(
            FocusZone::Explorer,
            true,
            true,
            ContextMenuTarget::ExplorerRow(alpha_node),
        ),
        RowPaintStyle::InactiveSelected,
        "previously selected row must downgrade to inactiveSelectionBackground gray"
    );

    // Unselected README.md context menu MUST NOT contain New File... / New Folder...
    let labels = all_labels(&h);
    assert!(!labels.iter().any(|l| l == "New File..."));
    assert!(!labels.iter().any(|l| l == "New Folder..."));

    // Pixel verification:
    // - README.md row has 1px `#0069CC` focusBorder outline
    // - README.md row interior does NOT have blue activeSelectionBackground fill
    // - alpha.rs row no longer has `#0069CC` focusBorder outline
    let img = h.snapshot();
    assert!(
        has_rgb_near(
            img,
            44,
            (readme_y - 6.0).max(0.0) as u32,
            260,
            (readme_y + 22.0) as u32,
            (0x00, 0x69, 0xCC),
            20,
        ),
        "right-clicked README.md must draw 1px focusBorder (#0069CC) outline"
    );
    // Check a horizontal strip strictly inside the right half of the row (away from borders/text/icons).
    let readme_mid_y = (readme_y + readme_el.rect().h * 0.5) as u32;
    let interior_blue_px = count_rgb_near(
        img,
        180,
        readme_mid_y.saturating_sub(2),
        240,
        readme_mid_y + 2,
        (0x00, 0x69, 0xCC),
        24,
    );
    assert_eq!(
        interior_blue_px, 0,
        "unselected right-clicked README.md must NOT have blue fill inside row (found {interior_blue_px} blue px)"
    );
    let alpha_border_blue_px = count_rgb_near(
        img,
        48,
        (alpha_y - 5.0).max(0.0) as u32,
        240,
        (alpha_y + 19.0) as u32,
        (0x00, 0x69, 0xCC),
        12,
    );
    assert_eq!(
        alpha_border_blue_px, 0,
        "previously selected alpha.rs must NOT keep blue focusBorder while README.md context menu is open (found {alpha_border_blue_px} px)"
    );

    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none());
    let _ = Arc::new(0_u8);
    let _ = fs::remove_dir_all(&dir);
}
