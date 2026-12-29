//! Ported terminal expectations from rokartur/rscode edb1012d.
use super::terminal_fixture::{history, pane, terminal, viewport_y, wheel};
use rscode_workspace::CommandId;
use std::time::Duration;

#[test]
fn a_physical_mouse_wheel_scrolls_the_terminal_at_once_without_smooth_scrolling() {
    let mut h = history(false);
    wheel(&mut h, 3.);
    let landed = viewport_y(&h);
    assert!(landed > 0);
    h.advance(Duration::from_millis(300));
    assert_eq!(viewport_y(&h), landed);
}

#[test]
fn a_trackpad_scroll_scrolls_the_terminal_at_once_with_smooth_scrolling() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    let r = pane(&h);
    let before = viewport_y(&h);
    h.scroll_at((r.x + r.w / 2., r.y + r.h / 2.), 0., 800.);
    let landed = viewport_y(&h);
    assert!(landed > before);
    h.advance(Duration::from_millis(300));
    assert_eq!(viewport_y(&h), landed);
}

#[test]
fn a_trackpad_delta_is_added_to_the_pending_wheel_destination() {
    let mut h = history(true);
    wheel(&mut h, 10.);
    wheel(&mut h, 2.9375);
    assert_eq!(viewport_y(&h), 13);
    h.advance(Duration::from_millis(128));
    assert_eq!(viewport_y(&h), 13);
}

#[test]
fn a_quick_tabs_sash_click_does_not_capture_later_pointer_moves() {
    let mut h = terminal("{}");
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    let r = pane(&h);
    let edge = (r.right(), r.y + r.h / 2.);
    h.move_to(edge);
    h.click_at(edge);
    h.move_to((edge.0 - 100., edge.1));
    h.settle();
    assert_eq!(pane(&h).w, r.w);
    assert_eq!(
        h.app.last_layout.panel_rect.unwrap().right() - 1. - r.right(),
        120.
    );
}

#[test]
fn an_osc2_title_reaches_the_terminal_without_a_process_or_cwd_change() {
    use rscode_workbench::terminal_panel::format_terminal_tab_title;
    let mut h = terminal("{}");
    let t = h.app.active_terminal_mut().unwrap();
    let process = t.process_title().to_owned();
    assert_ne!(t.sequence_title(), "build");
    t.feed_output(b"\x1b]2;build\x07");
    assert_eq!(t.sequence_title(), "build");
    assert_eq!(t.process_title(), process);
    assert_eq!(format_terminal_tab_title("${sequence}", t, " - "), "build");
}

#[test]
fn columns_divide_by_the_rendered_cell_not_the_advance() {
    use rscode_workbench::terminal_panel::{
        TERMINAL_PAD_X, TERMINAL_PAD_Y, compute_terminal_grid_size_with_line_height,
    };
    // 710px panel, 20px gutter, 10px overview ruler. This API subtracts the
    // internal padding itself, unlike the upstream grid_size(content, height).
    let rect = cpui::Rect::new(
        0.,
        0.,
        710. - 20. - 10. + 2. * TERMINAL_PAD_X,
        196. + TERMINAL_PAD_Y,
    );
    assert_eq!(
        compute_terminal_grid_size_with_line_height(rect, 7., 16.),
        (97, 12)
    );
    assert_eq!(
        compute_terminal_grid_size_with_line_height(rect, 7.2, 16.),
        (94, 12)
    );
}

#[test]
fn terminal_tabs_sit_inside_the_list_with_the_title_a_space_after_the_icon() {
    let mut h = terminal("{}");
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    let r = pane(&h);
    let mut labels: Vec<_> = h
        .all(cpui_test::Role::Label)
        .into_iter()
        .filter(|e| e.center().0 > r.right() && e.center().1 > r.y)
        .map(|e| (e.name().unwrap_or("").to_owned(), e.rect()))
        .collect();
    labels.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    labels.retain(|(_, rect)| rect.y < r.bottom());
    assert_eq!(labels.len(), 4);
    for (i, pair) in labels.as_chunks::<2>().0.iter().enumerate() {
        let [(icon_name, icon), (title_name, title)] = pair;
        assert_eq!(icon_name, "\u{ea85}");
        assert_eq!(title_name, "shell");
        // 1px separator + 4px inset + 8px row padding. The 16px glyph
        // is vertically centered within the 22px row below a 4px inset.
        assert_eq!(icon.x - r.right(), 13.);
        assert_eq!(icon.y - r.y, 4. + 3. + 22. * i as f32);
        assert_eq!(icon.w, 16.);
        assert!((2.0..6.0).contains(&(title.x - icon.right())));
    }
}

#[test]
fn a_tab_row_is_inset_and_its_label_is_one_line_of_text() {
    let mut h = terminal("{}");
    h.app.execute_command(CommandId::TERMINAL_SPLIT);
    h.settle();
    let right = h.app.terminal_pane_snapshot(1).unwrap().last_rect;
    let list_x = h.app.last_layout.panel_rect.unwrap().right() - 1. - 120.;
    for (i, connector) in ["┌", "└"].iter().enumerate() {
        let prefix = h.get(cpui_test::Role::Label, connector).rect();
        let icon = h
            .all(cpui_test::Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some("\u{ea85}")
                    && e.center().0 > list_x
                    && (e.center().1 - right.y - 15. - 22. * i as f32).abs() < 1.
            })
            .unwrap()
            .rect();
        assert_eq!(icon.x - list_x, 1. + 4. + 8. + 8.);
        assert!(
            (prefix.x + prefix.w / 2. - (icon.x - 4.)).abs() < 1.,
            "{prefix:?} {icon:?}"
        );
        assert!(prefix.y >= icon.y - 3. && prefix.bottom() <= icon.bottom() + 3.);
        assert_eq!(icon.y - right.y, 7. + i as f32 * 22.);
    }
}
