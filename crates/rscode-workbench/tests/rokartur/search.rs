use super::{
    menu_click,
    support::{Desktop, center, icon, label, sample, search, shortcut, wait_for},
};
use cpui::Key;

use rscode_workbench::focus_zone::{ContextMenuTarget, context_menu_target};
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};
use std::fs;
use std::path::Path;

fn check_counts(h: &Desktop, counts: [usize; 2]) {
    let groups = h.app.search_view.results.groups();
    assert_eq!(groups.len(), 2);
    for (name, count) in ["a.txt", "sub/b.txt"].into_iter().zip(counts) {
        let file = groups
            .iter()
            .find(|g| g.rel_path == Path::new(name))
            .unwrap();
        assert_eq!(file.matches.len(), count, "{name}");
    }
}

#[test]
fn find_in_files_options_and_replace_all_write_every_file_and_clear_the_results() {
    let (ws, mut h) = search("alpha");
    check_counts(&h, [2, 2]);
    for (toggle, expected) in [("case-sensitive", [1, 2]), ("whole-word", [1, 1])] {
        let query = h.app.search_view.query_rect.unwrap();
        h.click_at(center(label(&h, query, &icon(toggle))));
        wait_for(&mut h, |app| !app.search_view.is_searching());
        check_counts(&h, expected);
    }
    let query = h.app.search_view.query_rect.unwrap();
    h.click_at((query.x - 9., center(query).1));
    h.settle();
    let replace = h.app.search_view.replace_rect.unwrap();
    h.click_at(center(replace));
    h.type_text("omega");
    h.settle();
    assert_eq!(h.app.search_view.replace_text, "omega");
    let bar = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, bar, &icon("replace-all"))));
    h.settle();
    assert_eq!(
        fs::read_to_string(ws.0.join("a.txt")).unwrap(),
        "omega beta\nAlpha\n"
    );
    assert_eq!(
        fs::read_to_string(ws.0.join("sub/b.txt")).unwrap(),
        "alphabet omega\n"
    );
    assert_eq!(h.app.search_view.results.total_files(), 0);
    assert_eq!(h.app.search_view.results.total_matches(), 0);
    assert!(
        h.app
            .search_view
            .status_message
            .as_deref()
            .unwrap()
            .contains("2 occurrences across 2 files")
    );
}

#[test]
fn right_click_on_a_hovered_row_focuses_it_and_changes_filters_without_opening_it() {
    let (_ws, mut h) = search("alpha");
    let bar = h.app.last_layout.side_bar_rect.unwrap();
    let row = center(label(&h, bar, "b.txt"));
    let before = h.app.active_buffer_id();
    h.move_to(row);
    h.settle();
    assert!(h.app.search_view.hovered_match_id.is_some());
    h.secondary_click_at(row);
    h.settle();
    let focused = h.app.search_view.focused_row_key.expect("focus target");
    assert_eq!(
        context_menu_target(),
        Some(ContextMenuTarget::SearchRow(focused))
    );
    assert_eq!(before, h.app.active_buffer_id());
    assert!(
        h.app
            .search_view
            .results
            .groups()
            .iter()
            .all(|g| !g.collapsed)
    );
    let labels: Vec<_> = active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item { label, .. } => label,
            VscMenuEntry::Separator => "---".into(),
            e => panic!("unexpected menu entry {e:?}"),
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Dismiss",
            "Exclude File Type from Search",
            "Include File Type from Search",
            "---",
            "Copy",
            "Copy Path",
            "Copy All",
            "---",
            "Reveal in Explorer View"
        ]
    );
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none() && context_menu_target().is_none());
    assert_eq!(before, h.app.active_buffer_id());
    for (action, counts) in [("Include", 4), ("Include", 4), ("Exclude", 0)] {
        h.secondary_click_at(center(label(&h, bar, "b.txt")));
        h.settle();
        menu_click(&mut h, &format!("{action} File Type from Search"));
        wait_for(&mut h, |app| !app.search_view.is_searching());
        assert!(h.app.search_view.filters_expanded);
        assert_eq!(h.app.search_view.include_globs, "*.txt");
        assert_eq!(h.app.search_view.results.total_matches(), counts);
    }
    assert_eq!(h.app.search_view.exclude_globs, "*.txt");
}

#[test]
fn opening_a_result_jumps_to_the_matching_column() {
    let (ws, mut h) = search("beta");
    super::support::open_beta(&mut h);
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(buffer.path(), Some(ws.0.join("a.txt").as_path()));
    assert_eq!(super::support::selection(&h), (6, 10));
    h.type_text("edit");
    h.settle();
    assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    super::support::open_beta(&mut h);
    assert_eq!(super::support::selection(&h), (6, 6));
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), "alpha edit\nAlpha\n");

    let (ws, mut h) = super::support::workspace();
    fs::write(ws.0.join("a.txt"), "head\n\t界🚀 café🌱\n").unwrap();
    shortcut(&mut h, "cmd-shift-f");
    h.type_text("café🌱");
    wait_for(&mut h, |app| !app.search_view.is_searching());
    for _ in 0..2 {
        let mut results = h.app.last_layout.side_bar_rect.unwrap();
        let file = label(&h, results, "a.txt");
        results.h = results.bottom() - file.bottom();
        results.y = file.bottom();
        h.click_at(center(label(&h, results, "café🌱")));
        h.settle();
        assert_eq!(super::support::selection(&h), (9, 14));
    }
}

#[test]
fn the_replace_input_follows_the_width_of_the_side_bar() {
    let mut h = sample();
    shortcut(&mut h, "cmd-shift-h");
    let mut widths = |width| {
        let bar = h.app.last_layout.side_bar_rect.unwrap();
        let sash = h.app.last_layout.primary_sash.unwrap();
        let (x, y) = (sash.x + sash.gap / 2., sash.y + sash.length / 2.);
        h.drag_at((x, y), (x + width - bar.w, y));
        h.settle();
        let query = h.app.search_view.query_rect.unwrap();
        let replace = h.app.search_view.replace_rect.unwrap();
        assert_eq!(query.w - replace.w, 28.);
        query.w
    };
    let narrow = widths(260.);
    assert_eq!(widths(400.) - narrow, 140.);
}

#[test]
fn the_search_file_menu_copies_the_target_and_reveals_it_in_explorer() {
    let (ws, mut h) = search("alpha");
    let bar = h.app.last_layout.side_bar_rect.unwrap();
    let file = Path::new("sub/b.txt");
    let path = ws.0.join("sub").join("b.txt").display().to_string();
    for action in ["Copy All", "Copy Path", "Copy", "Reveal in Explorer View"] {
        h.secondary_click_at(center(label(&h, bar, "b.txt")));
        h.settle();
        let item = label(&h, active_menu_rect().unwrap(), action);
        let contents = h.click_at(center(item)).clipboard;
        h.settle();
        assert!(active_menu_rect().is_none());
        if action == "Reveal in Explorer View" {
            assert_eq!(
                h.app.activity_view,
                rscode_workbench::ActivityView::Explorer
            );
            let index = h.app.workspace_index.as_ref().unwrap();
            let focused = h.app.explorer_panes.ux.focused_node_id.unwrap();
            let entry = index
                .compact_tree_rows()
                .iter()
                .find(|row| row.node_id == focused)
                .unwrap();
            assert_eq!(entry.rel_path, file);
            return;
        }
        let copy = contents.unwrap();
        match action {
            "Copy All" => {
                let mut lines: Vec<_> = copy.lines().filter(|s| s.contains(": ")).collect();
                lines.sort();
                assert_eq!(
                    lines,
                    [
                        "  1,10: alphabet alpha",
                        "  1,1: alpha beta",
                        "  1,1: alphabet alpha",
                        "  2,1: Alpha"
                    ]
                );
            }
            "Copy Path" => assert_eq!(copy, path),
            "Copy" => assert_eq!(
                copy.lines().collect::<Vec<_>>(),
                [&path, "  1,1: alphabet alpha", "  1,10: alphabet alpha"]
            ),
            _ => unreachable!(),
        }
    }
}

#[test]
fn dismiss_drops_one_match_then_an_entire_file() {
    let (_ws, mut h) = search("alpha");
    for (target, counts) in [("Alpha", (2, 3)), ("b.txt", (1, 1))] {
        let bar = h.app.last_layout.side_bar_rect.unwrap();
        let mut rows = bar;
        let title = label(&h, bar, "a.txt");
        rows.h = bar.bottom() - title.bottom();
        rows.y = title.bottom();
        h.secondary_click_at(center(label(&h, rows, target)));
        h.settle();
        menu_click(&mut h, "Dismiss");
        let results = &h.app.search_view.results;
        assert_eq!((results.total_files(), results.total_matches()), counts);
    }
    let remaining = &h.app.search_view.results.groups()[0];
    assert_eq!(remaining.rel_path, Path::new("a.txt"));
    assert_eq!(remaining.matches[0].line_text, "alpha beta");
}
