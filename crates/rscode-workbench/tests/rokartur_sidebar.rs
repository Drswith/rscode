//! Headless ports of the pinned Explorer, Timeline and Search behavior cases.
//! Each test has a private workspace, session, settings and local history.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/sidebar_timeline.rs"]
mod timeline;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    DiffSource, EditorTab, ExplorerPaneId, SplitAxis, WorkbenchApp,
    focus_zone::{FocusZone, current_focus_zone, set_focus_zone},
    vsc_ui::floating_menu::active_menu_rect,
};
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path, process::Command, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut, wait_for};

fn tree() -> Fixture {
    let tmp = fixture();
    let dir = tmp.0.join("repo");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), "alpha beta\nAlpha\n").unwrap();
    fs::write(dir.join("sub/b.txt"), "alphabet alpha\n").unwrap();
    tmp
}

fn app(tmp: &Fixture, platform: Platform) -> WorkbenchApp {
    let mut a = WorkbenchApp::with_options(
        vec![tmp.0.join("repo")],
        platform,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    a
}

fn open(tmp: &Fixture) -> Desktop {
    let mut h = desktop(app(tmp, Platform::MacOs));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 2)
    });
    h
}

fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn row(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(h, side(h), name))
}
fn visible(h: &Desktop, area: Rect, name: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|e| e.name() == Some(name) && area.contains(e.center().0, e.center().1))
}
fn click(h: &mut Desktop, name: &str) {
    h.click_at(row(h, name));
    h.settle();
}
fn press(h: &mut Desktop, key: Key) {
    h.key(key);
    h.settle();
}
fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.settle();
}
fn tab(h: &Desktop) -> Option<&EditorTab> {
    h.app.editor_groups.active_group()?.active_tab_ref()
}
fn focused(h: &Desktop) -> Option<&Path> {
    let id = h.app.explorer_panes.ux.focused_node_id?;
    h.app
        .workspace_index
        .as_ref()?
        .compact_tree_rows()
        .iter()
        .find(|r| r.node_id == id)
        .map(|r| r.rel_path.as_path())
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_middle_button_pins_and_retains_focus() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.middle_click_at(row(&h, "a.txt"));
    h.settle();
    assert!(
        tab(&h).is_some_and(|t| t.rel_path == Path::new("a.txt") && !t.is_preview),
        "[RK-702] middle click did not pin a.txt in Explorer"
    );
    assert_eq!(focused(&h), Some(Path::new("a.txt")));
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_repeated_create_uses_selected_folder() {
    let tmp = tree();
    let mut h = open(&tmp);
    click(&mut h, "sub");
    assert_eq!(focused(&h), Some(Path::new("sub")));
    run(&mut h, "explorer.newFile");
    run(&mut h, "explorer.newFile");
    let base = h.app.explorer_inline.as_ref().map(|e| e.base_dir.as_path());
    assert!(
        base == Some(Path::new("sub")),
        "[RK-703] repeated New File expected sub, got {base:?}"
    );
    press(&mut h, Key::Escape);
    assert!(h.app.explorer_inline.is_none());
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_single_click_obeys_double_click_settings() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.app.apply_settings_jsonc(Some(r#"{"workbench.list.openMode":"doubleClick","workbench.tree.expandMode":"doubleClick","workbench.list.multiSelectModifier":"alt"}"#),None).unwrap();
    h.settle();
    click(&mut h, "a.txt");
    assert!(
        !tab(&h).is_some_and(|t| t.rel_path == Path::new("a.txt")),
        "[RK-704] single click opened a.txt with doubleClick configured"
    );
    click(&mut h, "sub");
    assert!(!visible(&h, side(&h), "b.txt"));
    h.double_click(Role::Label, "sub");
    h.settle();
    assert!(visible(&h, side(&h), "b.txt"));
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_arrows_follow_tree_topology() {
    let tmp = tree();
    let mut h = open(&tmp);
    set_focus_zone(FocusZone::Explorer);
    for (key, expected, expanded) in [
        (Key::Down, "sub", false),
        (Key::Right, "sub", true),
        (Key::Right, "sub/b.txt", true),
        (Key::Left, "sub", true),
        (Key::Left, "sub", false),
        (Key::Space, "sub", true),
    ] {
        press(&mut h, key);
        let got = focused(&h);
        assert!(
            got == Some(Path::new(expected)) && visible(&h, side(&h), "b.txt") == expanded,
            "[RK-705] {key:?} expected {expected} expanded={expanded}, focused={got:?}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_open_with_names_resource_in_picker() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.secondary_click_at(row(&h, "a.txt"));
    h.settle();
    let menu = active_menu_rect().unwrap();
    h.click_at(center(label(&h, menu, "Open With...")));
    h.settle();
    assert!(h.app.quick_input_open);
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("Text Editor"))
    );
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("Select editor for 'a.txt'")),
        "[RK-718] Open With picker missing resource-specific placeholder for a.txt"
    );
    press(&mut h, Key::Enter);
    wait_for(&mut h, |a| {
        a.editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.rel_path == Path::new("a.txt"))
    });
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "alpha beta\nAlpha\n"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_indent_uses_clamped_pixel_setting() {
    let tmp = tree();
    let mut h = open(&tmp);
    click(&mut h, "sub");
    let mut widths = Vec::new();
    for value in ["null", r#""12""#, "12", "100", "-3"] {
        h.app
            .apply_settings_jsonc(
                Some(&format!(r#"{{"workbench.tree.indent":{value}}}"#)),
                None,
            )
            .unwrap();
        h.settle();
        let depth = label(&h, side(&h), "b.txt").x - label(&h, side(&h), "a.txt").x;
        widths.push(depth);
    }
    assert!(
        widths == [8., 8., 12., 40., 0.],
        "[RK-707] tree indentation expected 8,8,12,40,0, got {widths:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_collapse_folders_hides_descendants() {
    let tmp = tree();
    let mut h = open(&tmp);
    click(&mut h, "sub");
    assert!(visible(&h, side(&h), "b.txt"));
    run(&mut h, "workbench.files.action.collapseExplorerFolders");
    assert!(
        !visible(&h, side(&h), "b.txt"),
        "[RK-710] Collapse Folders left b.txt visible"
    );
    assert!(visible(&h, side(&h), "sub") && visible(&h, side(&h), "a.txt"));
}

fn query(h: &mut Desktop, text: &str) {
    h.type_text(text);
    assert_eq!(h.app.search_view.query, text);
    wait_for(h, |a| !a.search_view.is_searching());
}
fn search(tmp: &Fixture, text: &str) -> Desktop {
    let mut h = open(tmp);
    shortcut(&mut h, "cmd-shift-f");
    query(&mut h, text);
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn search_only_open_editors_in_other_group() {
    let tmp = tree();
    let mut h = open(&tmp);
    let first = h.app.editor_groups.active_group_id;
    let other = h.app.editor_groups.split_active(SplitAxis::Horizontal);
    assert!(h.app.open_file(Path::new("a.txt"), false));
    assert!(h.app.editor_groups.focus_group(first));
    h.settle();
    assert_eq!(
        h.app
            .editor_groups
            .root
            .find_group(other)
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        Path::new("a.txt")
    );
    assert!(!tab(&h).is_some_and(|t| t.rel_path == Path::new("a.txt")));
    shortcut(&mut h, "cmd-shift-f");
    h.app.search_view.filters_expanded = true;
    h.settle();
    click(&mut h, &icon("book"));
    assert!(h.app.search_view.only_open_editors);
    h.click_at(center(h.app.search_view.query_rect.unwrap()));
    query(&mut h, "alpha");
    let found = &h.app.search_view.results;
    let counts = (found.total_files(), found.total_matches());
    assert!(
        counts == (1, 2),
        "[RK-711] onlyOpenEditors expected (1, 2), got {counts:?}"
    );
    assert_eq!(found.groups()[0].rel_path, Path::new("a.txt"));
}

#[test]
#[ignore = "explicit difference suite"]
fn search_typing_rejects_invalid_regex() {
    let tmp = tree();
    let mut h = open(&tmp);
    shortcut(&mut h, "cmd-shift-f");
    h.type_text("beta");
    h.advance(Duration::from_millis(300));
    wait_for(&mut h, |a| !a.search_view.is_searching());
    assert_eq!(h.app.search_view.results.total_matches(), 1);
    assert_eq!(
        h.app.search_view.results.groups()[0].rel_path,
        Path::new("a.txt")
    );
    shortcut(&mut h, "alt-cmd-r");
    h.type_text("(");
    h.advance(Duration::from_millis(300));
    wait_for(&mut h, |a| !a.search_view.is_searching());
    let view = &h.app.search_view;
    assert_eq!(view.query, "beta(");
    assert!(
        view.error
            .as_deref()
            .is_some_and(|s| s.starts_with("Invalid regular expression: /beta(/")),
        "[RK-712] beta( missing regex validation prefix, regex enabled={}",
        view.is_regex
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn search_ctrl_enter_opens_side_group() {
    let tmp = tree();
    let mut h = search(&tmp, "beta");
    let first = h.app.editor_groups.active_group_id;
    assert_eq!(h.app.search_view.results.total_matches(), 1);
    run(&mut h, "search.action.focusSearchList");
    press(&mut h, Key::Down);
    shortcut(&mut h, "ctrl-enter");
    let count = h.app.editor_groups.leaf_count();
    assert!(
        count == 2 && h.app.editor_groups.active_group_id != first,
        "[RK-713] Ctrl+Enter expected second active group, group count={count}"
    );
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("a.txt"));
    assert_eq!(current_focus_zone(), FocusZone::Editor);
    assert_eq!(support::selection(&h), (6, 10));
}

#[test]
#[ignore = "explicit difference suite"]
fn search_keyboard_replace_preview_leaves_disk_unchanged() {
    let tmp = tree();
    let mut h = search(&tmp, "alpha");
    let rect = h.app.search_view.query_rect.unwrap();
    h.click_at((rect.x - 9., center(rect).1));
    h.settle();
    h.click_at(center(h.app.search_view.replace_rect.unwrap()));
    h.type_text("omega");
    h.settle();
    assert_eq!(h.app.search_view.replace_text, "omega");
    assert_eq!(h.app.search_view.results.total_matches(), 4);
    run(&mut h, "search.action.focusSearchList");
    press(&mut h, Key::Down);
    press(&mut h, Key::Enter);
    assert_eq!(
        fs::read_to_string(tmp.0.join("repo/a.txt")).unwrap(),
        "alpha beta\nAlpha\n"
    );
    assert!(
        h.app.active_diff_tab().is_some(),
        "[RK-714] Enter on alpha with replacement omega did not show a diff"
    );
    assert_eq!(tab(&h).unwrap().title, "a.txt ↔ a.txt (Replace Preview)");
}

#[test]
#[ignore = "explicit difference suite"]
fn search_query_ctrl_delete_and_backspace_cut_words() {
    let tmp = tree();
    let mut h = desktop(app(&tmp, Platform::WindowsLinux));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 2)
    });
    shortcut(&mut h, "ctrl-shift-f");
    query(&mut h, "one two three");
    for key in [
        "ctrl-left",
        "ctrl-shift-left",
        "ctrl-home",
        "ctrl-right",
        "ctrl-delete",
    ] {
        shortcut(&mut h, key);
    }
    let value = &h.app.search_view.query;
    assert!(
        value == "one three",
        "[RK-716] Ctrl+Delete expected one three, got {value:?}"
    );
    shortcut(&mut h, "ctrl-end");
    shortcut(&mut h, "ctrl-backspace");
    assert_eq!(h.app.search_view.query, "one ");
}

#[test]
#[ignore = "explicit difference suite"]
fn search_seed_nearest_word_depends_on_editor_focus() {
    let tmp = tree();
    let mut h = open(&tmp);
    let file = Path::new("a.txt");
    assert!(h.app.open_file(file, true));
    h.settle();
    shortcut(&mut h, "cmd-shift-f");
    assert_eq!(h.app.search_view.query, "");
    h.app
        .apply_settings_jsonc(Some(r#"{"search.seedWithNearestWord":true}"#), None)
        .unwrap();
    shortcut(&mut h, "cmd-shift-f");
    assert_eq!(h.app.search_view.query, "");
    assert!(h.app.open_file(file, true));
    h.settle();
    set_focus_zone(FocusZone::Editor);
    assert_eq!(support::selection(&h), (0, 0));
    shortcut(&mut h, "cmd-shift-f");
    let query = &h.app.search_view.query;
    assert!(
        query == "alpha",
        "[RK-717] nearest word expected alpha, got {query:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn search_middle_click_collapses_and_pins_match() {
    let tmp = tree();
    let mut h = search(&tmp, "beta");
    let at = row(&h, "a.txt");
    h.middle_click_at(at);
    h.settle();
    assert!(
        h.app.search_view.results.groups()[0].collapsed,
        "[RK-721] middle click did not collapse the search file"
    );
    h.middle_click_at(at);
    h.settle();
    let mut results = side(&h);
    let top = label(&h, results, "a.txt").bottom();
    results.h = results.bottom() - top;
    results.y = top;
    h.middle_click_at(center(label(&h, results, "beta")));
    h.settle();
    assert!(tab(&h).is_some_and(|t| t.rel_path == Path::new("a.txt") && !t.is_preview));
    assert_eq!(current_focus_zone(), FocusZone::Search);
}

#[test]
#[ignore = "explicit difference suite"]
fn search_history_keys_walk_prior_queries() {
    let tmp = tree();
    let mut h = search(&tmp, "alpha");
    h.advance(Duration::from_secs(3));
    shortcut(&mut h, "cmd-a");
    query(&mut h, "beta");
    h.advance(Duration::from_secs(3));
    for (key, expected) in [
        (Key::Up, "alpha"),
        (Key::Up, "alpha"),
        (Key::Down, "beta"),
        (Key::Down, ""),
    ] {
        press(&mut h, key);
        let got = &h.app.search_view.query;
        assert!(
            got == expected,
            "[RK-722] history {key:?} expected {expected:?}, got {got:?}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn search_open_results_serializes_relative_path() {
    let tmp = tree();
    let mut h = search(&tmp, "alphabet");
    h.app
        .apply_settings_jsonc(
            Some(r#"{"search.searchEditor.defaultNumberOfContextLines":0}"#),
            None,
        )
        .unwrap();
    assert_eq!(h.app.search_view.results.total_matches(), 1);
    run(&mut h, "search.action.openInEditor");
    assert!(
        tab(&h).is_some_and(|t| t.title == "Search: alphabet"),
        "[RK-723] Open Results in Editor did not open Search: alphabet"
    );
    let text = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .rope()
        .to_string();
    assert_eq!(
        text,
        format!(
            "1 result - 1 file\n\n{}:\n  1: alphabet alpha\n",
            Path::new("sub").join("b.txt").display()
        )
    );
    assert!(!tab(&h).unwrap().is_dirty);
}

#[test]
#[ignore = "explicit difference suite"]
fn search_new_editor_from_command_palette() {
    let tmp = tree();
    let mut h = open(&tmp);
    shortcut(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    h.type_text("New Search Editor");
    h.settle();
    press(&mut h, Key::Enter);
    assert!(
        tab(&h).is_some_and(|t| t.title == "Search"),
        "[RK-724] palette New Search Editor did not open Search"
    );
}

fn select_file(h: &mut Desktop) {
    h.secondary_click_at(row(h, "a.txt"));
    h.settle();
    press(h, Key::Escape);
    assert_eq!(focused(h), Some(Path::new("a.txt")));
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_custom_dialog_warns_on_permanent_delete() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.app
        .apply_settings_jsonc(Some(r#"{"window.dialogStyle":"custom"}"#), None)
        .unwrap();
    select_file(&mut h);
    run(&mut h, "deleteFile");
    let msg = "Are you sure you want to permanently delete 'a.txt'?";
    assert!(
        h.all(Role::Label).iter().any(|e| e.name() == Some(msg)),
        "[RK-726] deleteFile missing custom permanent delete warning for a.txt"
    );
    assert!(tmp.0.join("repo/a.txt").exists());
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_alt_enter_invokes_permanent_delete() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.secondary_click_at(row(&h, "a.txt"));
    h.settle();
    assert!(active_menu_rect().is_some());
    press(&mut h, Key::End);
    shortcut(&mut h, "shift-enter");
    assert!(
        active_menu_rect().is_some(),
        "[RK-727] Shift+Enter dismissed the macOS Explorer menu"
    );
    shortcut(&mut h, "alt-enter");
    assert!(
        !tmp.0.join("repo/a.txt").exists(),
        "[RK-727] Alt+Enter did not delete the focused file"
    );
}

fn drag_row(h: &mut Desktop, source: &str, to: (f32, f32)) {
    let from = row(h, source);
    h.press_at(from);
    h.move_to((from.0, from.1 - 10.));
    h.move_to(to);
    h.release_at(to);
    h.settle();
}

fn roots(h: &Desktop) -> Vec<&str> {
    h.app
        .multi_root()
        .roots()
        .iter()
        .map(|r| r.display_name.as_str())
        .collect()
}

fn root_reorder(tmp: &Fixture) -> Desktop {
    let mut h = open(tmp);
    for name in ["one", "two", "three"] {
        fs::create_dir(tmp.0.join(name)).unwrap();
    }
    let ws = tmp.0.join("w.code-workspace");
    fs::write(
        &ws,
        r#"{"folders":[{"path":"one"},{"path":"two"},{"path":"three","name":"Third"}]}"#,
    )
    .unwrap();
    h.app.open_workspace_file(&ws).unwrap();
    h.settle();
    assert_eq!(roots(&h), ["one", "two", "Third"]);
    h
}

#[test]
fn explorer_drag_to_upper_half_inserts_before_target() {
    let tmp = tree();
    let mut h = root_reorder(&tmp);
    let (x, y) = row(&h, "two");
    drag_row(&mut h, "Third", (x, y - 6.));
    assert_eq!(roots(&h), ["one", "Third", "two"]);
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_root_drag_orders_by_drop_position() {
    let tmp = tree();
    let mut h = root_reorder(&tmp);
    let (x, y) = row(&h, "two");
    drag_row(&mut h, "Third", (x, y - 6.));
    assert!(
        roots(&h) == ["one", "Third", "two"],
        "[RK-728] dragging Third above two yielded {:?}",
        roots(&h)
    );
    drag_row(&mut h, "Third", (x, y + 120.));
    assert!(
        roots(&h) == ["one", "two", "Third"],
        "[RK-728] dropping Third below the rows yielded {:?}",
        roots(&h)
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_dirty_in_other_group_warns_before_delete() {
    let tmp = tree();
    let mut h = open(&tmp);
    h.app
        .apply_settings_jsonc(Some(r#"{"window.dialogStyle":"custom"}"#), None)
        .unwrap();
    let first = h.app.editor_groups.active_group_id;
    let other = h.app.editor_groups.split_active(SplitAxis::Horizontal);
    assert!(h.app.open_file(Path::new("a.txt"), true));
    h.settle();
    h.type_text("x");
    h.settle();
    assert!(tab(&h).unwrap().is_dirty);
    assert!(h.app.editor_groups.focus_group(first));
    h.settle();
    select_file(&mut h);
    assert!(
        h.app
            .editor_groups
            .root
            .find_group(other)
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .is_dirty
    );
    run(&mut h, "deleteFile");
    let msg = "You are deleting a.txt with unsaved changes. Do you want to continue?";
    assert!(
        h.all(Role::Label).iter().any(|e| e.name() == Some(msg)),
        "[RK-729] deleteFile did not warn of unsaved changes in another group"
    );
    assert!(tmp.0.join("repo/a.txt").exists());
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_page_down_targets_last_whole_row() {
    let tmp = tree();
    for n in 0..150 {
        fs::write(tmp.0.join(format!("repo/f{n:03}.txt")), "").unwrap();
    }
    let mut h = desktop(app(&tmp, Platform::MacOs));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 152)
    });
    let pane = &h.app.explorer_panes;
    let idx = pane
        .visible_ordinal(ExplorerPaneId::Folders, true, true)
        .unwrap();
    let rows = (pane.stack.body_rects[idx].h / 22.).floor() as usize;
    assert!((1..151).contains(&rows));
    set_focus_zone(FocusZone::Explorer);
    press(&mut h, Key::PageDown);
    let got = h.app.explorer_panes.ux.focused_row_idx;
    assert!(
        got == Some(rows - 1),
        "[RK-730] PageDown did not focus the last full Explorer row, index={got:?}"
    );
    press(&mut h, Key::PageDown);
    assert!(h.app.explorer_panes.ux.focused_row_idx.unwrap() > rows);
    assert!(h.app.explorer_panes.ux.scroll_y > 0.);
    press(&mut h, Key::End);
    assert_eq!(h.app.explorer_panes.ux.focused_row_idx, Some(151));
    press(&mut h, Key::Home);
    assert_eq!(h.app.explorer_panes.ux.scroll_y, 0.);
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_first_layout_reveals_nested_file() {
    let tmp = tree();
    for n in 0..150 {
        fs::write(tmp.0.join(format!("repo/sub/f{n:03}.txt")), "").unwrap();
    }
    let mut a = app(&tmp, Platform::MacOs);
    let file = Path::new("sub/f100.txt");
    assert!(a.open_file(file, true));
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 152)
    });
    assert_eq!(tab(&h).unwrap().rel_path, file);
    let pane = &h.app.explorer_panes;
    let idx = pane
        .visible_ordinal(ExplorerPaneId::Folders, true, true)
        .unwrap();
    let area = pane.stack.body_rects[idx];
    let expected_center = area.y + 22. + (area.h - 22.) / 2.;
    let centered = h.all(Role::Label).iter().any(|e| {
        e.name() == Some("f100.txt")
            && area.contains(e.center().0, e.center().1)
            && e.center().1 == expected_center
    });
    assert!(
        centered,
        "[RK-731] f100.txt not centered below the sticky folder after first layout"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_reveal_modified_diff_side() {
    let tmp = tree();
    let mut h = open(&tmp);
    let file = Path::new("sub/b.txt");
    let original = fs::read(tmp.0.join("repo/a.txt")).unwrap();
    h.app
        .open_timeline_diff_tab(file, "abc", "before", &original)
        .unwrap();
    h.settle();
    assert_eq!(h.app.active_diff_tab().unwrap().rel_path, file);
    run(&mut h, "workbench.files.action.showActiveFileInExplorer");
    assert!(
        focused(&h) == Some(file),
        "[RK-732] Show Active File did not focus the diff modified side sub/b.txt"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn search_missing_saved_query_opens_error_editor() {
    let tmp = tree();
    let mut h = open(&tmp);
    let file = Path::new("saved.code-search");
    assert!(!tmp.0.join("repo").join(file).exists());
    h.app.open_file(file, true);
    h.settle();
    assert!(
        tab(&h).is_some_and(|t| t.rel_path == file),
        "[RK-733] missing saved.code-search did not open a placeholder tab"
    );
    assert_eq!(current_focus_zone(), FocusZone::Editor);
}

#[test]
fn search_changed_file_reappears_after_extending_query() {
    let tmp = tree();
    let changed = tmp.0.join("repo/sub/b.txt");
    fs::write(&changed, "no match\n").unwrap();
    let mut h = search(&tmp, "alph");
    assert_eq!(h.app.search_view.results.total_files(), 1);
    fs::write(changed, "alpha\nx alpha\n").unwrap();
    h.type_text("a");
    assert_eq!(h.app.search_view.query, "alpha");
    wait_for(&mut h, |a| !a.search_view.is_searching());
    let groups = h.app.search_view.results.groups();
    assert_eq!(groups.len(), 2);
    for path in ["a.txt", "sub/b.txt"] {
        let group = groups
            .iter()
            .find(|g| g.rel_path == Path::new(path))
            .unwrap();
        assert_eq!(group.matches.len(), 2);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn search_copy_path_preserves_home_boundary() {
    // As upstream, isolate HOME in a subprocess instead of mutating the runner.
    let name = "search_copy_path_preserves_home_boundary";
    if std::env::var_os("RSCODE_SIDEBAR_HOME_CHILD").is_none() {
        let tmp = fixture();
        for dir in ["home-other", "home"] {
            let root = tmp.0.join(dir);
            fs::create_dir(&root).unwrap();
            fs::write(root.join("a.txt"), "alpha").unwrap();
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--ignored", "--nocapture"])
            .env("RSCODE_SIDEBAR_HOME_CHILD", &tmp.0)
            .env("HOME", tmp.0.join("home"))
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&child.stderr);
        if stderr.contains("expected child path ~/a.txt") {
            panic!("[RK-735] Copy Path did not abbreviate the HOME child to ~/a.txt");
        }
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{stderr}"
        );
        return;
    }
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    let parent = std::path::PathBuf::from(std::env::var_os("RSCODE_SIDEBAR_HOME_CHILD").unwrap());
    assert_eq!(home, parent.join("home"));
    assert_eq!(parent.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        parent
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("rscode-rokartur-")
    );
    for dir in ["home-other", "home"] {
        let root = parent.join(dir);
        let file = root.join("a.txt");
        let mut a = WorkbenchApp::with_options(
            vec![root],
            Platform::MacOs,
            Some(parent.join("settings.json")),
            Some(parent.join("session.jsonc")),
            false,
        );
        a.timeline_state
            .local_history_mut()
            .set_history_root(parent.join("History"));
        let mut h = desktop(a);
        wait_for(&mut h, |a| {
            a.workspace_index
                .as_ref()
                .is_some_and(|i| i.file_count() == 1)
        });
        shortcut(&mut h, "cmd-shift-f");
        query(&mut h, "alpha");
        h.secondary_click_at(row(&h, "a.txt"));
        h.settle();
        let item = label(&h, active_menu_rect().unwrap(), "Copy Path");
        let path = h.click_at(center(item)).clipboard.unwrap();
        if dir == "home" && !cfg!(windows) {
            assert_eq!(path, "~/a.txt", "expected child path ~/a.txt");
        } else {
            assert_eq!(Path::new(&path), file);
        }
    }
}
