//! M32 frozen view defaults and explicit opt-in behavior.

use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{ExtensionTreeView, ViewContainerId, ViewSlot, WorkbenchApp};
use rscode_workspace::{CommandId, WhenContext};

fn harness(mut app: WorkbenchApp) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

#[test]
fn defaults_hide_experimental_views_remote_badge_and_ports() {
    let app = WorkbenchApp::new(Vec::new());
    let h = harness(app);

    let activity = h.app.view_containers.primary.iter()
        .filter(|id| id.is_core_activity_bar_view() && !id.is_frozen())
        .cloned().collect::<Vec<_>>();
    assert_eq!(activity, [ViewContainerId::Explorer, ViewContainerId::Search,
        ViewContainerId::SourceControl, ViewContainerId::Extensions]);
    assert_eq!(h.app.view_containers.panel,
        [ViewContainerId::Problems, ViewContainerId::Output, ViewContainerId::Terminal]);
    assert!(!h.app.view_containers.primary.iter().any(|id| matches!(id, ViewContainerId::RunAndDebug | ViewContainerId::ExtensionTree(_))));
    assert!(!h.app.view_containers.panel.contains(&ViewContainerId::DebugConsole));
    assert!(!h.app.when_context().contains(WhenContext::FROZEN_VIEWS_ENABLED));
    assert!(!h.app.command_enabled(CommandId::VIEW_DEBUG));
    assert!(h.all(Role::Label).iter().all(|el| el.name() != Some("Ports")));
}

#[test]
fn opt_in_mounts_debug_remote_and_extension_tree_without_ports() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.ext_ui_mut().tree_views.push(ExtensionTreeView {
        plugin_id: "test.extension".into(),
        view_id: "test.extension.tree".into(),
        header: "Extension Tree".into(),
        rows: Vec::new(),
        collapsed: false,
    });
    app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None)
        .expect("enable frozen views");
    let h = harness(app);

    assert!(h.app.when_context().contains(WhenContext::FROZEN_VIEWS_ENABLED));
    assert!(h.app.command_enabled(CommandId::VIEW_DEBUG));
    assert!(h.app.view_containers.primary.contains(&ViewContainerId::RunAndDebug));
    assert!(h.app.view_containers.panel.contains(&ViewContainerId::DebugConsole));
    assert!(h.app.view_containers.primary.contains(&ViewContainerId::ExtensionTree("test.extension.tree".into())));
    assert_eq!(h.app.view_containers.slot_of(&ViewContainerId::RunAndDebug), ViewSlot::PrimarySideBar);
    assert_eq!(h.app.view_containers.panel.iter().filter(|id| matches!(id, ViewContainerId::DebugConsole)).count(), 1);
    assert!(h.all(Role::Label).iter().all(|el| el.name() != Some("Ports")));
}

fn freeze_setting(app: &mut WorkbenchApp, enabled: bool) {
    app.apply_settings_jsonc(
        Some(&format!(
            r#"{{"workbench.experimental.enableFrozenViews":{enabled}}}"#
        )),
        None,
    )
    .unwrap();
}

#[test]
fn frozen_extension_tree_in_extensions_tracks_live_setting() {
    let mut app = WorkbenchApp::new(vec![]);
    app.ext_ui_mut().tree_views.push(ExtensionTreeView {
        plugin_id: "test.extension".into(),
        view_id: "test.extension.tree".into(),
        header: "Plugin Tree Header".into(),
        rows: vec![],
        collapsed: false,
    });
    app.execute_command(CommandId::VIEW_EXTENSIONS);
    let mut h = harness(app);
    for enabled in [false, true, false] {
        freeze_setting(&mut h.app, enabled);
        h.settle();
        assert_eq!(h.find(Role::Label, "Plugin Tree Header").is_some(), enabled);
    }
}

#[test]
fn frozen_secondary_tab_and_body_disappear_after_opt_out() {
    let mut app = WorkbenchApp::new(vec![]);
    freeze_setting(&mut app, true);
    let slot = ViewSlot::SecondarySideBar;
    app.move_view_to_slot(ViewContainerId::Search, slot);
    app.move_view_to_slot(ViewContainerId::RunAndDebug, slot);
    let mut h = harness(app);
    let has_debug = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label).iter().any(|e| {
            e.name()
                .is_some_and(|s| s.eq_ignore_ascii_case("Run and Debug"))
        })
    };
    assert!(has_debug(&h));
    assert!(h.find(Role::Label, "JavaScript Debug Terminal").is_some());
    freeze_setting(&mut h.app, false);
    assert_eq!(h.app.view_containers.active_secondary, None);
    assert!(!h.app.auxiliary_bar_visible);
    h.app.auxiliary_bar_visible = true;
    h.app.view_containers.active_secondary = Some(ViewContainerId::RunAndDebug);
    h.settle();
    assert!(h.app.last_layout.secondary_side_bar_rect.is_some());
    assert!(!has_debug(&h));
    assert!(h.find(Role::Label, "JavaScript Debug Terminal").is_none());
}

#[test]
fn search_returns_home_when_its_debug_owner_is_hidden() {
    use rscode_workbench::{QuickInputAction, QuickInputMode, ViewContainerId::{RunAndDebug, Search}};
    let mut app = WorkbenchApp::new(vec![]);
    freeze_setting(&mut app, true);
    app.move_view_to_slot(RunAndDebug, ViewSlot::SecondarySideBar);
    app.dock_view_in(Search, RunAndDebug);
    assert_eq!(app.view_containers.container_of(&Search), &RunAndDebug);
    let mut h = harness(app);
    freeze_setting(&mut h.app, false);
    h.settle();
    let views = &h.app.view_containers;
    assert_eq!(views.slot_of(&Search), ViewSlot::PrimarySideBar);
    assert_eq!(views.active_view(ViewSlot::PrimarySideBar), Some(&Search));
    assert!(h.app.when_context().contains(WhenContext::SEARCH_VIEWLET_VISIBLE));
    assert!(!h.app.command_enabled(CommandId::VIEW_DEBUG));
    assert!(h.find(Role::Label, "JavaScript Debug Terminal").is_none());
    h.app.open_quick_input(QuickInputMode::MoveView, String::new());
    let items = h.app.quick_input_items();
    assert!(items.iter().any(|i| i.action == QuickInputAction::MoveView(Search)));
    assert!(!items.iter().any(|i| i.action == QuickInputAction::MoveView(RunAndDebug)));
}

#[test]
fn frozen_menus_command_center_and_palette_follow_setting_without_ports() {
    use rscode_workbench::{
        PanelTab, QuickInputAction, QuickInputMode,
        menubar::{MenubarAction, MenubarItem, TopLevelMenuId},
    };
    let mut app = WorkbenchApp::new(vec![]);
    for enabled in [false, true, false] {
        freeze_setting(&mut app, enabled);
        let model = app.build_menubar_model();
        let menu = |id| &model.menus.iter().find(|m| m.id == id).unwrap().items;
        for action in [
            MenubarAction::Command(CommandId::VIEW_DEBUG),
            MenubarAction::OpenPanelTab(PanelTab::DebugConsole),
        ] {
            assert_eq!(
                menu(TopLevelMenuId::View)
                    .iter()
                    .any(|i| matches!(i, MenubarItem::Action{action:a,..} if *a == action)),
                enabled
            );
        }
        assert_eq!(model.menus.iter().any(|m| m.id == TopLevelMenuId::Run), enabled);
        assert_eq!(model.menus.iter().any(|m| m.label == "Run"), enabled);
        assert!(model.menus.iter().all(|m| !m.items.is_empty()));
        app.open_quick_input_from_command_center();
        assert_eq!(
            app.quick_input_items()
                .iter()
                .any(|i| i.label == "Start Debugging"),
            enabled
        );
        app.open_quick_input(QuickInputMode::Commands, ">".into());
        let items = app.quick_input_items();
        let has = |cmd| {
            items
                .iter()
                .any(|i| matches!(i.action, QuickInputAction::RunCommand(id) if id == cmd))
        };
        assert!(has(CommandId::VIEW_SEARCH));
        assert!(!has(CommandId("panelTitleContext.ports")));
        assert!(!items.iter().any(|i| i.label == "Ports"));
        for id in [
            CommandId::VIEW_DEBUG,
            CommandId::DEBUG_START_CONTINUE,
            CommandId("statusBarContext.remote.host"),
            CommandId("workbench.action.remote.showMenu"),
        ] {
            assert_eq!(has(id), enabled, "{}", id.0);
        }
        app.close_quick_input(false);
        app.execute_command(CommandId("workbench.action.remote.showMenu"));
        assert_eq!(app.quick_input_open, enabled);
        if enabled {
            assert_eq!(app.quick_input_mode, QuickInputMode::RemotePicker);
            assert!(app.quick_input_items().iter().any(|i| i.label == "Connect to Remote SSH Host..."));
            app.close_quick_input(false);
        }
    }
}

#[test]
fn frozen_watermark_follows_setting() {
    let dir = std::env::temp_dir().join(format!("rscode-frozen-tips-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for enabled in [false, true] {
        let mut app =
            WorkbenchApp::with_platform(vec![dir.clone()], rscode_workspace::Platform::MacOs);
        freeze_setting(&mut app, enabled);
        // Free one of the three tip slots so the fourth candidate is exercised.
        app.apply_user_keybindings_jsonc(Some(
            r#"[{"key":"cmd+p","command":"-workbench.action.quickOpen"}]"#.into(),
        ));
        let h = harness(app);
        assert!(h.find(Role::Label, "Show All Commands").is_some());
        assert_eq!(h.find(Role::Label, "Start Debugging").is_some(), enabled);
    }
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn frozen_remote_status_menu_follows_setting() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    for enabled in [false, true] {
        let mut app = WorkbenchApp::new(vec![]);
        freeze_setting(&mut app, enabled);
        let mut h = harness(app);
        let bar = h.app.last_layout.status_bar_rect.unwrap();
        h.secondary_click_at((bar.x + bar.w / 2., bar.y + bar.h / 2.));
        h.settle();
        let entries = active_menu_entries();
        let has = |name: &str| {
            entries
                .iter()
                .any(|entry| matches!(entry,VscMenuEntry::Item{label,..} if label == name))
        };
        assert!(has("Hide Status Bar"), "{entries:?}");
        assert_eq!(has("Remote Host"), enabled);
        h.key(cpui::Key::Escape);
    }
}

#[test]
fn frozen_restored_primary_and_panel_skip_headers_and_idle_console() {
    let mut app = WorkbenchApp::new(vec![]);
    freeze_setting(&mut app, true);
    app.side_bar_visible = true;
    app.panel_visible = true;
    app.execute_command(CommandId::VIEW_DEBUG);
    app.panel_tab = rscode_workbench::PanelTab::DebugConsole;
    let mut h = harness(app);
    let prompt = "Please start a debug session to evaluate expressions";
    h.app.debug.focus_console_pending = true;
    h.frame();
    assert!(h.find(Role::Label, prompt).is_some());
    freeze_setting(&mut h.app, false);
    h.app.view_containers.active_primary = ViewContainerId::RunAndDebug;
    h.app.view_containers.active_panel = ViewContainerId::DebugConsole;
    h.app.view_containers.mark_legacy_synced(h.app.activity_view, h.app.panel_tab);
    h.app.debug.focus_console_pending = true;
    h.frame();
    assert!(h.find(Role::Label, prompt).is_none());
    for title in ["Run and Debug", "Debug Console", "JavaScript Debug Terminal"] {
        assert!(h.all(Role::Label).iter().all(|e| !e.name().is_some_and(|s| s.eq_ignore_ascii_case(title))));
    }
}
