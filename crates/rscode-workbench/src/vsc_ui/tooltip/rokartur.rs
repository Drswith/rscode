//! Layout inputs and focus traces from rokartur/rscode edb1012d, workbench/hover/tests.rs.
//! Exercise the private production placement and keyboard navigation paths.
use super::{VscHoverTooltip, active_tooltip_id, last_hover_caret_rect};
use crate::WorkbenchApp;
use crate::vsc_ui::action;
use cpui::{App, Key, Rect, Shortcut, Side, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_workspace::{CommandId, Platform};
use std::time::Duration;

struct Card {
    target: Rect,
    size: (f32, f32),
    side: Side,
    actual: Option<((f32, f32), Side)>,
}

impl App for Card {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (w, h) = self.size;
        let (pos, side) = VscHoverTooltip::anchor_pos(ui, self.target, self.side, w, h);
        self.actual = Some((pos, side));
        VscHoverTooltip::show_at_with_caret(ui, pos, self.size, self.target, side, |_| {});
    }
}

fn layout([x, y, w, h]: [f32; 4], size: (f32, f32), side: Side) -> ((f32, f32), Side) {
    let target = Rect::new(x, y, w, h);
    let mut h = Harness::with(
        Setup::new().size(1024, 768).motion(false),
        Card {
            target,
            size,
            side,
            actual: None,
        },
    );
    h.frame();
    h.app.actual.unwrap()
}

#[test]
fn the_pointer_is_centered_on_its_target_for_odd_and_even_widths() {
    for width in [202., 203.] {
        layout([300., 100., 100., 20.], (width, 25.), Side::Bottom);
        let (caret, _, side) = last_hover_caret_rect().unwrap();
        assert_eq!(side, Side::Bottom);
        assert_eq!(caret.x + caret.w / 2., 350.);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn hovers_sit_where_the_reference_puts_them() {
    // Record every origin before asserting so a single wrong target cannot hide the rest.
    let mut mismatches = Vec::new();
    for (target, width, side, x, y, tolerance) in [
        ([8., 83., 36., 36.], 99.5, Side::Right, 47., 87.5, 0.01),
        ([8., 696., 36., 36.], 62.9, Side::Right, 47., 700.5, 0.01),
        (
            [284.4375, 7.5, 22., 22.],
            93.88,
            Side::Bottom,
            249.5,
            32.5,
            0.5,
        ),
        (
            [912., 7.5, 22., 22.],
            129.73,
            Side::Bottom,
            859.,
            32.5,
            0.01,
        ),
        (
            [343.4375, 7.5, 389.12, 22.],
            266.58,
            Side::Bottom,
            405.49,
            32.5,
            0.5,
        ),
        ([938., 7.5, 22., 22.], 184.9, Side::Bottom, 838., 32.5, 0.01),
        (
            [964., 7.5, 22., 22.],
            120.34,
            Side::Bottom,
            903.,
            32.5,
            0.01,
        ),
        (
            [990., 7.5, 22., 22.],
            213.68,
            Side::Bottom,
            809.,
            32.5,
            0.01,
        ),
        ([40., 742., 73.25, 24.], 90.47, Side::Top, 32.5, 714., 0.5),
    ] {
        let ((a, b), actual) = layout(target, (width, 25.), side);
        if (a - x).abs() > tolerance || (b - y).abs() > tolerance || actual != side {
            mismatches.push(((x, y), (a, b), actual));
        }
    }
    assert!(
        mismatches.is_empty(),
        "[RK-401] hover origins (expected, actual, side) {mismatches:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_requested_side_is_re_evaluated_for_each_hover_width() {
    let sides = |x, side| [102., 302., 1026.].map(|w| layout([x, 100., 50., 20.], (w, 25.), side));
    let (r, l) = (sides(724., Side::Right), sides(250., Side::Left));
    let actual = [r, l].map(|row| row.map(|((x, _), side)| (x, side)));
    use Side::{Bottom, Left, Right};
    assert!(
        actual[0][..2] == [(777., Right), (419., Left)]
            && actual[1][..2] == [(145., Left), (303., Right)]
            && r[2].1 == Bottom
            && l[2].1 == Bottom,
        "[RK-402] widths 102, 302, 1026 produced {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_pointer_is_centered_vertically_for_odd_heights() {
    let offsets = [42., 43.].map(|height| {
        let ((_, y), _) = layout([300., 100., 100., 200.], (102., height), Side::Right);
        let (caret, _, _) = last_hover_caret_rect().unwrap();
        caret.y + caret.h / 2. - y
    });
    assert!(
        offsets == [20., 20.5],
        "[RK-403] expected vertical offsets [20, 20.5], got {offsets:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_requested_above_side_is_re_evaluated_for_each_height() {
    let sides =
        [12., 770., 12.].map(|height| layout([100., 20., 100., 22.], (102., height), Side::Top).1);
    assert!(
        sides == [Side::Top, Side::Bottom, Side::Top],
        "[RK-404] expected Top Bottom Top, got {sides:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_tall_side_hover_stays_inside_the_window() {
    let ((_, y), _) = layout([0., 20., 100., 20.], (102., 302.), Side::Right);
    let (caret, _, _) = last_hover_caret_rect().unwrap();
    let actual = (y, caret.y + caret.h / 2. - y);
    assert!(
        actual == (2., 26.),
        "[RK-405] expected top 2 and pointer 26, got {actual:?}"
    );
}

fn focus(command: &'static str) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts).motion(false), app);
    h.settle();
    h.app.execute_command(CommandId(command));
    h.settle();
    h
}

#[test]
fn status_entries_cycle_with_home_end_and_wrap() {
    let mut h = focus("workbench.action.focusStatusBar");
    let mut step = |key| {
        h.key(key);
        h.settle();
        assert_eq!(action::focused_group(), Some("status"));
        action::keyboard_focus().unwrap()
    };
    let first = step(Key::Home);
    assert_ne!(first, step(Key::Right));
    let last = step(Key::End);
    assert_ne!(first, last);
    assert_eq!(first, step(Key::Right));
    assert_eq!(last, step(Key::Left));
    assert_eq!(first, step(Key::Home));
}

#[test]
fn activity_bar_keyboard_focus_moves_and_opens_search() {
    let mut h = focus("workbench.action.focusActivityBar");
    let first = action::keyboard_focus().unwrap();
    let mut step = |key| {
        h.key(key);
        h.settle();
        assert_eq!(action::focused_group(), Some("activity"));
        action::keyboard_focus().unwrap()
    };
    let search = step(Key::Down);
    assert_ne!(first, search);
    assert_eq!(step(Key::Up), first);
    let last = step(Key::Up);
    assert_ne!(last, first);
    assert_eq!(step(Key::Down), first);
    assert_eq!(step(Key::End), last);
    assert_eq!(step(Key::Home), first);
    assert_eq!(step(Key::Down), search);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.activity_view, crate::ActivityView::Search);
}

#[test]
#[ignore = "explicit difference suite"]
fn a_keyboard_focused_action_shows_its_hover() {
    let mut h = focus("workbench.action.focusActivityBar");
    let after = |h: &mut Harness<WorkbenchApp>| {
        assert_eq!(active_tooltip_id(), None);
        h.advance(Duration::from_millis(1500));
        h.frame();
        active_tooltip_id()
    };
    assert!(
        after(&mut h).is_none(),
        "[RK-406] activity item displayed a hover on keyboard focus"
    );
    h.shortcut(Shortcut::parse("shift-tab").unwrap());
    h.settle();
    let active = after(&mut h);
    assert!(
        active.is_some()
            && h.all(Role::Label)
                .iter()
                .any(|l| l.name().is_some_and(|n| n.starts_with("Customize Layout"))),
        "[RK-406] Shift+Tab expected Customize Layout, focused group {:?}, tooltip {}",
        action::focused_group(),
        active.is_some()
    );
    h.key(Key::Right);
    h.settle();
    assert!(
        after(&mut h).is_some()
            && h.all(Role::Label).iter().any(|l| l
                .name()
                .is_some_and(|n| n.starts_with("Toggle Primary Side Bar"))),
        "[RK-406] Right did not show Toggle Primary Side Bar"
    );
}

fn key_step(h: &mut Harness<WorkbenchApp>, chord: &str) {
    h.shortcut(Shortcut::parse(chord).unwrap());
    h.settle();
}

fn dwell(h: &mut Harness<WorkbenchApp>, at: (f32, f32)) {
    h.move_to(at);
    h.frame();
    h.advance(Duration::from_millis(1500));
    h.frame();
}

#[test]
fn activity_hover_reports_the_unsaved_count() {
    let mut h = focus("workbench.action.files.newUntitledFile");
    h.type_text("a");
    h.settle();
    assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    dwell(&mut h, (26., 57.));
    assert!(active_tooltip_id().is_some());
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name().is_some_and(|s| s.contains("1 unsaved file"))),
        "[RK-407] Explorer hover did not include the unsaved count"
    );
    h.leave();
    h.app.open_memory_buffer("other.txt".into(), "", false);
    h.settle();
    h.type_text("b");
    h.settle();
    dwell(&mut h, (26., 57.));
    assert!(h.all(Role::Label).iter().any(|e| e.name().is_some_and(
        |s| s.starts_with("Explorer") && s.ends_with(" - 2 unsaved files")
    )));
}

#[test]
#[ignore = "explicit difference suite"]
fn title_bar_focus_crosses_navigation_command_center_layout_then_activity() {
    let mut h = focus("workbench.action.focusActivityBar");
    let visible = h.app.side_bar_visible;
    for key in ["shift-tab", "right", "enter"] {
        key_step(&mut h, key);
    }
    let stops = ["shift-tab", "shift-tab", "tab", "tab", "tab"].map(|key| {
        key_step(&mut h, key);
        action::keyboard_focus()
    });
    assert!(
        h.app.side_bar_visible != visible,
        "[RK-408] Shift+Tab Right Enter from Activity did not toggle the primary side bar"
    );
    assert!(
        stops.iter().all(Option::is_some)
            && stops[0] != stops[1]
            && stops[0] == stops[2]
            && stops[2] != stops[3]
            && action::focused_group() == Some("activity"),
        "[RK-408] title bar focus did not return through the command center to Activity"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn panel_actions_show_maximize_on_keyboard_focus() {
    let mut h = focus("workbench.panel.markers.view.focus");
    assert!(
        h.app.panel_visible,
        "[RK-409] focusing the Problems view did not open the panel"
    );
    key_step(&mut h, "shift-tab");
    h.app
        .execute_command(CommandId("workbench.action.showHover"));
    h.settle();
    assert!(
        active_tooltip_id().is_some()
            && h.all(Role::Label)
                .iter()
                .any(|el| el.name() == Some("Maximize Panel Size")),
        "[RK-409] Shift+Tab Show Hover from Problems did not reveal Maximize Panel Size"
    );
}

#[test]
fn plain_label_does_not_wrap_the_shortcut() {
    struct Label(&'static str);
    impl App for Label {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            VscHoverTooltip::render_label(
                ui,
                Rect::new(300., 400., 16., 22.),
                self.0,
                None::<&str>,
                Side::Top,
                None,
            );
        }
    }
    let heights = [
        "Loading...",
        "Explorer",
        "Run and Debug (⇧⌘D)",
        "Extensions (⇧⌘X)",
    ]
    .map(|text| {
        let mut h = Harness::with(Setup::new().size(1024, 768).motion(false), Label(text));
        h.settle();
        h.find(Role::Label, text).unwrap().rect().h
    });
    assert!(heights[0] > 0. && heights.iter().all(|n| *n == heights[0]));
}

#[test]
fn tab_hover_uses_the_cursor_instead_of_the_middle_of_the_tab() {
    let mut h = focus("workbench.action.files.newUntitledFile");
    h.app.open_memory_buffer("notes.txt".into(), "test", false);
    h.settle();
    let tab = h
        .all(Role::Label)
        .into_iter()
        .filter(|el| (h.app.last_layout.editor_rect.y..72.).contains(&el.rect().y))
        .find(|el| el.name().is_some_and(|name| name.contains("notes.txt")))
        .expect("the new tab is drawn")
        .rect();
    let count = super::hover_caret_render_count();
    dwell(&mut h, (tab.x + 4., tab.y + tab.h / 2.));
    assert!(
        active_tooltip_id().is_some(),
        "[RK-410] the hovered editor tab has no path tooltip"
    );
    assert!(
        count == super::hover_caret_render_count(),
        "[RK-410] tab path tooltip painted a caret instead of using a pointerless mouse anchor"
    );
    let origin = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.rect().y >= 66. && e.name().is_some_and(|s| s.contains("notes.txt")))
        .unwrap()
        .rect();
    assert!(
        (origin.x - tab.x - 4. - 10. - 9.).abs() <= 1.,
        "[RK-410] tab path tooltip was not placed 10 px after the pointer plus 9 px text inset"
    );
    h.move_to((tab.x + tab.w / 2., tab.y + tab.h / 2.));
    h.advance(Duration::from_millis(250));
    assert!(h.all(Role::Label).iter().any(|e| {
        e.rect() == origin && e.name().is_some_and(|s| s.contains("notes.txt"))
    }));
}

fn three_editors() -> Harness<WorkbenchApp> {
    let mut h = focus("workbench.view.explorer");
    for name in ["a.txt", "b.txt", "c.txt"] {
        h.app.open_memory_buffer(name.into(), name, false);
    }
    h.settle();
    let group = h.app.editor_groups.active_group().unwrap();
    assert_eq!(group.active_tab_ref().unwrap().title, "c.txt");
    assert!(group.tabs.iter().any(|t| t.title == "b.txt"));
    h.app
        .execute_command(CommandId("editor.action.toggleTabFocusMode"));
    h.settle();
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn shift_tab_moves_focus_from_editor_to_tab_then_left_switches_to_b() {
    let mut h = three_editors();
    for _ in 0..3 {
        key_step(&mut h, "shift-tab");
    }
    key_step(&mut h, "left");
    let group = h.app.editor_groups.active_group().unwrap();
    assert!(
        group.active_tab_ref().is_some_and(|t| t.title == "b.txt"),
        "[RK-411] Shift+Tab three times and Left from c.txt did not activate b.txt"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn editor_actions_and_close_buttons_are_distinct_tab_stops() {
    let mut h = three_editors();
    let back = [(); 6].map(|_| {
        key_step(&mut h, "shift-tab");
        action::keyboard_focus()
    });
    let next = [(); 6].map(|_| {
        key_step(&mut h, "tab");
        action::keyboard_focus()
    });
    assert!(
        back[0].is_some()
            && back[1].is_some()
            && back[2].is_some()
            && back[1] != back[2]
            && next[..5].iter().rev().eq(&back[..5]),
        "[RK-412] editor actions and individual close buttons are not reversible Tab stops"
    );
}

#[test]
fn live_status_left_edge_is_the_remote_indicator() {
    let mut h = focus("workbench.view.explorer");
    dwell(&mut h, (13., 757.));
    assert!(h.find(Role::Label, "Open a Remote Window").is_none());
    h.move_to((500., 400.));
    h.app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None).unwrap();
    h.settle();
    dwell(&mut h, (13., 757.));
    assert!(active_tooltip_id().is_some());
    assert!(h.find(Role::Label, "Open a Remote Window").is_some());
}

#[test]
fn a_visible_card_defers_the_control_below_it_until_mouseout() {
    use cpui::{CursorIcon, Style};
    struct Pair {
        anchors: [Rect; 2],
        card: Option<Rect>,
        identical: bool,
    }
    impl App for Pair {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            super::controller::begin_frame(ui);
            let delay = if self.identical { 500 } else { 150 };
            super::controller::with_hover_delay(Duration::from_millis(delay), || {
                self.card = None;
                ui.container(Style::column().fill().p(60)).children(|ui| {
                    for (i, (title, side)) in [("Upper", Side::Bottom), ("Lower", Side::Top)]
                        .into_iter()
                        .enumerate()
                    {
                        let title = if self.identical { "Repeated" } else { title };
                        let (_, action) = ui
                            .container(Style::row().size(180, 30))
                            .children_with_response(|ui| {
                                ui.text(title);
                            });
                        self.anchors[i] = action.rect();
                        if action.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        let shortcut = (i == 0 && !self.identical).then_some("⌘J");
                        if let Some(card) =
                            VscHoverTooltip::show_attached(ui, &action, title, shortcut, side)
                        {
                            self.card = Some(card);
                        }
                    }
                });
            });
            super::controller::end_frame(ui);
        }
    }
    // Exercise both traversal orders and both shortcut and plain text hovers.
    for (from, identical) in [(0, false), (1, false), (0, true)] {
        let mut h = Harness::with(
            Setup::new().size(360, 240).motion(false),
            Pair {
                anchors: [Rect::default(); 2],
                card: None,
                identical,
            },
        );
        h.settle();
        let source = h.app.anchors[from];
        h.move_to((source.x + 90., source.y + 15.));
        h.advance(Duration::from_millis(if identical { 520 } else { 170 }));
        let id = active_tooltip_id().unwrap();
        let rect = h.app.card.unwrap();
        let at = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
        assert!(h.app.anchors[1 - from].contains(at.0, at.1));
        h.move_to(at);
        let out = h.advance(Duration::from_millis(30));
        assert_eq!(active_tooltip_id(), Some(id));
        assert_eq!(out.cursor, CursorIcon::Default);
        h.move_to((at.0 + 2., at.1));
        h.advance(Duration::from_millis(190));
        assert!(active_tooltip_id().is_none());
        h.frame();
        if identical {
            h.advance(Duration::from_millis(260));
            assert!(active_tooltip_id().is_none());
        }
        h.advance(Duration::from_millis(if identical { 40 } else { 170 }));
        assert!(active_tooltip_id().is_some_and(|next| next != id));
        h.key(Key::Escape);
        assert!(active_tooltip_id().is_none());
    }
}

#[test]
fn identical_split_labels_keep_the_old_card_only_until_mouseout() {
    let mut h = focus("workbench.view.explorer");
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.hover.delay":150}"#), None)
        .unwrap();
    h.app.open_memory_buffer("src/app.ts".into(), "interface Greeting {}", false);
    h.app.execute_command(CommandId("workbench.action.splitEditor"));
    h.settle();
    let points = |name: &str, tab: bool| {
        let mut points: Vec<_> = h
            .all(Role::Label)
            .into_iter()
            .filter(|e| e.name() == Some(name))
            .map(|e| e.center())
            .filter(|&(_, y)| y >= h.app.last_layout.editor_rect.y && (y < 68.) == tab)
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(points.len(), 2, "{name} {tab:?}");
        [points[0], points[1]]
    };
    let [symbol, other_symbol] = points("Greeting", false);
    let [left, right] = points("src", false);
    let [_, file] = points("app.ts", false);
    let [other, tab] = points("app.ts", true);
    let mut hover = |pt, ms| {
        h.move_to(pt);
        h.frame();
        h.advance(Duration::from_millis(ms));
        h.frame();
        active_tooltip_id()
    };
    let old = hover(left, 280).expect("first folder");
    assert_eq!(hover((left.0 + 1., left.1), 280), Some(old));
    assert_eq!(hover(right, 30), Some(old));
    assert_eq!(hover(right, 280), None);
    assert_eq!(hover((right.0 + 1., right.1), 280), None);
    assert_eq!(hover((700., 500.), 280), None);
    let new = hover(right, 280).expect("re-entered folder");
    assert_ne!(new, old);
    let title = hover(tab, 280).expect("different text");
    let crumb = hover(file, 280).expect("the tab card covers this breadcrumb");
    assert_ne!(title, crumb);
    assert_eq!(hover(other, 30), Some(crumb));
    assert_eq!(hover(other, 280), None);
    let sym = hover(other_symbol, 280).expect("symbol");
    assert_eq!(hover(symbol, 30), Some(sym));
    assert_eq!(hover(symbol, 280), None);
}
