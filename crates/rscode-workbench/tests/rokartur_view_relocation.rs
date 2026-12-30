//! View location interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::floating_menu::{active_menu_rect, active_submenu_rect},
};
use rscode_workspace::{CommandId, Platform};
use std::{fs, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, shortcut, wait_for};

type Point = (f32, f32);
const EMPTY_OUTLINE: &str = "The active editor cannot provide outline information.";

fn start(tmp: &Fixture, session: &str) -> Desktop {
    let mut app = WorkbenchApp::with_options(
        vec![tmp.0.join("project")],
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join(session)),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    let mut h = desktop(app);
    h.resize(1580, 950);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 1)
    });
    h
}

fn window() -> (Fixture, Desktop) {
    let tmp = fixture();
    fs::create_dir(tmp.0.join("project")).unwrap();
    assert!(
        std::process::Command::new("git")
            .current_dir(tmp.0.join("project"))
            .args(["init", "--quiet", "--template=", "-b", "main"])
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", tmp.0.join("no-config"))
            .status()
            .unwrap()
            .success()
    );
    fs::write(tmp.0.join("project/visible.txt"), "hello").unwrap();
    let h = start(&tmp, "session.jsonc");
    (tmp, h)
}

fn primary(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}

fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.activity_bar_rect.unwrap()
}

fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}

fn secondary(h: &Desktop) -> Rect {
    h.app.last_layout.secondary_side_bar_rect.unwrap()
}

fn labels(h: &Desktop, r: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| r.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

fn find(h: &Desktop, r: Rect, name: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            r.contains(e.center().0, e.center().1)
                && e.name().is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
        .map(|e| e.rect())
}

fn shown(h: &Desktop, r: Rect, name: &str) -> bool {
    find(h, r, name).is_some()
}

fn at(h: &Desktop, r: Rect, name: &str) -> Point {
    center(find(h, r, name).unwrap_or_else(|| panic!("missing {name}: {:?}", labels(h, r))))
}

fn activity(h: &Desktop, name: &str) -> Point {
    at(h, bar(h), &icon(name))
}

fn run(h: &mut Desktop, c: CommandId) {
    h.app.execute_command(c);
    h.settle();
}

fn click(h: &mut Desktop, p: Point) {
    h.click_at(p);
    h.settle();
}

fn right(h: &mut Desktop, p: Point) -> Rect {
    h.secondary_click_at(p);
    h.settle();
    active_menu_rect().expect("visible item menu")
}

fn drag(h: &mut Desktop, p: Point, q: Point) {
    h.move_to(p);
    h.press_at(p);
    h.frame();
    h.move_to((p.0 + 10., p.1));
    h.frame();
    h.move_to(q);
    h.frame();
    h.release_at(q);
    h.settle();
    h.leave();
    h.settle();
}

fn move_to(h: &mut Desktop, p: Point) -> Rect {
    let menu = right(h, p);
    destinations(h, menu)
}

fn destinations(h: &mut Desktop, menu: Rect) -> Rect {
    h.move_to(at(h, menu, "Move To"));
    h.frame();
    h.advance(Duration::from_millis(1000));
    h.frame();
    active_submenu_rect().expect("Move To submenu")
}

// The underlying editor also paints shortcut glyphs inside the popup bounds.
fn move_entries(h: &Desktop, menu: Rect) -> Vec<String> {
    labels(h, menu)
        .into_iter()
        .filter(|s| {
            matches!(
                s.as_str(),
                "Primary Side Bar"
                    | "Secondary Side Bar"
                    | "Panel"
                    | "Reset View Locations"
                    | "Reset Location"
            )
        })
        .collect()
}

fn choose(h: &mut Desktop, p: Point, dest: &str) {
    let menu = move_to(h, p);
    let target = at(h, menu, dest);
    click(h, target);
    h.leave();
    h.settle();
}

fn tabs(h: &Desktop, r: Rect) -> Vec<String> {
    let strip = Rect::new(r.x, r.y, r.w, 35.);
    labels(h, strip)
        .into_iter()
        .map(|s| s.to_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "terminal"
                    | "output"
                    | "problems"
                    | "debug console"
                    | "ports"
                    | "outline"
                    | "search"
                    | "explorer"
                    | "source control"
            )
        })
        .collect()
}

fn problems(h: &mut Desktop) {
    run(h, CommandId::VIEW_PROBLEMS);
    assert!(
        shown(h, panel(h), "Problems")
            && shown(
                h,
                panel(h),
                "No problems have been detected in the workspace."
            )
    );
}

fn text_input(h: &Desktop, r: Rect) -> bool {
    h.all(Role::TextInput)
        .into_iter()
        .any(|e| r.contains(e.center().0, e.center().1))
}

#[test]
#[ignore = "explicit difference suite"]
fn activity_drop_in_place_opens_search() {
    let (_f, mut h) = window();
    let scm = activity(&h, "source-control");
    click(&mut h, scm);
    assert!(shown(&h, primary(&h), "Source Control"));
    let from = activity(&h, "search");
    assert!(from.1 < scm.1);
    drag(&mut h, from, (scm.0, scm.1 - 5.));
    let r = primary(&h);
    assert!(
        shown(&h, r, "Search") && text_input(&h, r),
        "[RK-9600] Dropping Search in its existing position before Source Control did not open the Search input"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn activity_search_dropped_before_output() {
    let (_f, mut h) = window();
    problems(&mut h);
    let from = activity(&h, "search");
    let output = find(&h, panel(&h), "Output").unwrap();
    drag(&mut h, from, (output.x + 3., center(output).1));
    let r = panel(&h);
    let actual = tabs(&h, r);
    assert!(
        actual.windows(2).any(|pair| pair == ["search", "output"]) && text_input(&h, r),
        "[RK-9601] Dropping Search at the left edge of Output should place its input in the panel immediately before Output, saw {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn activity_drag_scm_before_explorer() {
    let (f, mut h) = window();
    let from = activity(&h, "source-control");
    let target = activity(&h, "files");
    assert!(from.1 > target.1);
    drag(&mut h, from, (target.0, target.1 - 5.));
    let ordered = |h: &Desktop| activity(h, "source-control").1 < activity(h, "files").1;
    let moved = ordered(&h);
    h.app.save_session_now().unwrap();
    drop(h);
    let h = start(&f, "session.jsonc");
    let restored = ordered(&h);
    assert!(
        moved && restored,
        "[RK-9602] Dragging Source Control before Explorer should leave it first now and on reopening, got {moved} and {restored}"
    );
}

fn move_outline_to_panel(h: &mut Desktop) {
    let p = at(h, primary(h), "Outline");
    let menu = if standalone_outline(h) {
        right(h, p)
    } else {
        move_to(h, p)
    };
    let dest = at(h, menu, "Move View to Panel");
    click(h, dest);
    let r = panel(h);
    assert!(tabs(h, r).iter().any(|name| name == "outline"));
    assert!(shown(h, r, EMPTY_OUTLINE) && !shown(h, primary(h), "Outline"));
}

fn return_outline(h: &mut Desktop) {
    let p = at(h, panel(h), "Outline");
    choose(h, p, "Primary Side Bar");
    assert!(!shown(h, panel(h), "Outline"));
}

#[test]
fn outline_panel_entry_round_trip() {
    let (_f, mut h) = window();
    move_outline_to_panel(&mut h);
    // Moving back to Explorer is distinct from creating a standalone side bar entry.
    run(&mut h, CommandId("workbench.action.moveView"));
    for query in ["Outline", "Explorer"] {
        h.type_text(query);
        h.settle();
        h.key(cpui::Key::Enter);
        h.settle();
    }
    assert!(!h.app.quick_input_open);
    let r = primary(&h);
    assert!(
        shown(&h, r, "visible.txt") && shown(&h, r, "Outline") && !shown(&h, panel(&h), "Outline")
    );
}

#[test]
fn outline_is_last_panel_tab() {
    let (_f, mut h) = window();
    move_outline_to_panel(&mut h);
    let actual = tabs(&h, panel(&h));
    assert!(
        actual.last().is_some_and(|s| s == "outline"),
        "The new Outline tab should be last in the panel, saw {actual:?}"
    );
}

#[test]
fn panel_to_secondary_keeps_problems_active() {
    let (_f, mut h) = window();
    problems(&mut h);
    let expected = tabs(&h, panel(&h));
    assert!(expected.contains(&"problems".to_owned()));
    run(
        &mut h,
        CommandId("workbench.action.movePanelToSecondarySideBar"),
    );
    let moved = h.app.last_layout.secondary_side_bar_rect;
    let actual = moved.map(|r| tabs(&h, r)).unwrap_or_default();
    assert!(
        actual == expected
            && h.app.last_layout.panel_rect.is_none()
            && shown(
                &h,
                secondary(&h),
                "No problems have been detected in the workspace."
            ),
        "Move Panel to Secondary Side Bar should transfer all tabs and keep Problems visible, got {actual:?}"
    );
    run(
        &mut h,
        CommandId("workbench.action.moveSecondarySideBarToPanel"),
    );
    assert_eq!(tabs(&h, panel(&h)), expected);
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_activity_drag_to_secondary_title() {
    let (_f, mut h) = window();
    run(&mut h, CommandId::TOGGLE_AUXILIARY_BAR);
    let from = activity(&h, "files");
    let r = secondary(&h);
    assert!(shown(&h, primary(&h), "visible.txt") && !shown(&h, r, "Explorer"));
    drag(&mut h, from, (center(r).0, r.y + 17.));
    assert!(
        shown(&h, secondary(&h), "visible.txt") && !shown(&h, bar(&h), &icon("files")),
        "[RK-9606] Dragging Explorer to the secondary title should show its file there and remove the activity item"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_returns_from_secondary_by_drag() {
    let (_f, mut h) = window();
    let p = activity(&h, "files");
    choose(&mut h, p, "Secondary Side Bar");
    let r = secondary(&h);
    assert!(shown(&h, r, "visible.txt"));
    let from = at(&h, r, "Explorer");
    let to = activity(&h, "search");
    drag(&mut h, from, to);
    assert!(
        shown(&h, primary(&h), "visible.txt")
            && shown(&h, bar(&h), &icon("files"))
            && !h
                .app
                .last_layout
                .secondary_side_bar_rect
                .is_some_and(|aux| shown(&h, aux, "Explorer")),
        "[RK-9607] Dropping the secondary Explorer tab on the Search activity icon did not return Explorer to the primary side bar"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_activity_move_menu_destinations() {
    let (_f, mut h) = window();
    let p = activity(&h, "files");
    let menu = move_to(&mut h, p);
    let choices = move_entries(&h, menu);
    assert!(
        choices == ["Secondary Side Bar", "Panel"],
        "[RK-9608] The default Explorer Move To menu should offer only Secondary Side Bar and Panel, got {choices:?}"
    );
}

fn explorer_to_panel(h: &mut Desktop) {
    let p = activity(h, "files");
    let root = right(h, p);
    assert!(!shown(h, root, "Reset Location"));
    let menu = destinations(h, root);
    let dest = at(h, menu, "Panel");
    click(h, dest);
    h.leave();
    h.settle();
    let r = panel(h);
    assert!(shown(h, r, "visible.txt") && tabs(h, r).iter().any(|name| name == "explorer"));
    assert!(!shown(h, bar(h), &icon("files")));
}

#[test]
fn explorer_context_menu_activates_panel() {
    let (_f, mut h) = window();
    explorer_to_panel(&mut h);
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_panel_tab_move_menu_destinations() {
    let (_f, mut h) = window();
    explorer_to_panel(&mut h);
    let tab = at(&h, panel(&h), "Explorer");
    let menu = move_to(&mut h, tab);
    let choices = move_entries(&h, menu);
    assert!(
        choices == ["Primary Side Bar", "Secondary Side Bar"],
        "[RK-9610] The Explorer panel tab Move To menu should show just the two side bars, got {choices:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_tab_reset_location() {
    let (_f, mut h) = window();
    explorer_to_panel(&mut h);
    let tab = at(&h, panel(&h), "Explorer");
    let menu = right(&mut h, tab);
    let reset = find(&h, menu, "Reset Location");
    assert!(
        reset.is_some(),
        "[RK-9609] The relocated Explorer panel tab does not offer Reset Location in its context menu"
    );
    click(&mut h, center(reset.unwrap()));
    assert!(shown(&h, primary(&h), "visible.txt"));
}

#[test]
fn source_control_location_follows_user_session() {
    let (f, mut h) = window();
    let from = activity(&h, "source-control");
    choose(&mut h, from, "Secondary Side Bar");
    let aux = secondary(&h);
    assert!(shown(&h, aux, "Source Control") && shown(&h, aux, "Commit"));
    h.app.save_session_now().unwrap();
    drop(h);
    let mut h = start(&f, "session.jsonc");
    assert!(shown(&h, secondary(&h), "Commit"));
    shortcut(&mut h, "ctrl-shift-g");
    assert!(shown(&h, secondary(&h), "Source Control") && shown(&h, secondary(&h), "Commit"));
    drop(h);
    let mut clean = start(&f, "fresh.jsonc");
    shortcut(&mut clean, "ctrl-shift-g");
    assert!(
        shown(&clean, primary(&clean), "Source Control")
            && shown(&clean, primary(&clean), "Commit")
    );
}

#[test]
fn secondary_to_panel_returns_problems() {
    let (_f, mut h) = window();
    problems(&mut h);
    let expected = tabs(&h, panel(&h));
    let p = at(&h, panel(&h), "Problems");
    choose(&mut h, p, "Secondary Side Bar");
    let r = secondary(&h);
    assert!(
        shown(&h, r, "Problems")
            && shown(&h, r, "No problems have been detected in the workspace.")
    );
    assert!(!shown(&h, panel(&h), "Problems"));
    run(
        &mut h,
        CommandId("workbench.action.moveSecondarySideBarToPanel"),
    );
    let actual = tabs(&h, panel(&h));
    assert!(
        actual == expected,
        "Moving the secondary side bar back to the panel should restore the Problems tab in its previous order, saw {actual:?}"
    );
}

fn standalone_outline(h: &Desktop) -> bool {
    let r = primary(h);
    shown(h, r, "Outline") && shown(h, r, EMPTY_OUTLINE) && !shown(h, r, "visible.txt")
}

#[test]
fn standalone_outline_active_in_reopened_primary() {
    let (f, mut h) = window();
    move_outline_to_panel(&mut h);
    return_outline(&mut h);
    assert!(standalone_outline(&h));
    h.app.save_session_now().unwrap();
    drop(h);
    let mut h = start(&f, "session.jsonc");
    assert!(standalone_outline(&h));
    move_outline_to_panel(&mut h);
    h.app.save_session_now().unwrap();
    drop(h);
    let h = start(&f, "session.jsonc");
    let r = primary(&h);
    assert!(shown(&h, r, "Explorer") && shown(&h, r, "visible.txt") && !shown(&h, r, "Outline"));
    assert!(shown(&h, panel(&h), "Outline") && shown(&h, panel(&h), EMPTY_OUTLINE));
}
