//! Full WorkbenchApp behavior ports from rokartur/rscode edb1012d.
//! scripts/rokartur/behavior.py verifies the source and local case names offline.

#[path = "rokartur/parts.rs"]
mod parts;
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/tab_bar.rs"]
mod tab_bar;
#[path = "rokartur/tab_fixture.rs"]
mod tab_fixture;
#[path = "rokartur/terminal_fixture.rs"]
mod terminal_fixture;
#[path = "rokartur/terminal_tabs.rs"]
mod terminal_tabs;
#[path = "rokartur/theming.rs"]
mod theming;
use cpui_test::Role;
use support::{Desktop, center, desktop, label, sample};

use rscode_workbench::WorkbenchApp;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};
use rscode_workspace::Platform;

#[path = "rokartur/editing.rs"]
mod editing;
#[path = "rokartur/explorer.rs"]
mod explorer;
#[path = "rokartur/groups.rs"]
mod groups;
#[path = "rokartur/input.rs"]
mod input;
#[path = "rokartur/layout.rs"]
mod layout;
#[path = "rokartur/menus.rs"]
mod menus;
#[path = "rokartur/search.rs"]
mod search;
#[path = "rokartur/terminal.rs"]
mod terminal;
#[path = "rokartur/views.rs"]
mod views;

fn menu_click(h: &mut Desktop, name: &str) {
    let item = label(h, active_menu_rect().expect("menu open"), name);
    h.click_at(center(item));
    h.settle();
    assert!(active_menu_rect().is_none(), "{name} did not dismiss menu");
}

#[test]
fn status_bar_context_menu_hides_an_entry_and_shows_it_again() {
    use rscode_workbench::status_bar::{StatusBarItemId, status_bar_item_visibility};

    let mut h = sample();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let checked = |name: &str| {
        active_menu_entries()
            .into_iter()
            .find_map(|entry| match entry {
                VscMenuEntry::Item {
                    label,
                    checked,
                    disabled: false,
                    ..
                } if label == name => Some(checked),
                _ => None,
            })
    };
    for (item, text, title, other) in [
        (
            StatusBarItemId::EditorEncoding,
            "UTF-8",
            "Editor Encoding",
            "LF",
        ),
        (
            StatusBarItemId::EditorEndOfLine,
            "LF",
            "Editor End of Line",
            "UTF-8",
        ),
    ] {
        let before = label(&h, bar, text);
        h.secondary_click_at(center(before));
        h.settle();
        assert_eq!(checked("Hide Status Bar"), Some(false));
        assert_eq!(checked(title), Some(true));
        menu_click(&mut h, &format!("Hide '{title}'"));
        assert!(!status_bar_item_visibility().is_visible(item));
        assert!(h.find(Role::Label, text).is_none());

        h.secondary_click_at(center(label(&h, bar, other)));
        h.settle();
        assert_eq!(checked(title), Some(false));
        assert_eq!(checked("Problems"), Some(true));
        assert_eq!(checked("Notifications"), Some(true));
        assert_eq!(checked(&format!("Hide '{title}'")), None);
        menu_click(&mut h, title);
        assert!(status_bar_item_visibility().is_visible(item));
        assert_eq!(label(&h, bar, text), before);
    }
}

#[test]
fn status_bar_items_stay_in_place_when_the_window_loses_focus() {
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.apply_settings_jsonc(
        Some(
            r##"{
        "workbench.experimental.modernUI": true,
        "workbench.colorCustomizations": {
            "modernUI.shellBackground": "#0d1117",
            "modernUI.inactiveShellBackground": "#010409",
            "statusBar.background": "#0d1117"
        }
    }"##,
        ),
        None,
    )
    .unwrap();
    let mut h = desktop(app);
    let positions = |h: &Desktop| {
        let bar = h.app.last_layout.status_bar_rect.unwrap();
        h.all(Role::Label)
            .into_iter()
            .filter(|e| bar.contains(e.center().0, e.center().1))
            .map(|e| (e.name().unwrap().to_owned(), e.rect()))
            .collect::<Vec<_>>()
    };
    let active = positions(&h);
    assert!(!active.is_empty());
    for focused in [false, true] {
        h.ctx.set_window_focused(focused);
        h.frame();
        h.settle();
        assert_eq!(positions(&h), active);
    }
}
