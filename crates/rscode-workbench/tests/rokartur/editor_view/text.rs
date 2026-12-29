use super::{
    configure,
    support::{Desktop, caret, editor},
};

fn number_view(mode: &str, active: u32) -> Desktop {
    let mut h = editor(&[""; 12].join("\n"));
    // Compare the bundled mono glyphs across all three harnesses. On macOS each
    // otherwise switches to its own host font atlas as soon as its worker finishes.
    configure(
        &mut h,
        &serde_json::json!({
            "editor.fontFamily": "",
            "editor.lineNumbers": mode,
            "editor.lineHeight": 20,
            "editor.renderLineHighlight": "none"
        })
        .to_string(),
    );
    assert!(h.app.active_editor_settings().font_family.is_empty());
    h.app.goto_line_in_active_tab(active, Some(1));
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.line_count(), 12);
    h
}
// Use the actual gutter pixels. The accessibility ink report always contains
// absolute line labels even in relative and off modes.
fn digit_rows(h: &Desktop) -> Vec<Vec<u32>> {
    let r = h.app.active_tab_view().unwrap().last_rect;
    let s = h.snapshot();
    let x = r.x as usize;
    let end = caret(h).x as usize;
    (0..12)
        .map(|i| {
            let top = r.y as usize + i * 20;
            let mut row = Vec::new();
            for y in top..top + 20 {
                let at = y * s.width as usize;
                row.extend_from_slice(&s.pixels[at + x..at + end - 1]);
            }
            row
        })
        .collect()
}
#[test]
fn relative_line_numbers_keep_the_cursor_line_absolute() {
    let on = number_view("on", 3);
    let numbers = digit_rows(&on);
    let labels: Vec<_> = on
        .app
        .collect_visible_canvas_ink_boxes()
        .into_iter()
        .filter_map(|(_, s)| s.parse::<u32>().ok())
        .collect();
    assert_eq!(labels, (1..=12).collect::<Vec<_>>());

    let inactive_three = digit_rows(&number_view("on", 12));
    let relative = digit_rows(&number_view("relative", 3));
    for (i, digits) in relative.iter().enumerate() {
        let expected = if i == 2 {
            &numbers[2]
        } else {
            let k = i.abs_diff(2) - 1;
            if k == 2 {
                &inactive_three[k]
            } else {
                &numbers[k]
            }
        };
        assert_eq!(digits.len(), expected.len());
        assert!(
            digits == expected,
            "unexpected rendered digits in relative row {}",
            i + 1
        );
    }
}
fn occupied(h: &Desktop) -> Vec<usize> {
    digit_rows(h)
        .iter()
        .enumerate()
        .filter_map(|(i, row)| row.iter().any(|c| *c != row[0]).then_some(i + 1))
        .collect()
}

#[test]
fn off_mode_removes_all_twelve_line_numbers() {
    let on = number_view("on", 3);
    let off = number_view("off", 3);
    assert_eq!(occupied(&on), (1..=12).collect::<Vec<_>>());
    assert!(caret(&off).x < caret(&on).x);
    assert!(occupied(&off).is_empty(), "{:?}", occupied(&off));
}
#[test]
#[ignore = "explicit difference suite"]
fn line_numbers_render_as_line_numbers_ts() {
    let h = number_view("interval", 3);
    let visible = occupied(&h);
    assert!(
        visible == [3, 10, 12],
        "[RK-3410] Interval mode should paint only line numbers 3, 10 and 12, got {visible:?}"
    );
}

#[test]
fn editor_title_actions_of_one_order_sort_by_title() {
    use rscode_workbench::menus::{MenuId, MenuItemEntry, MenuRegistry};
    let mut registry = MenuRegistry::new();
    for (id, title) in [
        ("port.openChange", "Open Changes"),
        ("port.next", "Next Conflict"),
    ] {
        registry.register(MenuItemEntry {
            menu_id: MenuId::EditorTitle,
            command_id: id.into(),
            title_key: title.into(),
            group: "navigation".into(),
            order: 2,
            submenu_id: None,
            when_expr: None,
        });
    }
    let h = editor("one\n");
    let order = registry.eval_menu(MenuId::EditorTitle, h.app.when_context());
    assert_eq!(
        order
            .iter()
            .map(|e| e.title_key.as_str())
            .collect::<Vec<_>>(),
        ["Next Conflict", "Open Changes"]
    );
}

#[test]
fn combining_cluster_click_hits_the_following_character() {
    let mut h = editor("a\u{0301}\u{0302}bc\nที่นี่มีน้ำ\n");
    let origin = caret(&h);
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(rscode_core::SelectionSet::single(
            rscode_core::Selection::caret(4),
        ));
    h.settle();
    let c = caret(&h);
    h.key(cpui::Key::Right);
    h.settle();
    let cell = caret(&h).x - c.x;
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    assert!(c.x > origin.x);
    assert!(cell > 0.);
    h.click_at((c.x + 0.05 * cell, c.y + 8.));
    h.settle();
    let pos = super::support::selection(&h);
    assert_eq!(pos, (4, 4));
}
