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
