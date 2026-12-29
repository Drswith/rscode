use super::{
    CommandId, Desktop, Fixture, MAX_PANEL, PanelLocation, PanelTab, both_sides,
    maximize_secondary_button, reopen, run, session, shortcut, sized, visible,
};
use rscode_workbench::{ActivityView, PanelAlignment};

fn arranged(side: bool) -> (Fixture, Desktop) {
    let (ws, mut h) = session(true);
    sized(&mut h, 1400, 800);
    both_sides(&mut h);
    h.app.panel_tab = PanelTab::Output;
    h.app.side_bar_width = 280.;
    h.app.auxiliary_bar_width = 300.;
    h.app.panel_height = 250.;
    if side {
        h.app.panel_location = PanelLocation::Right;
        h.app.panel_width = 320.;
    }
    shortcut(&mut h, "cmd-j");
    assert_eq!(visible(&h), [true; 4]);
    (ws, h)
}
#[test]
fn secondary_maximization_restores_all_part_sizes() {
    let (_ws, mut h) = arranged(false);
    let rects = |h: &Desktop| {
        let r = h.app.last_layout;
        (
            r.side_bar_rect,
            r.editor_rect,
            r.panel_rect,
            r.secondary_side_bar_rect,
        )
    };
    let before = rects(&h);
    maximize_secondary_button(&mut h);
    assert_eq!(visible(&h), [false, false, false, true]);
    maximize_secondary_button(&mut h);
    assert_eq!(visible(&h), [true; 4]);
    assert_eq!(before, rects(&h));
    assert_eq!(
        (
            h.app.side_bar_width,
            h.app.panel_height,
            h.app.auxiliary_bar_width
        ),
        (280., 250., 300.)
    );
}
#[test]
fn restoring_maximized_panel_keeps_height() {
    let (_ws, mut h) = arranged(false);
    shortcut(&mut h, "cmd-alt-b");
    assert_eq!(visible(&h), [true, true, true, false]);
    let before = h.app.last_layout;
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized() && !visible(&h)[1]);
    run(&mut h, MAX_PANEL);
    assert!(!h.app.is_panel_maximized() && visible(&h)[1]);
    assert_eq!(h.app.last_layout.panel_rect, before.panel_rect);
    assert_eq!(h.app.last_layout.side_bar_rect, before.side_bar_rect);
    assert_eq!(h.app.last_layout.panel_rect.unwrap().h, 250.);
}
#[test]
#[ignore = "explicit difference suite"]
fn right_panel_maximization_hides_the_editor() {
    let (_ws, mut h) = arranged(true);
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized());
    let actual = visible(&h);
    assert!(
        actual == [true, false, true, true],
        "[RK-2024] right panel maximization visible parts {actual:?}"
    );
}
#[test]
fn right_panel_restoration_does_not_steal_sidebar_width() {
    let (_ws, mut h) = arranged(true);
    let before = h.app.last_layout;
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized());
    run(&mut h, MAX_PANEL);
    assert!(!h.app.is_panel_maximized());
    let after = h.app.last_layout;
    assert_eq!(
        (
            after.side_bar_rect,
            after.secondary_side_bar_rect,
            after.panel_rect
        ),
        (
            before.side_bar_rect,
            before.secondary_side_bar_rect,
            before.panel_rect
        )
    );
    assert_eq!(
        (
            h.app.side_bar_width,
            h.app.panel_width,
            h.app.auxiliary_bar_width
        ),
        (280., 320., 300.)
    );
}
#[test]
fn restored_search_container_does_not_take_editor_focus() {
    let (ws, mut h) = session(true);
    run(&mut h, CommandId::VIEW_SEARCH);
    assert_eq!(h.app.activity_view, ActivityView::Search);
    assert!(h.app.open_file(std::path::Path::new("a.txt"), false));
    h.settle();
    let mut h = reopen(&ws, h);
    assert_eq!(h.app.activity_view, ActivityView::Search);
    h.type_text("x");
    h.settle();
    let edited = h
        .app
        .active_buffer_entry()
        .is_some_and(|e| e.buffer.text() == "xexample\n");
    assert!(
        edited && h.app.search_view.query.is_empty(),
        "[RK-2025] saved Search reopened without editor input"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn auxiliary_maximize_command_hides_the_other_parts() {
    let (_ws, mut h) = session(true);
    both_sides(&mut h);
    assert_eq!(visible(&h), [true, true, false, true]);
    run(
        &mut h,
        CommandId("workbench.action.toggleMaximizedAuxiliaryBar"),
    );
    let actual = visible(&h);
    assert!(
        actual == [false, false, false, true],
        "[RK-2026] auxiliary maximize command showed {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn cmd_b_restores_a_maximized_secondary_sidebar() {
    let (_ws, mut h) = session(true);
    both_sides(&mut h);
    let before = h.app.last_layout.secondary_side_bar_rect.unwrap().w;
    maximize_secondary_button(&mut h);
    assert_eq!(visible(&h), [false, false, false, true]);
    shortcut(&mut h, "cmd-b");
    let actual = visible(&h);
    assert!(
        actual == [true, true, false, true],
        "[RK-2027] Cmd+B from maximized auxiliary left {actual:?}"
    );
    assert!((h.app.last_layout.secondary_side_bar_rect.unwrap().w - before).abs() < 1.);
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_open_restores_a_maximized_secondary_sidebar() {
    let (_ws, mut h) = session(true);
    both_sides(&mut h);
    maximize_secondary_button(&mut h);
    assert!(!visible(&h)[1]);
    assert!(h.app.open_file(std::path::Path::new("a.txt"), false));
    h.settle();
    assert!(
        visible(&h)[1],
        "[RK-2028] editor stayed hidden under maximized auxiliary"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_open_restores_a_maximized_panel() {
    let (_ws, mut h) = session(true);
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized() && !visible(&h)[1]);
    assert!(h.app.open_file(std::path::Path::new("a.txt"), false));
    h.settle();
    assert!(
        visible(&h)[1] && !h.app.is_panel_maximized(),
        "[RK-2029] editor stayed hidden under maximized panel"
    );
}
#[test]
fn position_panel_right_places_it_beside_editor() {
    let (_ws, mut h) = session(true);
    shortcut(&mut h, "cmd-j");
    run(&mut h, CommandId("workbench.action.positionPanelRight"));
    let r = h.app.last_layout;
    let p = r.panel_rect.unwrap();
    assert!(
        h.app.panel_location == PanelLocation::Right
            && p.x == r.editor_rect.right() + r.gap
            && p.h == r.editor_rect.h
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn justify_returns_a_right_panel_to_bottom() {
    let (_ws, mut h) = arranged(true);
    run(&mut h, CommandId("workbench.action.alignPanelJustify"));
    let state = (h.app.panel_location, h.app.panel_alignment);
    assert_eq!(state, (PanelLocation::Bottom, PanelAlignment::Justify));
    // The pinned upstream test expects 48. VS Code 1.151.1 also includes a 4px gutter.
    let x = h.app.last_layout.panel_rect.unwrap().x;
    assert!(x == 48., "[RK-2031] justified panel left edge {x}");
}
#[test]
fn justified_panel_blocks_maximize() {
    let (_ws, mut h) = arranged(false);
    h.app.panel_alignment = PanelAlignment::Justify;
    h.frame();
    h.settle();
    run(&mut h, MAX_PANEL);
    assert!(
        !h.app.is_panel_maximized() && visible(&h)[1],
        "[RK-2032] justified horizontal panel maximized"
    );
}
