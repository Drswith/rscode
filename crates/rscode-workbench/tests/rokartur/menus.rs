use super::support::{center, classic, label, sample};
use cpui::Key;
use rscode_workbench::{
    ShellMode,
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_rect, active_submenu_rect},
};
use std::time::Duration;

#[test]
fn the_pointer_switches_between_open_menus() {
    let mut h = classic();
    let titles = h.app.menubar_state.last_top_rects;
    h.click_at(center(titles[0]));
    h.settle();
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(0));
    for (index, name) in [
        (3, "Appearance"),
        (1, "Undo"),
        (0, "Open Recent"),
        (3, "Editor Layout"),
    ] {
        h.move_to(center(titles[index]));
        h.settle();
        assert_eq!(h.app.menubar_state.open_menu_idx, Some(index));
        label(&h, h.app.menubar_state.last_dropdown_rect.unwrap(), name);
    }
    h.key(Key::Escape);
    h.settle();
    assert_eq!(h.app.menubar_state.open_menu_idx, None);
}

#[test]
fn keyboard_focus_skips_separators_and_disabled_items_and_loops() {
    let mut h = classic();
    h.click_at(center(h.app.menubar_state.last_top_rects[0]));
    h.settle();
    let (rows, _) = h.app.build_menubar_model().to_vsc_entries(0);
    assert!(rows.iter().any(|e| matches!(e, VscMenuEntry::Separator)));
    assert!(
        rows.iter()
            .any(|e| matches!(e, VscMenuEntry::Item { disabled: true, .. }))
    );
    let enabled: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match row {
            VscMenuEntry::Item {
                disabled: false, ..
            }
            | VscMenuEntry::Submenu {
                disabled: false, ..
            } => Some(i),
            _ => None,
        })
        .collect();
    assert!(enabled.len() >= 2);
    assert_eq!(h.app.menubar_state.dropdown_focused_idx, enabled[0]);
    for &next in enabled.iter().skip(1).chain([&enabled[0]]) {
        h.key(Key::Down);
        assert_eq!(h.app.menubar_state.dropdown_focused_idx, next);
    }
    for &previous in enabled.iter().rev() {
        h.key(Key::Up);
        assert_eq!(h.app.menubar_state.dropdown_focused_idx, previous);
    }
    h.key(Key::Escape);
    assert_eq!(h.app.menubar_state.open_menu_idx, None);
}

#[test]
fn submenus_open_on_hover_and_keys_and_run_their_items() {
    let mut h = sample();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    let root = active_menu_rect().unwrap();
    let density = label(&h, root, "Layout Density");
    h.move_to(center(density));
    h.advance(Duration::from_millis(249));
    assert!(active_submenu_rect().is_none());
    h.advance(Duration::from_millis(1));
    h.frame();
    let child = active_submenu_rect().unwrap();
    label(&h, child, "Compact");
    for (close, open) in [(Key::Left, Key::Enter), (Key::Escape, Key::Right)] {
        h.key(close);
        h.frame();
        assert!(active_submenu_rect().is_none());
        assert_eq!(active_menu_rect(), Some(root));
        h.key(open);
        h.frame();
        assert_eq!(active_submenu_rect(), Some(child));
    }
    assert_eq!(h.app.shell_metrics().mode, ShellMode::ModernDefault);
    h.key(Key::Down);
    h.key(Key::Enter);
    h.settle();
    assert!(active_menu_rect().is_none() && active_submenu_rect().is_none());
    assert_eq!(h.app.shell_metrics().mode, ShellMode::ModernCompact);
}

#[test]
fn delayed_hover_is_cancelled_by_click_or_early_departure() {
    use super::support::icon;
    use rscode_workbench::vsc_ui::active_tooltip_id;
    let mut h = sample();
    let title = h.app.last_layout.title_bar_rect.unwrap();
    let panel = center(label(&h, title, &icon("layout-panel-off")));
    h.move_to(panel);
    h.advance(Duration::from_millis(1000));
    assert!(active_tooltip_id().is_none());
    h.click_at(panel);
    h.advance(Duration::from_millis(1000));
    assert!(active_tooltip_id().is_none());
    h.move_to((500., 300.));
    h.advance(Duration::from_millis(1000));
    h.move_to(panel);
    h.advance(Duration::from_millis(1400));
    h.move_to((500., 300.));
    h.advance(Duration::from_millis(300));
    assert!(active_tooltip_id().is_none());
    h.move_to(panel);
    h.advance(Duration::from_millis(1500));
    assert!(active_tooltip_id().is_some());
}
