use super::{
    menu_click,
    support::{Desktop, center, desktop, editor, label, selection, shortcut, workspace},
};
use cpui::{Key, Shortcut};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::path::Path;

const PLATFORMS: [(Platform, &str); 2] =
    [(Platform::MacOs, "cmd"), (Platform::WindowsLinux, "ctrl")];

fn run_binding(name: &str) {
    for (platform, _) in PLATFORMS {
        super::support::keyboard_vector(name, name, platform);
    }
}

#[test]
fn a_single_chord_keybinding_is_dispatched() {
    run_binding("a_single_chord_keybinding_is_dispatched");
}

#[test]
fn invalid_second_stroke_cancels_the_chord_before_the_next_shortcut() {
    for (platform, modifier) in PLATFORMS {
        let mut h = desktop(WorkbenchApp::with_platform(vec![], platform));
        let shown = h.app.side_bar_visible;
        shortcut(&mut h, &format!("{modifier}-k"));
        assert!(h.app.pending_chord_banner.is_some());
        shortcut(&mut h, &format!("{modifier}-b"));
        assert!(h.app.pending_chord_banner.is_none());
        assert_eq!(h.app.side_bar_visible, shown);
        shortcut(&mut h, &format!("{modifier}-b"));
        assert_ne!(h.app.side_bar_visible, shown);
    }
}

#[test]
fn find_receives_typing_without_dirtying_the_editor() {
    for (platform, modifier) in PLATFORMS {
        let mut app = WorkbenchApp::with_platform(vec![], platform);
        app.open_memory_buffer("a.txt".into(), "Port notes\nthe cat and the dog", false);
        let mut h = desktop(app);
        h.shortcut(Shortcut::parse(&format!("{modifier}-f")).unwrap());
        h.type_text("the");
        h.settle();
        assert_eq!(h.app.find_widget.query, "the");
        assert_eq!(h.app.find_widget.matches().len(), 2);
        assert!(!h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    }
}

#[test]
fn split_editor_shares_the_model_and_closing_the_last_tab_prunes_the_group() {
    let (_ws, mut h) = workspace();
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    h.key(Key::Down);
    for _ in 0..3 {
        h.key(Key::Right);
    }
    h.settle();
    let original = h.app.editor_groups.active_group_id;
    let buffer = h.app.active_buffer_id().unwrap();
    let selection = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .primary();
    assert_eq!(selection.start(), 14);
    shortcut(&mut h, "cmd-\\");
    let second = h.app.editor_groups.active_group_id;
    assert_ne!(second, original);
    assert_eq!(h.app.editor_groups.leaf_ids(), [original, second]);
    assert_eq!(h.app.active_buffer_id(), Some(buffer));
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary(),
        selection
    );
    shortcut(&mut h, "cmd-w");
    assert_eq!(h.app.editor_groups.leaf_ids(), [original]);
    assert_eq!(h.app.editor_groups.active_group_id, original);
    assert_eq!(h.app.active_buffer_id(), Some(buffer));
}

#[test]
fn the_tab_menu_closes_around_the_right_clicked_editor() {
    let (_ws, mut h) = workspace();
    for file in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        h.app
            .open_memory_buffer(file.into(), "hello world\nsecond line", false);
    }
    h.settle();
    for (target, action, remaining) in [
        (
            "c.txt",
            "Close to the Right",
            &["a.txt", "b.txt", "c.txt"][..],
        ),
        ("a.txt", "Close", &["b.txt", "c.txt"][..]),
        ("c.txt", "Close Others", &["c.txt"][..]),
    ] {
        let mut tabs = h.app.last_layout.editor_rect;
        tabs.h = 35.;
        h.secondary_click_at(center(label(&h, tabs, target)));
        h.settle();
        menu_click(&mut h, action);
        let names: Vec<_> = h
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .tabs
            .iter()
            .map(|tab| tab.title.as_str())
            .collect();
        assert_eq!(names, remaining);
    }
}

#[test]
fn a_hovered_row_index_past_a_narrowed_list_draws() {
    let mut h = super::support::sample();
    shortcut(&mut h, "cmd-shift-p");
    let picker = h.app.quick_input_rect().unwrap();
    let eighth = h.app.quick_input_items()[7].label.clone();
    h.move_to(center(label(&h, picker, &eighth)));
    h.settle();
    h.type_text("Show Notifications");
    h.settle();
    assert!(h.app.quick_input_items().len() < 8);
    assert!(h.all(cpui_test::Role::Label).into_iter().any(|e| {
        picker.contains(e.center().0, e.center().1)
            && e.name()
                .is_some_and(|text| text.contains("Show Notifications"))
    }));
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.notifications.center_open);
}

#[test]
fn cannot_trigger_chord_if_command_is_overwriting() {
    run_binding("cannot_trigger_chord_if_command_is_overwriting");
}

#[test]
fn selecting_across_a_line_break_replaces_exactly_the_selected_text() {
    for (platform, modifier) in PLATFORMS {
        let mut app = WorkbenchApp::with_platform(vec![], platform);
        app.open_memory_buffer("input.txt".into(), "ab\ncd\nef", false);
        let mut h = desktop(app);
        for (stroke, anchor, head) in [("down", 3, 3), ("right", 4, 4), ("shift-down", 4, 7)] {
            shortcut(&mut h, stroke);
            let selection = h
                .app
                .active_buffer_entry()
                .unwrap()
                .buffer
                .selections()
                .primary();
            assert_eq!(
                (selection.anchor, selection.head),
                (anchor, head),
                "{stroke}"
            );
        }
        h.type_text("X");
        h.settle();
        assert_eq!(
            h.app
                .active_buffer_entry()
                .unwrap()
                .buffer
                .rope()
                .to_string(),
            "ab\ncXf"
        );
        for (stroke, text) in [("z", "ab\ncd\nef"), ("shift-z", "ab\ncXf")] {
            shortcut(&mut h, &format!("{modifier}-{stroke}"));
            assert_eq!(
                h.app
                    .active_buffer_entry()
                    .unwrap()
                    .buffer
                    .rope()
                    .to_string(),
                text
            );
        }
    }
}

#[test]
fn select_all_keeps_the_viewport_where_it_was() {
    let mut h = super::support::sample();
    let contents: String = (0..300).map(|i| format!("line {i}\n")).collect();
    h.app
        .open_memory_buffer("long.txt".into(), &contents, false);
    h.settle();
    h.scroll_at(center(h.app.last_layout.editor_content_rect), 0., 1800.);
    h.settle();
    let middle = h.app.active_tab_view().unwrap().scroll_y;
    assert!(middle > 0.);
    h.app.execute_command(CommandId::SELECT_ALL);
    h.settle();
    let selection = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .primary();
    assert_eq!((selection.anchor, selection.head), (0, contents.len()));
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, middle);
}

#[test]
fn without_a_matching_provider_the_paste_is_the_default_one() {
    let mut h = super::support::sample();
    h.app.open_memory_buffer("paste.txt".into(), "foo", false);
    h.settle();
    h.key(Key::End);
    h.ctx.input.text.push_str("bar");
    h.shortcut(Shortcut::command('v'));
    h.settle();
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "foobar"
    );
}

#[test]
fn go_back_returns_to_the_previous_editor_and_location() {
    let (_ws, mut h) = workspace();
    let a = Path::new("a.txt");
    let b = Path::new("sub/b.txt");
    assert!(h.app.open_file(a, false));
    h.settle();
    h.key(Key::Down);
    h.key(Key::Right);
    assert!(h.app.open_file(b, false));
    h.settle();
    for (cmd, file, back, forward) in [
        (CommandId::NAVIGATE_BACK, a, false, true),
        (CommandId::NAVIGATE_FORWARD, b, true, false),
    ] {
        h.app.execute_command(cmd);
        h.settle();
        let tab = h
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!(tab.rel_path, file);
        assert_eq!(h.app.command_enabled(CommandId::NAVIGATE_BACK), back);
        assert_eq!(h.app.command_enabled(CommandId::NAVIGATE_FORWARD), forward);
        if file == a {
            assert_eq!((tab.cursor_line, tab.cursor_col), (2, 2));
        }
    }
}

#[test]
fn quick_open_lists_history_and_files_and_opens_at_the_line() {
    let (_ws, mut h) = workspace();
    shortcut(&mut h, "cmd-p");
    h.type_text("a.txt:2:3");
    h.settle();
    assert_eq!(h.app.quick_input_items()[0].label, "a.txt");
    h.key(Key::Enter);
    h.settle();
    let tab = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.rel_path, Path::new("a.txt"));
    assert_eq!((tab.cursor_line, tab.cursor_col), (2, 3));
    shortcut(&mut h, "cmd-p");
    let items = h.app.quick_input_items();
    assert_eq!(items[0].inline_group, Some("recently opened"));
    assert!(items.iter().all(|item| item.label != "b.txt"));
    assert_eq!(items[0].label, "a.txt");
    h.type_text("b.txt");
    h.settle();
    assert_eq!(h.app.quick_input_items()[0].label, "b.txt");
}

#[test]
fn can_trigger_command_that_is_sharing_keybinding_with_chord() {
    run_binding("can_trigger_command_that_is_sharing_keybinding_with_chord");
}

#[test]
fn smart_home_and_end_select_the_indented_line() {
    for (platform, _) in PLATFORMS {
        let mut app = WorkbenchApp::with_platform(vec![], platform);
        app.open_memory_buffer("indented.txt".into(), "    word here\n", false);
        let mut h = desktop(app);
        for (stroke, anchor, head) in [
            ("end", 13, 13),
            ("shift-home", 13, 4),
            ("shift-home", 13, 0),
            ("right", 13, 13),
            ("home", 4, 4),
            ("home", 0, 0),
            ("shift-end", 0, 13),
        ] {
            shortcut(&mut h, stroke);
            let selection = h
                .app
                .active_buffer_entry()
                .unwrap()
                .buffer
                .selections()
                .primary();
            assert_eq!(
                (selection.anchor, selection.head),
                (anchor, head),
                "{stroke}"
            );
        }
    }
}

#[test]
fn typing_inside_the_picker_then_clicking_outside_dismisses_it() {
    for (platform, modifier) in PLATFORMS {
        let mut h = desktop(WorkbenchApp::with_platform(vec![], platform));
        shortcut(&mut h, &format!("{modifier}-shift-p"));
        h.type_text("a");
        h.settle();
        assert!(h.app.quick_input_open);
        assert_eq!(h.app.quick_input_query, ">a");
        h.click_at((500., 700.));
        h.settle();
        assert!(!h.app.quick_input_open);
    }
}

#[test]
fn a_multi_chord_keybinding_is_dispatched() {
    run_binding("a_multi_chord_keybinding_is_dispatched");
}

fn goto_line(query: &str) -> Desktop {
    let contents: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    let mut h = editor(&contents);
    shortcut(&mut h, "ctrl-g");
    h.type_text(query);
    h.settle();
    assert_eq!(h.app.quick_input_query, format!(":{query}"));
    assert_eq!(selection(&h), (0, 0));
    h
}

#[test]
fn go_to_line_previews_the_line_before_enter() {
    let h = goto_line("150");
    let view = h.app.active_tab_view().unwrap();
    assert!(view.scroll_y > 0.);
    assert_eq!(view.preview_line, Some(150));
    let y = 149.5 * h.app.active_editor_settings().render.line_height - view.scroll_y;
    assert!((y - view.last_rect.h * 0.5).abs() < 1.);
}

#[test]
fn go_to_line_commits_the_requested_column_and_escape_restores_the_view() {
    for (key, position) in [(Key::Enter, (150, 3)), (Key::Escape, (1, 1))] {
        let mut h = goto_line("150:3");
        h.key(key);
        h.settle();
        let tab = h
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!((tab.cursor_line, tab.cursor_col), position);
        assert_eq!(h.app.active_tab_view().unwrap().preview_line, None);
        assert!(!h.app.quick_input_open);
        assert_eq!(
            h.app.active_tab_view().unwrap().scroll_y > 0.,
            key == Key::Enter
        );
    }
}
