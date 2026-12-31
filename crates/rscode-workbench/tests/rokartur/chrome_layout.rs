//! Window chrome and panel. See rokartur_chrome.rs for attribution.
use super::{
    Desktop, Key, Rect, TITLES, active_menu_entries, active_menu_rect, center, checked, classic,
    find, icon, label, names, run, sample, settings, support,
};
use rscode_workbench::{PanelAlignment, PanelTab, SideBarLocation};

// Empty space between the command center and layout controls, in a 1024px window.
const BAR: (f32, f32) = (874., 15.);

#[test]
fn a_press_on_the_empty_title_bar_moves_the_window() {
    let mut h = classic();
    let requests = [
        h.press_at(BAR),
        h.move_to((BAR.0 - 20., BAR.1)),
        h.move_to((BAR.0 - 40., BAR.1)),
    ];
    assert_eq!(requests.iter().filter(|r| r.drag_window).count(), 1);
    assert!(!requests.iter().any(|r| r.title_bar_double_click));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_click_on_the_title_bar_of_a_frameless_linux_window_within_the_drag_threshold_does_not_move_it()
{
    let mut h = classic();
    assert!(!h.press_at(BAR).drag_window);
    assert!(
        !h.move_to((BAR.0 + 3., BAR.1 + 2.)).drag_window,
        "[RK-1628] A 3 by 2 pixel motion on the title bar should stay below the window drag threshold"
    );
    assert!(!h.release_at(BAR).drag_window);
    h.advance(std::time::Duration::from_secs(1));
    assert!(!h.press_at(BAR).drag_window);
    assert!(h.move_to((BAR.0 - 20., BAR.1)).drag_window);
}
#[test]
fn a_fast_drag_off_the_title_bar_of_a_frameless_linux_window_moves_it() {
    let mut h = classic();
    assert!(!h.press_at(BAR).drag_window);
    assert!(h.move_to((BAR.0, BAR.1 + 300.)).drag_window);
}
#[test]
fn a_press_released_off_the_title_bar_ends_the_drag() {
    let mut h = classic();
    assert!(!h.press_at(BAR).drag_window);
    assert!(!h.release_at((BAR.0, BAR.1 + 300.)).drag_window);
    h.ctx.input.down = true;
    assert!(!h.move_to((BAR.0 - 50., BAR.1 + 300.)).drag_window);
}
#[test]
#[ignore = "explicit difference suite"]
fn a_press_whose_button_was_released_unseen_ends_the_drag() {
    let mut h = classic();
    assert!(!h.press_at(BAR).drag_window);
    h.ctx.input.down = false;
    assert!(!h.move_to((BAR.0 - 20., BAR.1)).drag_window);
    h.ctx.input.down = true;
    assert!(
        !h.move_to((BAR.0 - 40., BAR.1)).drag_window,
        "[RK-1629] A move without the button held did not cancel the pending title bar drag"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_double_click_on_the_title_bar_of_a_frameless_linux_window_maximizes_it() {
    let mut h = classic();
    let events = [
        h.press_at(BAR),
        h.release_at(BAR),
        h.press_at(BAR),
        h.move_to((BAR.0 - 20., BAR.1)),
    ];
    let zoom = events
        .iter()
        .any(|r| r.title_bar_double_click || r.window_maximized == Some(true));
    let moved = events.iter().any(|r| r.drag_window);
    assert!(
        zoom && !moved,
        "[RK-1620] Expected zoom only on double click then drag, got zoom={zoom} move={moved}"
    );
}

fn resize(h: &mut Desktop, w: u32, height: u32) {
    h.resize(w, height);
    h.frame();
    h.settle();
}
fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.title_bar_rect.unwrap()
}

#[test]
fn the_command_center_is_centered_in_a_wide_window() {
    let mut h = classic();
    for width in [1920, 2560] {
        resize(&mut h, width, 800);
        let capsule = h.app.last_command_center_rect.expect("command center");
        let back = label(&h, bar(&h), &icon("arrow-left"));
        // The 14px glyph is centered in a 22px navigation button (chrome.rs).
        let left = center(back).0 - 11.;
        let middle = (left + capsule.right() + 6.) / 2.;
        assert!(
            (middle - width as f32 / 2.).abs() <= 0.5,
            "Expected toolbar midpoint within 0.5px of window center at width {width}, got {middle}"
        );
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn the_command_center_clears_the_menu_bar_in_a_narrow_window() {
    let mut h = classic();
    resize(&mut h, 760, 600);
    let capsule = h.app.last_command_center_rect;
    assert!(
        capsule.is_some(),
        "[RK-1622] Expected a command center beside the menu bar at 760px, got none"
    );
    let capsule = capsule.unwrap();
    let back = label(&h, bar(&h), &icon("arrow-left"));
    let terminal = h.app.menubar_state.last_top_rects[5];
    assert!(
        terminal.right() <= center(back).0 - 11.
            && center(back).0 + 11. <= capsule.x
            && capsule.right() <= 760.
    );
}
fn titles(h: &Desktop) -> usize {
    let visible = names(h, bar(h));
    TITLES
        .iter()
        .filter(|name| visible.iter().any(|s| s == **name))
        .count()
}
#[test]
#[ignore = "explicit difference suite"]
fn the_windows_menu_bar_overflows_before_the_command_center_and_restores_on_resize() {
    let mut h = classic();
    resize(&mut h, 1920, 600);
    assert_eq!(titles(&h), TITLES.len());
    h.click_at(center(h.app.menubar_state.last_top_rects[6]));
    h.settle();
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(6));
    h.key(Key::Escape);
    h.settle();
    resize(&mut h, 1055, 600);
    let folded = titles(&h);
    let center_visible = h.app.last_command_center_rect.is_some();
    resize(&mut h, 1920, 600);
    assert_eq!(titles(&h), TITLES.len());
    assert!(
        folded < TITLES.len() && center_visible,
        "[RK-1623] Expected overflow and command center at 1055px, got {folded} titles and center visible = {center_visible}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_windows_toggle_menu_bar_keeps_folded_help_open_after_redraw() {
    let mut h = classic();
    settings(&mut h, r#"{"window.menuBarVisibility":"toggle"}"#);
    resize(&mut h, 700, 600);
    assert_eq!(titles(&h), 0);
    support::shortcut(&mut h, "alt-h");
    for _ in 0..2 {
        let help = find(&h, bar(&h), "Help").is_some();
        let direct = h.app.menubar_state.open_menu_idx;
        let nested = h.app.menubar_state.compact_open_submenu_idx;
        assert!(
            !help && nested == Some(6),
            "[RK-1624] Expected Alt+H to open Help in overflow at 700px, got visible title = {help}, direct = {direct:?}, nested = {nested:?}"
        );
        h.frame();
    }
}

#[test]
fn with_the_side_bar_on_the_right_the_rightmost_layout_toggle_toggles_it() {
    let mut h = classic();
    settings(&mut h, r#"{"workbench.sideBar.location":"right"}"#);
    assert_eq!(h.app.side_bar_location, SideBarLocation::Right);
    if h.app.side_bar_visible {
        run(&mut h, "workbench.action.toggleSidebarVisibility");
    }
    if h.app.auxiliary_bar_visible {
        run(&mut h, "workbench.action.toggleAuxiliaryBar");
    }
    let visible = |h: &Desktop| (h.app.side_bar_visible, h.app.auxiliary_bar_visible);
    assert_eq!(visible(&h), (false, false));
    let left = |h: &Desktop| label(h, bar(h), &icon("layout-sidebar-left-off"));
    let right = label(&h, bar(&h), &icon("layout-sidebar-right-off"));
    let panel = label(&h, bar(&h), &icon("layout-panel-off"));
    assert!(left(&h).x < panel.x && panel.x < right.x);
    h.click_at(center(right));
    h.settle();
    assert_eq!(visible(&h), (true, false));
    h.click_at(center(left(&h)));
    h.settle();
    assert_eq!(visible(&h), (true, true));
    for name in ["layout-sidebar-left", "layout-sidebar-right"] {
        label(&h, bar(&h), &icon(name));
    }
}

fn context(h: &mut Desktop) -> Rect {
    h.secondary_click_at((bar(h).right() - 150., BAR.1));
    h.settle();
    active_menu_rect().expect("title context menu")
}
#[test]
fn the_title_bar_menus_toggle_the_command_center_and_the_layout_controls() {
    let (_ws, mut h) = support::workspace();
    assert!(h.app.open_file(std::path::Path::new("a.txt"), true));
    resize(&mut h, 1920, 800);
    assert!(h.app.last_command_center_rect.is_some());
    for (name, initial) in [
        ("Command Center", true),
        ("Layout Controls", true),
        ("Layout Controls", false),
        ("Command Center", false),
    ] {
        let menu = context(&mut h);
        assert_eq!(checked(&active_menu_entries(), name), Some(initial));
        h.click_at(center(label(&h, menu, name)));
        h.frame();
        h.settle();
        let shown = if name == "Command Center" {
            h.app.last_command_center_rect.is_some()
        } else {
            find(&h, bar(&h), &icon("layout-panel-off")).is_some()
        };
        assert_eq!(shown, !initial, "{name} {initial}");
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn the_editor_actions_toggle_restores_the_hidden_location() {
    let mut h = classic();
    settings(
        &mut h,
        r#"{"workbench.editor.editorActionsLocation":"titleBar"}"#,
    );
    context(&mut h);
    let shown = checked(&active_menu_entries(), "Editor Actions");
    assert!(
        shown == Some(true),
        "[RK-1625] Expected checked Editor Actions in title context for titleBar location, got {shown:?}"
    );
}

// panel.rs:1209–1226 supplies the width available to four tabs after toolbar layout.
fn tabs(width: u32, active: PanelTab) -> Vec<&'static str> {
    use rscode_workbench::vsc_ui::tabs::fitting_tabs;

    let labels = ["Problems", "Output", "Debug Console", "Terminal"];
    let widths = [100., 80., 120., 90.];
    let selected = [PanelTab::Problems, PanelTab::Output, PanelTab::DebugConsole, PanelTab::Terminal]
        .iter().position(|&tab| tab == active);
    let slots = fitting_tabs(widths.into_iter(), selected, width as f32, 44.);
    labels.into_iter().enumerate().filter_map(|(i, label)| slots.position(i).map(|_| label)).collect()
}

#[test]
fn a_390px_panel_reserves_the_toolbar_before_fitting_tabs() {
    let mut h = sample();
    h.app.panel_visible = true;
    h.app.panel_alignment = PanelAlignment::Justify;
    h.app.panel_tab = PanelTab::Problems;
    resize(&mut h, 1024, 768);
    let overhead = 1024. - h.app.last_layout.panel_rect.unwrap().w;
    resize(&mut h, 390 + overhead.round() as u32, 768);
    let mut panel = h.app.last_layout.panel_rect.unwrap();
    assert_eq!(panel.w, 390.);
    panel.h = 40.;
    let more = label(&h, panel, &icon("ellipsis"));
    assert!(find(&h, panel, "Terminal").is_none());
    h.click_at(center(more));
    h.frame();
    let menu = active_menu_rect().unwrap();
    assert!(find(&h, menu, "Terminal").is_some());
    assert_eq!(checked(&active_menu_entries(), "Problems"), Some(true));
    h.click_at(center(label(&h, menu, "Terminal")));
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Terminal);
}

#[test]
fn every_tab_shows_when_they_fit() {
    assert_eq!(
        tabs(390, PanelTab::Problems),
        ["Problems", "Output", "Debug Console", "Terminal"]
    );
}
#[test]
fn the_tail_overflows_with_room_for_the_overflow_action() {
    let visible = tabs(300, PanelTab::Problems);
    assert!(
        visible == ["Problems", "Output"],
        "[RK-1626] Expected Problems and Output in 300px with Problems active, got {visible:?}"
    );
}
#[test]
fn the_active_tab_stays_and_the_one_before_it_goes() {
    let visible = tabs(300, PanelTab::Terminal);
    assert!(
        visible == ["Problems", "Terminal"],
        "[RK-1627] Expected Problems and Terminal in 300px with Terminal active, got {visible:?}"
    );
}
// Exercise the public Cmd-click route into the title-path menu.
#[test]
#[ignore = "explicit difference suite"]
fn the_title_menu_reveals_each_folder_of_the_file_from_the_file_up() {
    let (ws, mut h) = support::workspace();
    assert!(h.app.open_file(std::path::Path::new("a.txt"), false));
    resize(&mut h, 1920, 800);
    h.hold_command(true);
    h.click_at(center(h.app.last_command_center_rect.unwrap()));
    h.hold_command(false);
    h.settle();
    let entries = active_menu_entries();
    let path = entries
        .iter()
        .take_while(|e| !matches!(e, super::VscMenuEntry::Separator))
        .filter_map(|e| {
            if let super::VscMenuEntry::Item { label, .. } = e {
                Some(label.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let file = ws.0.join("a.txt");
    let ancestors = file
        .ancestors()
        .map(|p| p.file_name().and_then(|s| s.to_str()).unwrap_or("/"))
        .collect::<Vec<_>>();
    assert!(
        path == ancestors,
        "[RK-1621] Cmd-click should reveal the file followed by its ancestor directories, got {} path entries and Quick Open = {}",
        path.len(),
        h.app.quick_input_open
    );
}

#[test]
fn the_title_inherits_the_cards_radius() {
    let mut h = sample();
    h.app.panel_visible = true;
    h.app.auxiliary_bar_visible = true;
    resize(&mut h, 1600, 800);
    let m = h.app.shell_metrics();
    let bounds = h.app.last_layout;
    let snap = h.snapshot();
    for r in [
        bounds.panel_rect.unwrap(),
        bounds.secondary_side_bar_rect.unwrap(),
    ] {
        // These two parts both use apply_card_style on the container around the title.
        let base = cpui::Style::column().w(r.w).h(r.h);
        let corners = m
            .apply_card_style(base, cpui::Color::hex(0x101010), cpui::Color::hex(0x606060))
            .radius;
        assert_eq!((corners.top_left, corners.top_right), (8., 8.));
        let row = r.y as usize * snap.width as usize;
        let edge = &snap.pixels[row + r.x as usize..row + r.right() as usize];
        // Both tips should be clipped away from the straight part of the top border.
        assert_ne!(edge[0], edge[10]);
        assert_ne!(edge[edge.len() - 1], edge[edge.len() - 11]);
    }
}
