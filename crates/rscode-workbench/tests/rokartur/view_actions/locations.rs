use super::{
    configure,
    support::{Desktop, center, icon, label, sample, workspace},
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::{
    ExtensionTreeView, ViewContainerId as View, ViewSlot as Slot,
    vsc_ui::{
        active_tooltip_id,
        floating_menu::{VscMenuEntry, active_menu_entries},
    },
};
use rscode_workspace::CommandId;
use std::time::Duration;
type Point = (f32, f32);

fn find(h: &Desktop, area: Rect, name: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            area.contains(e.center().0, e.center().1)
                && e.name().is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
        .map(|e| e.rect())
}
fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}
fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.activity_bar_rect.unwrap()
}
fn glyph(h: &Desktop, name: &str) -> Point {
    center(label(h, bar(h), &icon(name)))
}
fn header(h: &Desktop, name: &str) -> Point {
    center(find(h, side(h), name).unwrap())
}
fn tab(h: &Desktop, name: &str) -> Point {
    center(find(h, panel(h), name).unwrap_or_else(|| panic!("missing panel tab {name}")))
}
fn show(h: &mut Desktop, command: CommandId) {
    h.app.execute_command(command);
    h.settle();
}
fn start(h: &mut Desktop, p: Point) {
    h.move_to(p);
    h.press_at(p);
    h.frame();
    h.move_to((p.0 + 10., p.1));
    h.frame();
}
fn drag(h: &mut Desktop, from: Point, to: Point) {
    start(h, from);
    h.move_to(to);
    h.frame();
    h.release_at(to);
    h.settle();
}
fn strip(h: &Desktop, area: Rect) -> Vec<u32> {
    let s = h.snapshot();
    let mut ink = vec![];
    for y in area.y as usize..area.bottom() as usize {
        let at = y * s.width as usize;
        ink.extend_from_slice(&s.pixels[at + area.x as usize..at + area.right() as usize]);
    }
    ink
}
fn top(h: &mut Desktop) {
    configure(h, r#"{"workbench.activityBar.location":"top"}"#);
}
fn activate(h: &mut Desktop, v: View, slot: Slot) {
    h.app.move_view_to_slot(v.clone(), slot);
    h.settle();
    assert_eq!(h.app.view_containers.slot_of(&v), slot);
}

#[test]
fn problems_moved_into_the_explorer_leaves_the_panel_and_opens_there() {
    let mut h = sample();
    activate(&mut h, View::Problems, Slot::PrimarySideBar);
    assert!(!h.app.view_containers.panel.contains(&View::Problems));
    assert_eq!(h.app.view_containers.primary.last(), Some(&View::Problems));
    show(&mut h, CommandId::VIEW_EXPLORER);
    show(&mut h, CommandId::VIEW_PROBLEMS);
    assert!(h.app.side_bar_visible);
    assert_eq!(
        h.app.view_containers.active_view(Slot::PrimarySideBar),
        Some(&View::Problems)
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn search_moved_into_the_explorer_is_one_of_its_panes_and_leaves_the_activity_bar() {
    let (_ws, mut h) = workspace();
    let from = glyph(&h, "search");
    let target = header(&h, "Timeline");
    drag(&mut h, from, (target.0, target.1 + 4.));
    let still_visible = find(&h, bar(&h), &icon("search")).is_some();
    let pane = find(&h, side(&h), "Search").is_some();
    assert!(
        !still_visible && pane,
        "[RK-3900] Search should become a pane under Timeline and leave the activity bar, got activity={still_visible}, pane={pane}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn outline_moved_into_problems_lies_beside_it_in_the_bottom_panel() {
    let (_ws, mut h) = workspace();
    show(&mut h, CommandId::VIEW_PROBLEMS);
    let from = header(&h, "Outline");
    let p = panel(&h);
    drag(&mut h, from, (p.x + 20., p.y + p.h * 0.5));
    let body = Rect::new(p.x, p.y + 35., p.w, p.h - 35.);
    let pair = [find(&h, body, "Outline"), find(&h, body, "Problems")];
    let adjacent = matches!(pair,[Some(a),Some(b)] if a.y==b.y && a.right()<=b.x);
    assert!(
        adjacent,
        "[RK-3901] Dropping Outline onto Problems should show two horizontally adjacent pane headers, the bottom panel has no such pair"
    );
}

#[test]
fn a_composite_drop_leaves_no_hover_under_the_pointer() {
    let mut h = sample();
    show(&mut h, CommandId::VIEW_PROBLEMS);
    let from = glyph(&h, "search");
    let target = tab(&h, "Output");
    drag(&mut h, from, target);
    h.advance(Duration::from_millis(1500));
    h.frame();
    let shown = active_tooltip_id().is_some();
    assert!(!shown);
}

#[test]
#[ignore = "explicit difference suite"]
fn an_activity_item_drags_as_its_icon() {
    let mut h = sample();
    let from = glyph(&h, "files");
    // A 36px drag image centered 10px to the right must add ink beyond
    // the original icon. Compare against stationary hover at the same point.
    let point = (from.0 + 10., from.1);
    let region = Rect::new(from.0 + 13., from.1 - 18., 15., 36.);
    h.move_to(point);
    h.settle();
    let stationary = strip(&h, region);
    start(&mut h, from);
    let moving = strip(&h, region);
    h.release_at(point);
    assert!(
        moving != stationary,
        "[RK-3903] Moving Explorer 10px should draw a 36px drag icon, no ink appeared beyond the stationary glyph"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_compact_activity_bar_tabs_have_the_item_menu_and_drag() {
    let mut h = sample();
    top(&mut h);
    let search = glyph(&h, "search");
    h.secondary_click_at(search);
    h.settle();
    let hide = active_menu_entries()
        .iter()
        .any(|e| matches!(e,VscMenuEntry::Item{label,..} if label=="Hide 'Search'"));
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(
        hide,
        "[RK-3904] The top activity bar menu for Search should contain Hide 'Search', the item is missing"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn compact_activity_tabs_are_36_pixels_apart() {
    let mut h = sample();
    top(&mut h);
    let r = bar(&h);
    let explorer = glyph(&h, "files");
    let search = glyph(&h, "search");
    let pitch = search.0 - explorer.0;
    assert!(
        r.h == 32. && pitch == 36. && explorer.1 == search.1,
        "[RK-3905] Top activities should form a 32px row with 36px spacing, got height {} and pitch {pitch}",
        r.h
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn compact_search_drag_reorders_the_top_strip() {
    let mut h = sample();
    top(&mut h);
    let explorer = glyph(&h, "files");
    let search = glyph(&h, "search");
    drag(&mut h, search, (explorer.0 - 15., explorer.1));
    let first = &h.app.view_containers.primary[..2];
    assert!(
        first == [View::Search, View::Explorer],
        "[RK-3906] Dragging Search before Explorer on top should reorder both items, got {first:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_view_dropped_on_a_bar_item_gets_a_new_container_at_the_drop_position() {
    let (_ws, mut h) = workspace();
    let from = header(&h, "Outline");
    let target = glyph(&h, "search");
    let pitch = glyph(&h, "source-control").1 - target.1;
    drag(&mut h, from, (target.0, target.1 + 0.3 * pitch));
    let order = &h.app.view_containers.primary;
    let i = order.iter().position(|v| v == &View::Search).unwrap();
    let next = order.get(i + 1);
    assert!(
        next == Some(&View::Outline),
        "[RK-3907] Dropping Outline on the trailing half of Search should insert its container immediately afterwards, got {next:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_container_dropped_on_a_pane_merges_its_views_beside_it() {
    let (_ws, mut h) = workspace();
    show(&mut h, CommandId::VIEW_PROBLEMS);
    let from = tab(&h, "Problems");
    let target = header(&h, "Outline");
    drag(&mut h, from, (target.0, target.1 - 4.));
    let left = side(&h);
    let pair = [find(&h, left, "Problems"), find(&h, left, "Outline")];
    let merged = matches!(pair,[Some(a),Some(b)] if a.bottom()<=b.y);
    assert!(
        merged && !h.app.view_containers.panel.contains(&View::Problems),
        "[RK-3908] Dropping Problems above Outline should merge its pane into Explorer and remove its panel tab, the pair is missing"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_header_dropped_on_a_panel_view_shown_alone_moves_into_its_container() {
    let (_ws, mut h) = workspace();
    show(&mut h, CommandId::TOGGLE_OUTPUT);
    let from = header(&h, "Outline");
    let p = panel(&h);
    drag(&mut h, from, (p.x + 12., p.y + 60.));
    // Reveal Output itself so a separate Outline tab cannot satisfy the test.
    h.app.view_containers.set_active(&View::Output);
    h.app.panel_tab = rscode_workbench::PanelTab::Output;
    h.settle();
    assert_eq!(
        h.app.view_containers.active_view(Slot::Panel),
        Some(&View::Output)
    );
    let body = Rect::new(p.x, p.y + 35., p.w, p.h - 35.);
    let outline = find(&h, body, "Outline").is_some();
    assert!(
        outline,
        "[RK-3909] Dropping the Outline header onto the first half of Output should insert an Outline pane inside Output, none appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_container_dropped_on_a_pane_puts_its_first_active_view_there() {
    let (_ws, mut h) = workspace();
    show(&mut h, CommandId::TOGGLE_OUTPUT);
    let from = glyph(&h, "source-control");
    let p = panel(&h);
    drag(&mut h, from, (p.x + 12., p.y + 60.));
    let body = Rect::new(p.x, p.y + 35., p.w, p.h - 35.);
    let changes = find(&h, body, "Source Control: Changes");
    assert!(
        changes.is_some(),
        "[RK-3910] Dropping Source Control onto Output without a repository should insert Source Control: Changes, the pane title is missing"
    );
}

#[test]
fn a_pane_drop_overlay_goes_when_the_drag_leaves_the_pane() {
    let (_ws, mut h) = workspace();
    let from = header(&h, "Outline");
    let to = header(&h, "Timeline");
    let r = side(&h);
    let strip_area = Rect::new(r.x + r.w * 0.65, to.1 - 7., r.w * 0.18, 14.);
    let outside = (600., to.1);
    h.move_to(to);
    h.frame();
    let hover = strip(&h, strip_area);
    start(&mut h, from);
    h.move_to(outside);
    h.frame();
    let before = strip(&h, strip_area);
    h.move_to(to);
    h.frame();
    let overlay = strip(&h, strip_area);
    h.move_to(outside);
    h.frame();
    let left = strip(&h, strip_area);
    h.release_at(outside);
    assert!(
        hover != overlay && before != overlay && before == left,
        "Timeline should show a distinct drop overlay only while targeted, observed distinct={} and cleared={}",
        hover != overlay && before != overlay,
        before == left
    );
}

fn secondary(h: &mut Desktop) {
    activate(h, View::Preview, Slot::PrimarySideBar);
    activate(h, View::Problems, Slot::SecondarySideBar);
    assert_eq!(h.app.view_containers.secondary, [View::Problems]);
}
#[test]
#[ignore = "explicit difference suite"]
fn the_secondary_side_bar_shows_icons_over_a_title_with_the_activity_bar_on_top() {
    let mut h = sample();
    top(&mut h);
    secondary(&mut h);
    let r = h.app.last_layout.secondary_side_bar_rect.unwrap();
    let title = find(&h, r, "Problems").unwrap();
    let y = title.y - r.y;
    assert!(
        y >= 32.,
        "[RK-3912] With top activities the secondary Problems title should sit below a 32px icon row, its title starts at y={y}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn auto_hide_hides_the_secondary_side_bar_tabs_with_one_container() {
    let mut h = sample();
    secondary(&mut h);
    let r = h.app.last_layout.secondary_side_bar_rect.unwrap();
    let first = Rect::new(r.x, r.y, r.w, 35.);
    assert!(find(&h, first, "Problems").is_some());
    let before = strip(&h, first);
    configure(&mut h, r#"{"workbench.activityBar.autoHide":true}"#);
    let after = strip(&h, first);
    assert!(
        before != after,
        "[RK-3913] Auto-hide should replace the lone secondary tab with a title, the entire tab row remained unchanged"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_header_dragged_over_a_bar_item_shows_the_insert_line_on_its_side() {
    let (_ws, mut h) = workspace();
    let start_pos = header(&h, "Outline");
    let item = glyph(&h, "source-control");
    let r = bar(&h);
    let pitch = item.1 - glyph(&h, "search").1;
    let upper = Rect::new(r.x, item.1 - pitch / 2., r.w, 2.);
    let original = strip(&h, upper);
    start(&mut h, start_pos);
    h.move_to((item.0, item.1 - pitch / 4.));
    h.frame();
    let changed = strip(&h, upper);
    h.release_at(start_pos);
    assert!(
        changed != original,
        "[RK-3914] Dragging Outline into the top quarter of Source Control should paint a 2px insertion line, the strip is unchanged"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drop_on_a_tab_clears_its_delayed_open() {
    let mut h = sample();
    show(&mut h, CommandId::VIEW_PROBLEMS);
    let press = |h: &mut Desktop, from: Point, to: Point| {
        h.press_at(from);
        h.move_to((from.0 + 6., from.1));
        h.move_to(to);
        h.advance(Duration::from_millis(500));
        h.frame();
    };
    let p = tab(&h, "Problems");
    let out = tab(&h, "Output");
    press(&mut h, p, out);
    h.release_at(out);
    h.settle();
    let out = tab(&h, "Output");
    press(&mut h, out, out);
    let first = h.app.view_containers.active_panel.clone();
    h.advance(Duration::from_millis(400));
    h.frame();
    let second = h.app.view_containers.active_panel.clone();
    h.release_at(out);
    assert!(
        first == View::Problems && second == View::Output,
        "[RK-3915] Fresh Output hover should keep Problems at 500ms then activate Output at 900ms, got {first:?} then {second:?}"
    );
}

fn register(h: &mut Desktop, entries: &[(&str, &str)]) {
    for (id, name) in entries {
        h.app.ext_ui_mut().tree_views.push(ExtensionTreeView {
            plugin_id: "fixture.port".into(),
            view_id: (*id).into(),
            header: (*name).into(),
            rows: vec![],
            collapsed: false,
        });
    }
    h.app.view_containers.sync_extension_trees(
        &entries
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .collect::<Vec<_>>(),
    );
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn the_compact_activity_bar_overflows_into_the_additional_views_menu() {
    let mut h = sample();
    top(&mut h);
    register(
        &mut h,
        &[("test.todos", "TODOs"), ("test.containers", "Containers")],
    );
    h.app.side_bar_width = 180.;
    h.settle();
    let r = bar(&h);
    let more = find(&h, r, &icon("more"));
    assert!(
        more.is_some(),
        "[RK-3917] A 180px top strip with two contributed views should expose Additional Views, the overflow glyph is missing"
    );
}

#[test]
fn a_view_alone_in_a_new_side_bar_entry_is_not_offered_another_one() {
    let (_ws, mut h) = workspace();
    // Rehome Timeline to the same slot after moving it out and back.
    activate(&mut h, View::Timeline, Slot::Panel);
    activate(&mut h, View::Timeline, Slot::PrimarySideBar);
    assert_eq!(h.app.view_containers.container_of(&View::Timeline), &View::Timeline);
    show(&mut h, CommandId("workbench.action.moveView"));
    h.type_text("Timeline");
    h.settle();
    h.key(cpui::Key::Enter);
    h.settle();
    let destinations = h.app.quick_input_items();
    let labels: Vec<_> = destinations.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(&labels[..6], &[
        "New Panel Entry", "New Secondary Side Bar Entry", "Explorer",
        "Search", "Source Control", "Run and Debug",
    ]);
    assert_eq!(destinations[2].inline_group, Some("Side Bar"));
    assert!(destinations.iter().any(|item| item.label == "Problems" && item.inline_group == Some("Panel")));
    assert!(!labels.contains(&"New Side Bar Entry") && !labels.contains(&"Testing"));

    // Only a move into Explorer restores the Timeline header to the folder stack.
    h.type_text("Explorer");
    h.settle();
    h.key(cpui::Key::Enter);
    h.settle();
    assert_eq!(h.app.view_containers.container_of(&View::Timeline), &View::Explorer);
    let at = header(&h, "Timeline");
    h.secondary_click_at(at);
    h.settle();
    let choices: Vec<_> = active_menu_entries()
        .into_iter()
        .find_map(|entry| match entry {
            VscMenuEntry::Submenu { label, children, disabled: false } if label == "Move To" => Some(children),
            _ => None,
        })
        .expect("Timeline offers view relocation")
        .into_iter()
        .filter_map(|e| match e {
            VscMenuEntry::Item {
                label, disabled, ..
            } if label.starts_with("Move View to ") => Some((label, disabled)),
            _ => None,
        })
        .collect();
    h.key(cpui::Key::Escape);
    h.settle();
    let disabled = |s: &str| choices.iter().find(|(n, _)| n == s).map(|v| v.1);
    assert_eq!(disabled("Move View to Primary Side Bar"), Some(true));
    assert_eq!(disabled("Move View to Secondary Side Bar"), Some(false));
    assert_eq!(disabled("Move View to Panel"), Some(false));
}
