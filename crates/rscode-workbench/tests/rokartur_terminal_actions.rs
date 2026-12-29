//! Terminal keyboard, menu, notification and font assertions from rokartur/rscode
//! edb1012d. Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui_test::Role;
use rscode_workbench::{
    WorkbenchApp,
    menus::{MenuId, global_menu_registry},
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries},
};
use rscode_workspace::{CommandId, Platform, nls::NlsCatalog};
use support::{Desktop, Fixture, desktop, fixture};

fn terminal(settings: &str) -> (Fixture, Desktop) {
    let tmp = fixture();
    let mut app = WorkbenchApp::with_options(
        vec![],
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    app.apply_settings_jsonc(Some(settings), None).unwrap();
    let mut h = desktop(app);
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert_eq!(h.app.terminals().len(), 1);
    assert!(h.app.terminal_focused);
    assert!(h.app.active_terminal().unwrap().child_pid().is_none());
    (tmp, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_actions_split_osc99() {
    let (_tmp, mut h) = terminal("{}");
    h.app.clear_all_notifications();
    h.app.active_terminal_mut().unwrap().clear();
    let feed = |h: &mut Desktop, bytes: &[u8]| {
        h.app.active_terminal_mut().unwrap().feed_output(bytes);
        h.settle();
    };
    feed(&mut h, b"x\x1b]99;i=split;Hello");
    assert!(h.app.notifications.items.is_empty());
    assert_eq!(h.app.active_terminal().unwrap().visible_row(0)[0].ch, 'x');
    feed(&mut h, b" World\x07");
    let first = h.app.notifications.items.first().map(|item| item.id);
    let messages = h
        .app
        .notifications
        .items
        .iter()
        .map(|item| item.message.clone())
        .collect::<Vec<_>>();
    feed(&mut h, b"y");
    assert_eq!(h.app.active_terminal().unwrap().visible_row(0)[1].ch, 'y');
    assert!(
        messages == ["Hello World"],
        "[RK-4501] completing the split OSC 99 should publish Hello World once, got {messages:?}"
    );
    assert_eq!(h.app.notifications.items.len(), 1);
    assert_eq!(h.app.notifications.items.first().map(|item| item.id), first);
}

const APPEARANCE: &str = "workbench.appearanceCustomization.enabled";
const EDIT_TAB: &str = "appearanceCustomization.appearance";
fn tabs(enabled: bool) -> (Fixture, Desktop) {
    let settings = serde_json::json!({(APPEARANCE):enabled,"workbench.editor.useModal":"off"});
    let (tmp, mut h) = terminal(&settings.to_string());
    assert_eq!(h.app.resolved_settings().user_raw()[APPEARANCE], enabled);
    // A second session exposes the real tab list, even when hideCondition is singleTerminal.
    h.app
        .active_terminal_mut()
        .unwrap()
        .set_process_title("other");
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
    assert!(h.app.terminals().iter().all(|s| s.child_pid().is_none()));
    (tmp, h)
}
fn open_tab_menu(h: &mut Desktop) -> Vec<String> {
    assert_eq!(h.app.active_terminal().unwrap().process_title(), "shell");
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    let row = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("shell") && e.center().0 > pane.right() && e.center().1 > pane.y)
        .unwrap();
    h.secondary_click_at(row.center());
    h.settle();
    let rows = active_menu_entries()
        .into_iter()
        .filter_map(|e| match e {
            VscMenuEntry::Item { label, .. } => Some(label),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!rows.is_empty());
    rows
}
fn appearance_ids(h: &Desktop) -> Vec<String> {
    let mut env = h.app.menu_when_env().with_view("terminal");
    env.terminal_tabs_singular = true;
    global_menu_registry()
        .eval_menu_with_env(MenuId::TerminalTabContext, &env)
        .into_iter()
        .filter(|e| {
            [
                EDIT_TAB,
                "workbench.action.terminal.renameActiveTab",
                "workbench.action.terminal.changeIconActiveTab",
                "workbench.action.terminal.changeColorActiveTab",
                "workbench.action.terminal.killActiveTab",
            ]
            .contains(&e.command_id.as_str())
        })
        .map(|e| e.command_id.clone())
        .collect()
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_actions_edit_tab_replaces_appearance_group() {
    let (_tmp, h) = tabs(true);
    let ids = appearance_ids(&h);
    assert!(
        ids.iter()
            .any(|cmd| cmd == "workbench.action.terminal.killActiveTab")
    );
    assert!(
        ids == [EDIT_TAB, "workbench.action.terminal.killActiveTab"],
        "[RK-4502] the terminal appearance commands should fold into Edit Tab before Kill, got {ids:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_actions_edit_tab_with_modal_disabled() {
    let (_tmp, mut h) = tabs(true);
    assert_eq!(
        h.app.resolved_settings().user_raw()["workbench.editor.useModal"],
        "off"
    );
    let rows = open_tab_menu(&mut h);
    assert!(
        rows.iter().any(|name| name == "Edit Tab...")
            && !rows.iter().any(|name| matches!(
                name.as_str(),
                "Rename..." | "Change Icon..." | "Change Color..."
            )),
        "[RK-4503] right-clicking the terminal tab should offer Edit Tab instead of separate rename, icon and color actions"
    );
    h.click(Role::Label, "Edit Tab...");
    h.settle();
    assert!(active_menu_entries().is_empty());
    assert!(h.find(Role::Label, "Edit Terminal Tab").is_some());
    assert!(h.find(Role::Label, "Save").is_some());
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_actions_localized_edit_tab() {
    let (_tmp, mut h) = tabs(true);
    let module = "vs/workbench/contrib/terminal/browser/terminalActions";
    let catalog = NlsCatalog::from_contents(
        "da",
        [
            (module, [("editTerminalTab", "Rediger fane...")]),
            (
                "vs/workbench/common/appearanceCustomization/appearanceValue",
                [("appearanceColor.gray", "Grå")],
            ),
        ],
    );
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, "editTerminalTab"));
    let rows = open_tab_menu(&mut h);
    let ids = appearance_ids(&h);
    assert!(
        rows.iter().any(|name| name == "Rediger fane...") && ids.iter().any(|id| id == EDIT_TAB),
        "[RK-4504] terminal tab menu should display Rediger fane... with the appearanceCustomization.appearance action"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_actions_change_icon_no_appearance_editor() {
    let (_tmp, mut h) = tabs(false);
    let inputs = h.all(Role::TextInput);
    // terminal_view.rs forwards changeIconActiveTab to changeIcon for the active row.
    assert!(
        appearance_ids(&h)
            .iter()
            .any(|id| id == "workbench.action.terminal.changeIconActiveTab")
    );
    let rows = open_tab_menu(&mut h);
    assert!(rows.iter().any(|name| name == "Change Icon..."));
    h.click(Role::Label, "Change Icon...");
    h.settle();
    assert!(active_menu_entries().is_empty());
    assert!(h.find(Role::Label, "Edit Terminal Tab").is_none());
    let search = h
        .all(Role::TextInput)
        .into_iter()
        .any(|field| !inputs.iter().any(|old| old.id == field.id));
    assert!(
        search && h.find(Role::Label, "Change icon").is_some(),
        "[RK-4505] Change Icon with appearance customization disabled should open the terminal icon picker"
    );
}
