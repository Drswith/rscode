use super::support::{Desktop, center, icon, label, sample, shortcut};
use cpui_test::Role;
use rscode_workbench::terminal_panel::DEFAULT_TERMINAL_TABS_WIDTH;
use rscode_workspace::CommandId;

fn add(h: &mut Desktop) {
    let mut header = h.app.last_layout.panel_rect.unwrap();
    header.h = 34.;
    h.click_at(center(label(h, header, &icon("add"))));
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
}

fn two_terminals() -> Desktop {
    let mut h = sample();
    shortcut(&mut h, "ctrl-`");
    add(&mut h);
    h
}

fn rows(h: &Desktop) -> [(f32, f32); 2] {
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    let x = h.app.last_layout.panel_rect.unwrap().right() - 1. - DEFAULT_TERMINAL_TABS_WIDTH / 2.;
    assert!(x > pane.right());
    let mut ys: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            e.name() == Some("shell") && e.center().0 > pane.right() && e.center().1 > pane.y
        })
        .map(|e| e.center().1)
        .collect();
    ys.sort_by(f32::total_cmp);
    assert_eq!(ys.len(), 2);
    assert_eq!(ys[1] - ys[0], 22.);
    [(x, ys[0]), (x, ys[1])]
}

fn check_actions(h: &Desktop, target: Option<usize>) {
    let centers = rows(h);
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    for action in ["split-horizontal", "trash"] {
        let glyph = icon(action);
        let mut counts = [0, 0];
        for e in h.all(Role::Label) {
            let (x, y) = e.center();
            if e.name() == Some(&glyph) && x > pane.right() && y > pane.y {
                let row = centers
                    .iter()
                    .position(|p| (p.1 - y).abs() < 2.)
                    .expect("action outside both rows");
                assert!(e.rect().w > 0.);
                counts[row] += 1;
            }
        }
        assert_eq!(
            counts,
            [0, 1].map(|i| usize::from(target == Some(i))),
            "{action}"
        );
    }
}

#[test]
fn hovering_the_tab_rows_shows_only_the_hovered_rows_actions() {
    let mut h = two_terminals();
    let [(x, a), (_, b)] = rows(&h);
    check_actions(&h, None);
    for (point, target) in [
        ((x, a), Some(0)),
        ((x + 10., a), Some(0)),
        ((x, b), Some(1)),
        ((x - 10., b), Some(1)),
        ((x, a), Some(0)),
        ((x - DEFAULT_TERMINAL_TABS_WIDTH / 2. - 40., a - 11.), None),
    ] {
        h.move_to(point);
        h.settle();
        check_actions(&h, target);
    }
}

#[test]
fn a_row_hovered_when_the_tabs_list_goes_shows_no_actions_when_it_comes_back() {
    let mut h = two_terminals();
    let first_id = h.app.terminals()[0].id;
    for remove_second in [true, false] {
        let first = rows(&h)[0];
        h.move_to(first);
        h.settle();
        check_actions(&h, Some(0));
        if remove_second {
            h.app.execute_command(CommandId::TERMINAL_KILL);
            h.settle();
            assert_eq!(h.app.terminals().len(), 1);
            assert_eq!(h.app.terminals()[0].id, first_id);
            let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
            assert!(pane.contains(first.0, first.1));
        } else {
            shortcut(&mut h, "cmd-j");
            assert!(h.app.last_layout.panel_rect.is_none());
        }
        h.move_to((
            first.0 - DEFAULT_TERMINAL_TABS_WIDTH / 2. - 40.,
            first.1 - 11.,
        ));
        if remove_second {
            h.app.execute_command(CommandId::TERMINAL_NEW);
            h.settle();
        } else {
            shortcut(&mut h, "cmd-j");
        }
        assert_eq!(h.app.terminals()[0].id, first_id);
        check_actions(&h, None);
    }
}

#[test]
fn split_and_kill_target_only_the_chosen_terminal_row() {
    for (index, glyph) in [
        (0, "split-horizontal"),
        (1, "split-horizontal"),
        (0, "trash"),
        (1, "trash"),
    ] {
        let mut h = two_terminals();
        let ids = [h.app.terminals()[0].id, h.app.terminals()[1].id];
        let (x, y) = rows(&h)[index];
        h.move_to((x, y));
        h.settle();
        check_actions(&h, Some(index));
        let area = cpui::Rect {
            x: x - DEFAULT_TERMINAL_TABS_WIDTH / 2.,
            y: y - 11.,
            w: DEFAULT_TERMINAL_TABS_WIDTH,
            h: 22.,
        };
        h.click_at(center(label(&h, area, &icon(glyph))));
        h.settle();
        if glyph == "trash" {
            assert_eq!(h.app.terminals().len(), 1);
            assert_eq!(h.app.active_terminal().unwrap().id, ids[1 - index]);
        } else {
            assert_eq!(h.app.terminals().len(), 3);
            let new_id = h.app.active_terminal().unwrap().id;
            assert!(!ids.contains(&new_id));
            assert_eq!(
                h.app.active_terminal_group().unwrap().session_ids,
                [ids[index], new_id]
            );
            assert_eq!(h.app.terminal_split_pairs(), [(ids[index], new_id)]);
            assert!(h.app.terminals().iter().any(|s| s.id == ids[1 - index]));
            assert_eq!(h.app.last_terminal_pane_count(), 2);
            let left = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
            let right = h.app.terminal_pane_snapshot(1).unwrap().last_rect;
            assert!(left.w > 0. && right.w > 0. && left.right() <= right.x);
        }
    }
}
