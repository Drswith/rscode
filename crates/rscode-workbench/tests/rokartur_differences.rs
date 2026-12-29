//! Upstream differences and regression tests. behavior.py --run checks each
//! ignored test against its expected panic message and observed value.
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/tab_bar_diff.rs"]
mod tab_bar_diff;
#[path = "rokartur/tab_fixture.rs"]
mod tab_fixture;
#[path = "rokartur/terminal_fixture.rs"]
mod terminal_fixture;
#[path = "rokartur/terminal_tabs_diff.rs"]
mod terminal_tabs_diff;
#[path = "rokartur/theming_diff.rs"]
mod theming_diff;
use cpui::Key;
use rscode_workbench::vsc_ui::{active_tooltip_id, floating_menu::active_menu_rect};
use rscode_workspace::Platform;
use std::time::Duration;
use support::{center, classic, icon, label, sample, search, selection, shortcut, two_lines};

#[test]
#[ignore = "explicit difference suite"]
fn clicking_the_open_menubar_title_closes_it() {
    let mut h = classic();
    let titles = h.app.menubar_state.last_top_rects;
    h.click_at(center(titles[0]));
    h.settle();
    h.move_to(center(titles[3]));
    h.settle();
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(3));
    h.click_at(center(titles[3]));
    h.settle();
    let actual = h.app.menubar_state.open_menu_idx;
    assert!(
        actual.is_none(),
        "[RK-001] menu still open after second click: {actual:?}"
    );
}

fn hover_after_menu(right_click_target: bool) {
    let mut h = sample();
    let title = h.app.last_layout.title_bar_rect.unwrap();
    let panel = center(label(&h, title, &icon("layout-panel-off")));
    let click = if right_click_target {
        panel
    } else {
        (title.x + 120., center(title).1)
    };
    h.move_to(click);
    h.advance(Duration::from_millis(500));
    h.secondary_click_at(click);
    h.settle();
    assert!(active_menu_rect().is_some());
    h.move_to(panel);
    h.advance(Duration::from_millis(1500));
    assert!(active_tooltip_id().is_none());
    h.key(Key::Escape);
    h.frame();
    h.frame();
    assert!(active_menu_rect().is_none());
    h.advance(Duration::from_millis(1499));
    assert!(active_tooltip_id().is_none());
    h.advance(Duration::from_millis(1));
    h.frame();
    assert!(active_tooltip_id().is_some(), "missing tooltip after Escape");
}

#[test]
fn a_target_under_a_closing_context_menu_gets_its_hover() {
    hover_after_menu(false);
}

#[test]
fn a_right_clicked_target_gets_its_hover_after_the_menu_closes() {
    hover_after_menu(true);
}

#[test]
#[ignore = "explicit difference suite"]
fn opening_a_result_selects_the_match_in_the_editor() {
    let (_ws, mut h) = search("beta");
    support::open_beta(&mut h);
    let selection = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .primary();
    let bounds = (selection.start(), selection.end());
    assert!(
        bounds == (6, 10),
        "[RK-004] expected selection (6, 10), got {bounds:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_quick_input_stays_open_while_the_window_is_inactive() {
    let mut h = sample();
    shortcut(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    for focused in [false, true] {
        h.ctx.set_window_focused(focused);
        h.frame();
        assert!(
            h.app.quick_input_open,
            "[RK-005] picker closed with focused={focused}"
        );
    }
    h.type_text("a");
    h.settle();
    assert_eq!(h.app.quick_input_query, ">a");
    h.click_at((500., 700.));
    h.settle();
    assert!(!h.app.quick_input_open);
}

#[test]
#[ignore = "explicit difference suite"]
fn search_finds_the_text_of_an_unsaved_editor_instead_of_the_file() {
    let (ws, mut h) = support::workspace();
    let file = std::path::Path::new("sub/b.txt");
    assert!(h.app.open_file(file, false));
    h.settle();
    h.type_text("gamma ");
    h.settle();
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    assert!(buffer.is_dirty());
    assert!(buffer.rope().to_string().contains("gamma "));
    assert_eq!(
        std::fs::read_to_string(ws.0.join(file)).unwrap(),
        "alphabet alpha\n"
    );
    shortcut(&mut h, "cmd-shift-f");
    h.type_text("gamma");
    assert_eq!(h.app.search_view.query, "gamma");
    support::wait_for(&mut h, |app| !app.search_view.is_searching());
    let matches = &h.app.search_view.results;
    let count = matches.total_matches();
    assert!(
        count == 1,
        "[RK-006] expected one dirty-buffer result, got {count}"
    );
    assert_eq!(matches.groups()[0].rel_path, file);
}

#[test]
fn a_hover_shows_after_the_delay_and_hides_when_the_pointer_leaves() {
    let mut h = sample();
    let title = h.app.last_layout.title_bar_rect.unwrap();
    let secondary = center(label(&h, title, &icon("layout-sidebar-right-off")));
    let panel = center(label(&h, title, &icon("layout-panel-off")));
    h.move_to(secondary);
    h.advance(Duration::from_millis(1499));
    assert!(active_tooltip_id().is_none());
    h.advance(Duration::from_millis(1));
    let first = active_tooltip_id().expect("hover after 1500 ms");
    h.move_to(panel);
    let second = active_tooltip_id().expect("instant sibling hover");
    assert_ne!(second, first);
    h.move_to(secondary);
    assert_eq!(active_tooltip_id(), Some(first));
    assert!(h.find(cpui_test::Role::Label, "Toggle Panel").is_none());
    h.move_to(panel);
    let card = || rscode_workbench::vsc_ui::last_hover_caret_rect().unwrap().0;
    let panel_caret = card();
    h.move_to((500., 300.));
    h.advance(Duration::from_millis(199));
    assert_eq!(active_tooltip_id(), Some(second));
    assert_eq!(card(), panel_caret);
    let label = h.find(cpui_test::Role::Label, "Toggle Panel").unwrap();
    assert!(label.rect().h < 25., "label wrapped beside its shortcut");
    h.advance(Duration::from_millis(1));
    assert!(active_tooltip_id().is_none());
    assert!(h.find(cpui_test::Role::Label, "Toggle Panel").is_none());

    // WorkbenchHoverDelegate only hands off while the 200 ms grace period is active.
    h.move_to(secondary);
    h.advance(Duration::from_millis(1499));
    assert!(active_tooltip_id().is_none());
    h.advance(Duration::from_millis(1));
    assert_eq!(active_tooltip_id(), Some(first));
    h.move_to((500., 300.));
    h.advance(Duration::from_millis(199));
    h.move_to(panel);
    assert_eq!(active_tooltip_id(), Some(second));
}

// coreCommands.ts maps Shift+Home to cursorHomeSelect (smart indentation).
// Exercise the absolute line-edge commands by ID and seed each selection independently.
fn line_edge(command: &'static str, keys: &[&str], id: &str) {
    let data: serde_json::Value = serde_json::from_str(support::VECTORS).unwrap();
    let [before, expected]: [(usize, usize); 2] =
        serde_json::from_value(data["line_edges"][command].clone()).unwrap();
    let mut h = sample();
    h.app
        .open_memory_buffer("indented.txt".into(), "    word here\n", false);
    h.settle();
    let selection = |h: &support::Desktop| {
        let s = h
            .app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary();
        (s.anchor, s.head)
    };
    for key in keys {
        shortcut(&mut h, key);
    }
    assert_eq!(selection(&h), before);
    h.app.execute_command(rscode_workspace::CommandId(command));
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == expected,
        "[{id}] {command} expected {expected:?}, got {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn cursor_line_end() {
    line_edge("cursorLineEnd", &[], "RK-008");
}

#[test]
#[ignore = "explicit difference suite"]
fn cursor_line_start_select() {
    line_edge("cursorLineStartSelect", &["end"], "RK-009");
}

#[test]
#[ignore = "explicit difference suite"]
fn cursor_line_start() {
    line_edge(
        "cursorLineStart",
        &["end", "shift-home", "shift-home"],
        "RK-010",
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn cursor_line_end_select() {
    line_edge("cursorLineEndSelect", &[], "RK-011");
}

#[test]
#[ignore = "explicit difference suite"]
fn a_single_chord_keybinding_with_an_empty_command_unbinds_it_cmd() {
    support::keyboard_vector(
        "a_single_chord_keybinding_with_an_empty_command_unbinds_it",
        "RK-012",
        Platform::MacOs,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_multi_chord_keybinding_with_an_empty_command_is_not_a_command_cmd() {
    support::keyboard_vector(
        "a_multi_chord_keybinding_with_an_empty_command_is_not_a_command",
        "RK-013",
        Platform::MacOs,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn issue_16498_chord_mode_is_quit_for_invalid_chords_cmd() {
    support::keyboard_vector(
        "issue_16498_chord_mode_is_quit_for_invalid_chords",
        "RK-014",
        Platform::MacOs,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_single_chord_keybinding_with_an_empty_command_unbinds_it_ctrl() {
    support::keyboard_vector(
        "a_single_chord_keybinding_with_an_empty_command_unbinds_it",
        "RK-015",
        Platform::WindowsLinux,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_multi_chord_keybinding_with_an_empty_command_is_not_a_command_ctrl() {
    support::keyboard_vector(
        "a_multi_chord_keybinding_with_an_empty_command_is_not_a_command",
        "RK-016",
        Platform::WindowsLinux,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn issue_16498_chord_mode_is_quit_for_invalid_chords_ctrl() {
    support::keyboard_vector(
        "issue_16498_chord_mode_is_quit_for_invalid_chords",
        "RK-017",
        Platform::WindowsLinux,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_press_below_the_last_line_puts_the_cursor_at_its_end() {
    let (mut h, point) = two_lines();
    h.click_at(point(0., 2.));
    h.settle();
    assert_eq!(selection(&h), (2, 2));
    h.click_at(point(5., 2.));
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == (23, 23),
        "[RK-025] below last line expected (23, 23), got {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn four_clicks_select_everything() {
    let (mut h, point) = two_lines();
    for _ in 0..4 {
        h.click_at(point(0., 2.));
    }
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == (0, 23),
        "[RK-026] fourth click expected (0, 23), got {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn keybindings_are_not_dispatched_while_an_ime_composition_is_in_progress() {
    let mut h = support::editor("");
    h.app.apply_user_keybindings_jsonc(Some(
        r#"[{"key":"cmd+k","command":"workbench.action.toggleSidebarVisibility"}]"#.into(),
    ));
    let visible = h.app.side_bar_visible;
    h.compose("한");
    assert_eq!(h.ctx.input.preedit, "한");
    shortcut(&mut h, "cmd-k");
    assert!(
        visible == h.app.side_bar_visible,
        "[RK-027] Cmd+K toggled the sidebar during IME composition"
    );
    h.compose("");
    shortcut(&mut h, "cmd-k");
    assert_ne!(visible, h.app.side_bar_visible);
}

#[test]
#[ignore = "explicit difference suite"]
fn go_to_line_previews_the_line_before_enter() {
    let h = support::goto_line("150");
    assert!(
        h.app.active_tab_view().unwrap().scroll_y > 0.,
        "[RK-028] Ctrl+G did not reveal line 150 while typing"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_duplicate_name_keeps_the_new_file_editor_open() {
    let (ws, mut h) = support::workspace();
    h.app
        .execute_command(rscode_workspace::CommandId::EXPLORER_NEW_FILE);
    h.settle();
    h.type_text("a.txt");
    h.settle();
    assert_eq!(h.app.explorer_inline.as_ref().unwrap().input, "a.txt");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(
        std::fs::read_to_string(ws.0.join("a.txt")).unwrap(),
        "alpha beta\nAlpha\n"
    );
    assert!(
        h.app.explorer_inline.is_some(),
        "[RK-029] duplicate name dismissed the new file editor"
    );
}
