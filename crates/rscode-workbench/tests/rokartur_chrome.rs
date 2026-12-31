//! Chrome behavior ports from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[path = "rokartur/chrome_layout.rs"]
mod layout;
#[path = "rokartur/chrome_notifications.rs"]
mod notifications;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    MenuBarVisibility, MenubarItem,
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries, active_menu_rect},
};
use rscode_workspace::CommandId;
use support::{Desktop, center, classic, icon, label, sample};

fn names(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn settings(h: &mut Desktop, json: &str) {
    h.app.apply_settings_jsonc(Some(json), None).unwrap();
    h.frame();
    h.settle();
}
fn compact() -> Desktop {
    let mut h = classic();
    settings(&mut h, r#"{"window.menuBarVisibility":"compact"}"#);
    h
}

use rscode_workbench::{MenubarModel, WorkbenchApp, menubar::MenubarSnapshotContext};
use rscode_workspace::Platform;
use std::path::Path;

const TITLES: [&str; 7] = [
    "File",
    "Edit",
    "Selection",
    "View",
    "Go",
    "Terminal",
    "Help",
];

fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.frame();
    h.settle();
}
fn empty() -> WorkbenchApp {
    // Omitting the demo data also omits the seeded terminal. Only query snapshots here.
    WorkbenchApp::with_options(vec![], Platform::MacOs, None, None, true)
}
fn item_name(e: &MenubarItem) -> &str {
    match e {
        MenubarItem::Action { label, .. } | MenubarItem::Submenu { label, .. } => label,
        MenubarItem::Separator => "-",
    }
}
fn find(h: &Desktop, area: Rect, caption: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(caption) && area.contains(e.center().0, e.center().1))
        .map(|e| e.rect())
}
fn command_state(items: &[MenubarItem], id: &str) -> Option<bool> {
    items.iter().find_map(|item| match item {
        MenubarItem::Action {
            command: Some(cmd),
            disabled,
            ..
        } if cmd.0 == id => Some(!disabled),
        _ => None,
    })
}

#[test]
#[ignore = "explicit difference suite"]
fn the_terminal_menu_lists_the_commands_the_port_has() {
    let app = empty();
    assert!(app.active_terminal().is_none());
    let model = app.build_menubar_model();
    let menu = &model.menus[5];
    assert_eq!(menu.label, "Terminal");
    let commands = menu
        .items
        .iter()
        .filter_map(|item| match item {
            MenubarItem::Action {
                command: Some(cmd), ..
            } => Some(cmd.0),
            _ => None,
        })
        .collect::<Vec<_>>();
    let expected = [
        "workbench.action.terminal.new",
        "workbench.action.terminal.split",
        "workbench.action.terminal.newInNewWindow",
        "workbench.action.terminal.runActiveFile",
        "workbench.action.terminal.runSelectedText",
    ];
    assert!(
        commands == expected,
        "[RK-1600] Terminal should list new, split, newInNewWindow, runActiveFile, runSelectedText, got {commands:?}"
    );
    for (id, enabled) in expected.into_iter().zip([true, false, false]) {
        assert_eq!(command_state(&menu.items, id), Some(enabled));
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn an_open_file_enables_save_and_revert() {
    let (_ws, mut h) = support::workspace();
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    let model = h.app.build_menubar_model();
    let file = &model.menus[0].items;
    let states = [
        "workbench.action.files.save",
        "workbench.action.files.revert",
        "saveAll",
    ]
    .map(|id| command_state(file, id));
    assert!(
        states == [Some(true), Some(true), Some(false)],
        "[RK-1601] Opening a clean file should enable Save and Revert and disable Save All, got {states:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_selection_menu_names_the_multi_cursor_modifier_it_switches_to() {
    let mut h = sample();
    let id = "workbench.action.toggleMultiCursorModifier";
    let title = |h: &Desktop| {
        h.app.build_menubar_model().menus[2]
            .items
            .iter()
            .find_map(|e| match e {
                MenubarItem::Action {
                    command: Some(cmd),
                    label,
                    ..
                } if cmd.0 == id => Some(label.clone()),
                _ => None,
            })
    };
    let before = title(&h);
    run(&mut h, id);
    let after = title(&h);
    assert!(
        before.as_deref() == Some("Switch to Cmd+Click for Multi-Cursor")
            && after.as_deref() == Some("Switch to Alt+Click for Multi-Cursor"),
        "[RK-1602] Expected Selection to switch from Cmd+Click to Alt+Click, got {before:?} then {after:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn native_menus_show_keybindings_as_key_equivalents_or_in_the_label() {
    let model = empty().build_menubar_model();
    assert_eq!(
        model
            .menus
            .iter()
            .map(|m| m.label.as_str())
            .collect::<Vec<_>>(),
        TITLES
    );
    let missing=[("s",false),("a",false),("p",true),("p",false)].into_iter().filter(|(key,shift)|!model.menus.iter().flat_map(|menu|menu.items.iter()).any(|item|matches!(item,MenubarItem::Action{key_equivalent:Some(k),..} if k.cmd&&!k.ctrl&&!k.alt&&k.shift==*shift&&k.key==*key))).collect::<Vec<_>>();
    let labels = &model.app_menu_labels;
    let app = [
        labels.about.as_str(),
        labels.hide.as_str(),
        labels.quit.as_str(),
    ];
    assert!(
        missing.is_empty() && app == ["About RSCode", "Hide RSCode", "Quit RSCode"],
        "[RK-1603] Expected About, Hide and Quit for RSCode in the Mac menu model, got {app:?}, missing (Cmd key, Shift) = {missing:?}"
    );
    let palette = item_name(&model.menus[3].items[0]);
    assert!(
        palette == "Command Palette…",
        "[RK-1603] Expected native Command Palette… with an ellipsis, got {palette:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_custom_help_menu_shows_the_update_state_before_about() {
    let model = classic().app.build_menubar_model();
    let help = model.menus[6]
        .items
        .iter()
        .map(item_name)
        .collect::<Vec<_>>();
    assert!(
        help.ends_with(&["-", "Check for Updates...", "-", "About"]),
        "[RK-1604] Expected Check for Updates between the last two separators before About, got {help:?}"
    );
}

fn recent(entries: [&str; 2]) -> Vec<String> {
    let a = empty();
    let env = a.menu_when_env();
    let model = MenubarModel::build(&MenubarSnapshotContext {
        nls: a.nls(),
        when_ctx: env.base,
        keymap: &a.keymap,
        side_bar_visible: a.side_bar_visible,
        auxiliary_bar_visible: a.auxiliary_bar_visible,
        panel_visible: a.panel_visible,
        status_bar_visible: a.status_bar_visible,
        zen_mode: a.zen_mode,
        centered_layout: a.centered_layout,
        panel_tab: a.panel_tab,
        menu_bar_visibility: a.menu_bar_visibility,
        word_wrap_on: false,
        auto_save_on: false,
        multi_root_enabled: true,
        has_active_editor: false,
        has_selection: false,
        has_workspace: false,
        leaf_count: 1,
        recent_items: &entries.map(str::to_owned),
        extensions: None,
    });
    model.menus[0]
        .items
        .iter()
        .find_map(|e| match e {
            MenubarItem::Submenu { label, items, .. } if label == "Open Recent" => {
                Some(items.iter().map(|e| item_name(e).to_owned()).collect())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
#[ignore = "explicit difference suite"]
fn open_recent_lists_folders_then_files_before_more() {
    let items = recent(["/tmp/a&b", "/tmp/one.txt"]);
    assert!(
        items.starts_with(
            &[
                "Reopen Closed Editor",
                "-",
                "/tmp/a&b",
                "-",
                "/tmp/one.txt",
                "-",
                "More…"
            ]
            .map(str::to_owned)
        ),
        "[RK-1605] Expected Reopen Closed Editor, folder, file and More as separate groups, got {items:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_custom_open_recent_menu_lists_the_entries() {
    let items = recent(["/a", "/b.txt"]);
    assert!(
        items == ["/a", "-", "/b.txt", "-", "More..."],
        "[RK-1606] Expected groups for folder, file and More in custom Open Recent, got {items:?}"
    );
}

fn open_compact(h: &mut Desktop) -> Rect {
    let button = label(h, h.app.last_layout.bounds, &icon("menu"));
    h.click_at(center(button));
    h.settle();
    assert!(h.app.menubar_state.compact_menu_open);
    h.app.menubar_state.last_dropdown_rect.unwrap()
}

#[test]
fn a_custom_menu_bar_title_opens_its_menu() {
    let mut h = classic();
    h.click_at(center(h.app.menubar_state.last_top_rects[1]));
    h.settle();
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(1));
    let area = h.app.menubar_state.last_dropdown_rect.unwrap();
    let menu = h.app.build_menubar_model();
    let rendered = names(&h, area);
    let mut labels = rendered.iter();
    for name in menu.menus[1]
        .items
        .iter()
        .map(item_name)
        .filter(|name| *name != "-")
    {
        assert!(labels.any(|s| s == name), "missing {name} in {rendered:?}");
    }
    let mut h = compact();
    let popup = open_compact(&mut h);
    let names = names(&h, popup);
    assert_eq!(
        names
            .iter()
            .filter(|s| TITLES.contains(&s.as_str()))
            .collect::<Vec<_>>(),
        TITLES
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_compact_menu_moves_to_the_activity_bar() {
    let mut h = compact();
    let placement = |h: &Desktop| {
        let button = icon("menu");
        (
            find(h, h.app.last_layout.title_bar_rect.unwrap(), &button).is_some(),
            h.app
                .last_layout
                .activity_bar_rect
                .is_some_and(|r| find(h, r, &button).is_some()),
        )
    };
    let observed = placement(&h);
    assert!(
        observed == (false, true),
        "[RK-1607] Expected compact menu in the vertical activity bar only, got (title, activity) = {observed:?}"
    );
    for location in ["top", "bottom", "hidden"] {
        settings(
            &mut h,
            &format!(
                r#"{{"window.menuBarVisibility":"compact","workbench.activityBar.location":"{location}"}}"#
            ),
        );
        assert_eq!(placement(&h), (true, false));
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn the_compact_menu_button_spans_the_activity_bar() {
    let h = compact();
    let button = h.app.menubar_state.last_compact_rect.unwrap();
    let activity = h.app.last_layout.activity_bar_rect.unwrap();
    let explorer = label(&h, activity, &icon("files"));
    assert!(
        button.w == 42. && center(button).0 == center(explorer).0,
        "[RK-1608] Expected 42px compact button centered above Explorer, got width {} and aligned = {}",
        button.w,
        center(button).0 == center(explorer).0
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn enter_opens_the_focused_compact_menu() {
    let mut h = compact();
    run(&mut h, "workbench.action.focusActivityBar");
    support::shortcut(&mut h, "shift-tab");
    h.key(Key::Enter);
    h.settle();
    assert!(
        h.app.menubar_state.compact_menu_open,
        "[RK-1609] Shift+Tab then Enter from the focused activity bar did not open the compact menu"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_activity_bar_compact_menu_lists_the_menus() {
    let mut h = compact();
    let button = h.app.menubar_state.last_compact_rect.unwrap();
    let popup = open_compact(&mut h);
    let names = names(&h, popup);
    let titles = names
        .iter()
        .filter(|s| TITLES.contains(&s.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(titles, TITLES);
    assert!(
        popup.x >= button.right(),
        "[RK-1610] Expected the compact popup to the right of the button, got popup x {} vs button edge {}",
        popup.x,
        button.right()
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn toggle_menu_bar_switches_between_classic_and_compact() {
    let mut h = classic();
    let mut modes = Vec::new();
    for i in 0..3 {
        if i == 2 {
            settings(&mut h, r#"{"window.menuBarVisibility":"hidden"}"#);
            assert_eq!(h.app.menu_bar_visibility, MenuBarVisibility::Hidden);
        }
        run(&mut h, "workbench.action.toggleMenuBar");
        modes.push(h.app.menu_bar_visibility.as_str());
    }
    assert!(
        modes == ["compact", "classic", "classic"],
        "[RK-1611] Expected toggleMenuBar to produce compact, classic and classic from hidden, got {modes:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn appearance_and_the_command_palette_toggle_the_menu_bar() {
    let observed = [classic(), compact()].map(|h| {
        h.app.build_menubar_model().menus[3]
            .items
            .iter()
            .find_map(|e| match e {
                MenubarItem::Submenu { label, items, .. } if label == "Appearance" => {
                    items.iter().find_map(|item| match item {
                        MenubarItem::Action {
                            command: Some(cmd),
                            label,
                            checked,
                            ..
                        } if cmd.0 == "workbench.action.toggleMenuBar" && label == "Menu Bar" => {
                            Some(*checked)
                        }
                        _ => None,
                    })
                }
                _ => None,
            })
    });
    assert!(
        observed == [Some(true), Some(false)],
        "[RK-1612] Expected the Appearance Menu Bar toggle to be checked in classic and unchecked in compact, got {observed:?}"
    );
}

fn activity_menu(h: &mut Desktop) -> Vec<VscMenuEntry> {
    h.secondary_click_at(center(h.app.last_layout.activity_bar_rect.unwrap()));
    h.settle();
    assert!(active_menu_rect().is_some());
    active_menu_entries()
}
fn checked(menu: &[VscMenuEntry], caption: &str) -> Option<bool> {
    menu.iter().find_map(|e| match e {
        VscMenuEntry::Item {
            label,
            checked,
            disabled: false,
            ..
        } if label == caption => Some(*checked),
        _ => None,
    })
}
#[test]
#[ignore = "explicit difference suite"]
fn the_activity_bar_context_menu_toggles_the_compact_menu() {
    let mut h = classic();
    assert_eq!(checked(&activity_menu(&mut h), "Menu"), None);
    h.key(Key::Escape);
    h.settle();
    settings(&mut h, r#"{"window.menuBarVisibility":"compact"}"#);
    let menu = checked(&activity_menu(&mut h), "Menu");
    assert!(
        menu == Some(true),
        "[RK-1613] Expected a checked Menu item in the compact activity bar context menu, got {menu:?}"
    );
    for visibility in ["toggle", "compact"] {
        h.key(Key::Escape);
        h.settle();
        run(&mut h, "toggleMenuVisibility");
        assert_eq!(h.app.menu_bar_visibility.as_str(), visibility);
        assert_eq!(
            checked(&activity_menu(&mut h), "Menu"),
            Some(visibility == "compact")
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn the_activity_bar_context_menu_pins_view_containers() {
    let mut h = classic();
    let entries = activity_menu(&mut h);
    for (e, (name, key)) in entries.iter().zip([
        ("Explorer", "Ctrl+Shift+E"),
        ("Search", "Ctrl+Shift+F"),
        ("Source Control", "Ctrl+Shift+G"),
        ("Run and Debug", "Ctrl+Shift+D"),
        ("Extensions", "Ctrl+Shift+X"),
    ]) {
        assert!(
            matches!(e,VscMenuEntry::Item{label,checked:true,disabled:false,shortcut:Some(s),..} if label==name && s==key)
        );
    }
    let accounts = checked(&entries, "Accounts");
    h.key(Key::Escape);
    h.settle();
    run(
        &mut h,
        "workbench.action.activityBar.togglePinned.workbench.view.search",
    );
    let search = checked(&activity_menu(&mut h), "Search");
    assert!(
        accounts == Some(false) && search == Some(false),
        "[RK-1614] Expected Accounts unchecked by default and Search unchecked after unpin, got {accounts:?} and {search:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn titles_show_their_mnemonic_underlined_and_a_lone_ampersand_as_is() {
    use rscode_workspace::nls::parse_mnemonic;
    for (raw, expected, key) in [
        ("&&File", "File", Some('F')),
        ("Se&&lection", "Selection", Some('L')),
        ("A & B", "A & B", None),
        ("Go", "Go", None),
        ("&&Help", "Help", Some('H')),
    ] {
        assert_eq!(parse_mnemonic(raw), (expected.to_owned(), key));
    }
    let cjk = parse_mnemonic("ファイル(&&F)");
    assert!(
        cjk.0 == "ファイル(F)" && cjk.1 == Some('F'),
        "[RK-1615] Expected ファイル(F) with the mnemonic F preserved, got {cjk:?}"
    );
}

#[test]
fn a_native_menu_ignores_compact() {
    let mut h = classic();
    h.app.native_menubar_active = true;
    settings(&mut h, r#"{"window.menuBarVisibility":"compact"}"#);
    assert_eq!(h.app.menu_bar_visibility, MenuBarVisibility::Compact);
    assert!(!h.app.menubar_state.rendered_visible);
    assert!(find(&h, h.app.last_layout.bounds, &icon("menu")).is_none());
    assert_eq!(h.app.build_menubar_model().menus[0].label, "File");
}

// Common command subset of menubar/reference-{empty,file}.json from the port.
// Preserve the menu, action id, title, ordering and enabled state together.
fn reference_differences(model: &MenubarModel, file: bool) -> Vec<&'static str> {
    let mut different = Vec::new();
    let mut cursors = [0; TITLES.len()];
    for (idx, id, expected, enabled) in [
        (0, "workbench.action.files.save", "Save", file),
        (
            0,
            "workbench.action.closeActiveEditor",
            "Close Editor",
            file,
        ),
        (2, "editor.action.selectAll", "Select All", true),
        (2, "editor.action.moveLinesUpAction", "Move Line Up", true),
        (
            2,
            "editor.action.moveLinesDownAction",
            "Move Line Down",
            true,
        ),
        (
            2,
            "editor.action.addSelectionToNextFindMatch",
            "Add Next Occurrence",
            true,
        ),
        (
            3,
            "workbench.action.showCommands",
            "Command Palette...",
            true,
        ),
        (4, "workbench.action.quickOpen", "Go to File...", true),
        (5, "workbench.action.terminal.new", "New Terminal", true),
        (
            5,
            "workbench.action.terminal.split",
            "Split Terminal",
            false,
        ),
        (5, "workbench.action.tasks.runTask", "Run Task...", true),
        (5, "workbench.action.tasks.build", "Run Build Task...", true),
        (
            6,
            "workbench.action.showCommands",
            "Show All Commands",
            true,
        ),
    ] {
        let menu = &model.menus[idx];
        assert_eq!(menu.label, TITLES[idx]);
        let pos=menu.items[cursors[idx]..].iter().position(|e|matches!(e,MenubarItem::Action{command:Some(cmd),label,disabled,..} if cmd.0==id&&label==expected&&*disabled!=enabled));
        if let Some(p) = pos {
            cursors[idx] += p + 1;
        } else {
            different.push(expected);
        }
    }
    different
}
#[test]
#[ignore = "explicit difference suite"]
fn the_empty_window_menu_bar_matches_the_reference() {
    let app = empty();
    assert!(app.menu_when_env().active_editor.is_none());
    let diff = reference_differences(&app.build_menubar_model(), false);
    assert!(
        diff.is_empty(),
        "[RK-1616] Mac empty-window actions outside reference order, labels or enablement: {diff:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_folder_and_file_menu_bar_matches_the_reference() {
    let tmp = support::fixture();
    let folder = tmp.0.join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "notes\n").unwrap();
    let mut app = WorkbenchApp::with_options(vec![folder], Platform::MacOs, None, None, true);
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    assert!(app.open_file(Path::new("notes.txt"), true));
    assert!(app.menu_when_env().active_editor.is_some());
    let diff = reference_differences(&app.build_menubar_model(), true);
    assert!(
        diff.is_empty(),
        "[RK-1617] Mac folder/file actions outside reference order, labels or enablement: {diff:?}"
    );
}
