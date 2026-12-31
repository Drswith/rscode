use super::support::{Desktop, desktop, fixture, sample};
use rscode_workbench::{ViewContainerId as View, ViewSlot as Slot, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::path::Path;

fn restart(path: &Path) -> Desktop {
    desktop(WorkbenchApp::with_options(
        Vec::new(),
        Platform::MacOs,
        None,
        Some(path.to_owned()),
        false,
    ))
}

fn move_view(h: &mut Desktop, view: View, slot: Slot) {
    h.app.move_view_to_slot(view.clone(), slot);
    h.settle();
    let views = &h.app.view_containers;
    for candidate in [Slot::PrimarySideBar, Slot::SecondarySideBar, Slot::Panel] {
        assert_eq!(
            views
                .views_in(candidate)
                .iter()
                .filter(|v| **v == view)
                .count(),
            usize::from(candidate == slot)
        );
    }
    assert_eq!(views.active_view(slot), Some(&view));
    assert_eq!(views.slot_of(&view), slot);
    let layout = h.app.last_layout;
    assert!(
        match slot {
            Slot::Panel => layout.panel_rect,
            Slot::PrimarySideBar => layout.side_bar_rect,
            Slot::SecondarySideBar => layout.secondary_side_bar_rect,
        }
        .is_some()
    );
}

#[test]
fn a_container_moves_between_the_side_bar_and_the_panel_and_keeps_its_location_on_restart() {
    let ws = fixture();
    let session = ws.0.join("views.json");
    let mut h = restart(&session);
    move_view(&mut h, View::Explorer, Slot::Panel);
    move_view(&mut h, View::Output, Slot::PrimarySideBar);
    h.app.save_session_now().unwrap();
    drop(h);
    let mut h = restart(&session);
    let views = &h.app.view_containers;
    assert_eq!(views.slot_of(&View::Explorer), Slot::Panel);
    assert_eq!(
        views.views_in(Slot::PrimarySideBar).last(),
        Some(&View::Output)
    );
    assert_eq!(views.active_view(Slot::PrimarySideBar), Some(&View::Output));
    move_view(&mut h, View::Explorer, Slot::PrimarySideBar);
    assert_eq!(
        h.app.view_containers.slot_of(&View::Output),
        Slot::PrimarySideBar
    );
    h.app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
    h.settle();
    assert_eq!(h.app.view_containers.slot_of(&View::Output), Slot::Panel);
}

#[test]
fn moved_views_follow_their_command_and_reset_restores_the_original_order() {
    for (view, command) in [
        (View::Explorer, CommandId::VIEW_EXPLORER),
        (View::Search, CommandId::VIEW_SEARCH),
        (View::Extensions, CommandId::VIEW_EXTENSIONS),
        (View::SourceControl, CommandId::VIEW_SCM),
        (View::RunAndDebug, CommandId::VIEW_DEBUG),
    ] {
        for target in [Slot::Panel, Slot::SecondarySideBar] {
            let mut h = sample();
            if view == View::RunAndDebug {
                h.app.apply_settings_jsonc(
                    Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
                ).unwrap();
            }
            let order = h
                .app
                .view_containers
                .views_in(Slot::PrimarySideBar)
                .to_vec();
            move_view(&mut h, view.clone(), target);
            let toggle = if target == Slot::Panel {
                CommandId::TOGGLE_PANEL
            } else {
                CommandId::TOGGLE_AUXILIARY_BAR
            };
            h.app.execute_command(toggle);
            h.settle();
            assert!(!h.app.panel_visible && !h.app.auxiliary_bar_visible);
            h.app.execute_command(command);
            h.settle();
            assert_eq!(h.app.view_containers.active_view(target), Some(&view));
            assert_eq!(h.app.panel_visible, target == Slot::Panel);
            assert_eq!(
                h.app.auxiliary_bar_visible,
                target == Slot::SecondarySideBar
            );
            h.app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
            h.settle();
            assert_eq!(h.app.view_containers.views_in(Slot::PrimarySideBar), order);
        }
    }
}

#[test]
fn the_view_picker_groups_views_by_container_and_opens_the_pick() {
    use super::support::shortcut;
    use cpui::Key;
    let mut h = sample();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    for (needle, view, slot) in [
        ("proble", View::Problems, Slot::Panel),
        ("output", View::Output, Slot::Panel),
        ("debug console", View::DebugConsole, Slot::Panel),
        ("terminal", View::Terminal, Slot::Panel),
        ("explorer", View::Explorer, Slot::PrimarySideBar),
        ("source control", View::SourceControl, Slot::PrimarySideBar),
        ("extensions", View::Extensions, Slot::PrimarySideBar),
        ("run and debug", View::RunAndDebug, Slot::PrimarySideBar),
        ("search", View::Search, Slot::PrimarySideBar),
    ] {
        shortcut(&mut h, "cmd-p");
        h.type_text(&format!("view {needle}"));
        h.settle();
        let list = h.app.quick_input_items();
        assert_eq!(list[0].label, view.title());
        assert_eq!(list[0].detail, slot.label());
        h.key(Key::Enter);
        h.settle();
        assert!(!h.app.quick_input_open);
        assert_eq!(h.app.view_containers.active_view(slot), Some(&view));
        assert!(if slot == Slot::Panel {
            h.app.panel_visible
        } else {
            h.app.side_bar_visible
        });
    }
}
