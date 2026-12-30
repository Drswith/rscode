//! Full-workbench pointer paths for the panel, without test-only state changes.
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_theme::VsCodeIconTheme;
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::{active_tooltip_id, floating_menu::active_menu_rect},
};
use rscode_workspace::Platform;
use std::time::Duration;

#[test]
fn new_terminals_in_a_folder_own_exactly_the_requested_rows() {
    use rscode_workspace::CommandId;
    let mut app = WorkbenchApp::with_platform(vec![env!("CARGO_MANIFEST_DIR").into()], Platform::MacOs);
    assert!(app.terminals().is_empty());
    for count in 1..=2 {
        app.execute_command(CommandId::TERMINAL_NEW);
        assert_eq!(app.terminals().len(), count);
    }
}

fn panel() -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h.shortcut(Shortcut::parse("ctrl-`").unwrap());
    h.settle();
    assert!(h.app.last_layout.panel_rect.is_some());
    h
}

fn icon(h: &Harness<WorkbenchApp>, name: &str) -> (f32, f32) {
    let icon = VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char(name)
        .unwrap()
        .to_string();
    let panel = h.app.last_layout.panel_rect.unwrap();
    h.all(Role::Label)
        .iter()
        .find(|e| {
            let (x, y) = e.center();
            e.name() == Some(icon.as_str()) && panel.contains(x, y) && y < panel.y + 34.
        })
        .unwrap_or_else(|| panic!("missing {name}"))
        .center()
}

fn move_to(h: &mut Harness<WorkbenchApp>, point: (f32, f32)) {
    h.move_to(point);
    h.advance(Duration::from_millis(1600));
    h.frame();
}

#[test]
fn combo_primary_and_chevron_own_adjacent_hits_and_different_actions() {
    let mut h = panel();
    let (x, y) = icon(&h, "add");
    let seam = x.round() + 8.;
    move_to(&mut h, (seam - 1., y));
    let new = active_tooltip_id().expect("primary hover");
    move_to(&mut h, (seam, y));
    let list = active_tooltip_id().expect("profile hover");
    assert_ne!(new, list);
    h.click_at((seam, y));
    h.settle();
    assert!(active_menu_rect().is_some());
    assert!(h.find(Role::Label, "Configure Terminal Settings").is_some());
    assert!(!h.app.quick_input_open);
    let count = h.app.terminals().len();
    h.click(Role::Label, "Split Terminal");
    h.settle();
    assert_eq!(h.app.terminals().len(), count + 1);
    assert_eq!(h.app.last_terminal_pane_count(), 2);
}

#[test]
fn panel_text_and_console_actions_route_by_surface() {
    let mut h = panel();
    for (tab, expected) in [
        ("Output", "Clear Output"),
        ("Debug Console", "Clear Console"),
    ] {
        h.click(Role::Label, tab);
        h.settle();
        let rect = h.app.last_layout.panel_rect.unwrap();
        h.secondary_click_at((rect.x + rect.w / 2., rect.y + rect.h / 2.));
        h.settle();
        assert!(
            h.find(Role::Label, expected).is_some(),
            "{tab} should include {expected}"
        );
        h.key(Key::Escape);
        h.settle();
        assert!(active_menu_rect().is_none());
    }
}

#[test]
fn problems_filter_owns_the_input_suffix_and_mode_switches() {
    let mut h = panel();
    h.click(Role::Label, "Problems");
    h.settle();
    h.click_at(icon(&h, "filter"));
    h.settle();
    for label in [
        "Show Errors",
        "Show Warnings",
        "Show Infos",
        "Show Active File Only",
        "Show Excluded Files",
    ] {
        assert!(h.find(Role::Label, label).is_some(), "missing {label}");
    }
    h.click(Role::Label, "Show Errors");
    h.settle();
    assert!(active_menu_rect().is_none());
    h.click_at(icon(&h, "list-flat"));
    h.settle();
    h.click_at(icon(&h, "list-tree"));
    h.settle();
    icon(&h, "list-flat");
}

#[test]
fn panel_badge_toggle_belongs_to_the_invoking_tab() {
    let mut h = panel();
    for (label, expect) in [
        ("Output", "Hide Badge"),
        ("Terminal", "Hide Badge"),
        ("Output", "Show Badge"),
    ] {
        let panel = h.app.last_layout.panel_rect.unwrap();
        let p = h
            .all(Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some(label)
                    && panel.contains(e.center().0, e.center().1)
                    && e.center().1 < panel.y + 34.
            })
            .unwrap()
            .center();
        h.secondary_click_at(p);
        h.settle();
        let item = h.find(Role::Label, expect).expect("badge menu command");
        h.click_at(item.center());
        h.settle();
        assert!(active_menu_rect().is_none());
    }
}

#[test]
fn hide_and_restore_the_whole_split_button_from_either_half() {
    let mut h = panel();
    let (x, y) = icon(&h, "add");
    h.secondary_click_at((x + 15., y));
    h.settle();
    h.click(Role::Label, "Hide 'New Terminal'");
    h.settle();
    let plus = VsCodeIconTheme::builtin()
        .codicon_char("add")
        .unwrap()
        .to_string();
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|e| e.name() != Some(&plus) || (e.center().1 - y).abs() > 2.)
    );
    h.secondary_click_at(icon(&h, "trash"));
    h.settle();
    h.click(Role::Label, "New Terminal");
    h.settle();
    assert_eq!(icon(&h, "add"), (x, y));
}

#[test]
fn terminal_overflow_shares_hidden_commands_with_the_action_bar() {
    use rscode_workbench::vsc_ui::{VscMenuEntry, floating_menu::active_menu_entries};
    let mut h = panel();
    let more = |h: &Harness<WorkbenchApp>| {
        let (max, y) = icon(h, "screen-full");
        let glyph = VsCodeIconTheme::builtin().codicon_char("ellipsis").unwrap().to_string();
        h.all(Role::Label).into_iter()
            .filter(|e| e.name() == Some(&glyph) && (e.center().1 - y).abs() < 2. && e.center().0 < max)
            .map(|e| e.center()).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
    };
    let plus = icon(&h, "add");
    let button = more(&h);
    h.secondary_click_at(button);
    h.settle();
    let rows = active_menu_entries();
    assert!(matches!(rows.first(), Some(VscMenuEntry::Item { label, disabled: true, .. }) if label == "Hide"));
    assert!(h.find(Role::Label, "Configure Keybinding").is_none());
    h.click(Role::Label, "Split Terminal");
    h.settle();
    let count = h.app.terminals().len();
    h.click_at(more(&h));
    h.settle();
    assert!(h.find(Role::Label, "Clear Terminal").is_some());
    h.click(Role::Label, "Split Terminal");
    h.settle();
    assert_eq!(h.app.terminals().len(), count + 1);
    assert_eq!(h.app.last_terminal_pane_count(), 2);
    h.secondary_click_at(more(&h));
    h.settle();
    h.click(Role::Label, "Reset Menu");
    h.settle();
    assert_eq!(more(&h), button);
    assert_eq!(icon(&h, "add"), plus);
}

#[test]
fn panel_divider_only_claims_secondary_clicks_with_a_toolbar_menu() {
    let mut h = panel();
    for tab in ["Terminal", "Problems", "Output", "Debug Console"] {
        if tab != "Terminal" {
            h.click(Role::Label, tab);
            h.settle();
        }
        let (maximize, y) = icon(&h, "screen-full");
        // The 9px divider immediately precedes the 22px maximize button.
        h.secondary_click_at((maximize - 11. - 4.5, y));
        h.settle();
        assert!(active_menu_rect().is_some(), "{tab} divider lost its context menu");
        assert_eq!(h.find(Role::Label, "Switch Output").is_some(), tab == "Output");
        h.key(Key::Escape);
        h.settle();
    }
}

#[test]
fn output_toolbar_shares_visibility_without_claiming_additional_views() {
    use rscode_workbench::vsc_ui::{VscMenuEntry, floating_menu::active_menu_entries};
    let mut h = panel();
    h.click(Role::Label, "Output");
    h.settle();
    let clear = icon(&h, "clear-all");
    let ellipsis = VsCodeIconTheme::builtin_for_appearance(true).codicon_char("ellipsis").unwrap().to_string();
    let more = h.all(Role::Label).into_iter()
        .filter(|e| e.name() == Some(&ellipsis) && (e.center().1 - clear.1).abs() < 2.)
        .map(|e| e.center())
        .collect::<Vec<_>>();
    let additional = *more.iter().find(|p| p.0 < clear.0).unwrap();
    h.secondary_click_at(additional);
    h.settle();
    assert!(active_menu_rect().is_none());
    let overflow = *more.iter().find(|p| p.0 > clear.0).unwrap();
    h.secondary_click_at(clear);
    h.settle();
    let entries = active_menu_entries();
    let rows = entries.iter().filter_map(|entry| match entry {
        VscMenuEntry::Item { label, checked, disabled, .. } => Some((label.as_str(), *checked, *disabled)),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(rows, [
        ("Configure Keybinding", false, false),
        ("Hide 'Clear Output'", false, false),
        ("Switch Output", true, false),
        ("Clear Output", true, false),
        ("Toggle Auto Scrolling", true, false),
        ("Open Output in Editor", false, false),
        ("Open Output in New Window", false, false),
    ]);
    h.click(Role::Label, "Open Output in Editor");
    h.settle();
    icon(&h, "go-to-file");
    h.secondary_click_at(overflow);
    h.settle();
    assert!(matches!(active_menu_entries().first(),
        Some(VscMenuEntry::Item { label, disabled: true, .. }) if label == "Hide"));
    h.click(Role::Label, "Reset Menu");
    h.settle();
    assert_eq!(icon(&h, "clear-all"), clear);
    h.click_at(overflow);
    h.settle();
    assert!(h.find(Role::Label, "Open Output in Editor").is_some());
    assert!(h.find(Role::Label, "Open Output in New Window").is_some());
    assert!(h.find(Role::Label, "Clear Output").is_none());
    h.key(Key::Escape);
    h.settle();
}

#[test]
fn output_context_invokes_the_command_palette() {
    let mut h = panel();
    h.click(Role::Label, "Output");
    h.settle();
    let rect = h.app.last_layout.panel_rect.unwrap();
    h.secondary_click_at((rect.x + 10., rect.y + rect.h / 2.));
    h.settle();
    assert!(active_menu_rect().is_none(), "gutter owns no editor menu");
    h.secondary_click_at((rect.x + rect.w / 2., rect.y + rect.h / 2.));
    h.settle();
    h.click(Role::Label, "Command Palette...");
    h.settle();
    assert!(active_menu_rect().is_none());
    assert!(h.app.quick_input_open);
}

#[test]
fn terminal_tab_rename_and_canvas_commands_have_distinct_targets() {
    let mut h = panel();
    h.click_at(icon(&h, "add"));
    h.settle();
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    let tab = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("shell") && e.center().0 >= pane.right() && e.center().1 > pane.y
        })
        .expect("terminal list entry")
        .center();
    h.secondary_click_at(tab);
    h.settle();
    for name in [
        "Move Terminal into Editor Area",
        "Change Icon...",
        "Rename...",
        "Toggle Size to Content Width",
    ] {
        assert!(h.find(Role::Label, name).is_some(), "{name}");
    }
    h.click(Role::Label, "Rename...");
    h.settle();
    h.shortcut(Shortcut::parse("cmd-a").unwrap());
    h.type_text("build");
    h.key(Key::Enter);
    h.settle();
    assert!(h.find(Role::Label, "build").is_some());
    let pos = (pane.x + pane.w * 0.5, pane.y + pane.h * 0.5);
    h.secondary_click_at(pos);
    h.settle();
    assert!(h.find(Role::Label, "Copy as HTML").is_some());
    assert!(h.find(Role::Label, "Rename...").is_none());
    h.click(Role::Label, "Copy as HTML");
    h.settle();
    assert!(h.app.notifications.has_unread());
}

#[test]
fn terminal_empty_list_menu_only_owns_space_below_the_rows() {
    let mut h = panel();
    h.app.new_terminal();
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let x = panel.right() - 48.;
    // multi #250 and splitTerminal #263 target the separator, not the blank list.
    h.secondary_click_at((1155., 638.));
    h.settle();
    assert!(active_menu_rect().is_none());
    h.secondary_click_at((x, panel.y + 48.));
    h.settle();
    assert!(h.find(Role::Label, "Split Terminal").is_some());
    assert!(h.find(Role::Label, "Hide Tabs").is_none());
    h.key(Key::Escape);
    h.settle();
    h.secondary_click_at((x, panel.y + 100.));
    h.settle();
    for name in ["New Terminal", "New Terminal With Profile...", "Move Tabs Left", "Hide Tabs"] {
        assert!(h.find(Role::Label, name).is_some(), "missing {name}");
    }
    h.click(Role::Label, "Hide Tabs");
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
    assert!(!h.app.terminal_settings().tabs_enabled);
    assert!(h.app.terminal_pane_snapshot(0).unwrap().last_rect.right() > x);
}
