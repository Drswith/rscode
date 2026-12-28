//! Exercise blank rail, toolbar, and group overflow through real pointer events.
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::WorkbenchApp;
use std::path::Path;

fn desktop() -> Harness<WorkbenchApp> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let app = WorkbenchApp::new(vec![file]);
    let mut h = Harness::with(Setup::new().size(1280, 800).motion(false), app);
    h.settle();
    h
}

fn more(h: &Harness<WorkbenchApp>) -> (f32, f32) {
    let r = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
        .unwrap();
    (r.x + r.w / 2., r.y + r.h / 2.)
}

#[test]
fn blank_rail_splits_before_the_target_and_more_closes_only_that_group() {
    let mut h = desktop();
    let original = h.app.editor_groups.active_group_id;
    let (x, y) = more(&h);
    h.secondary_click_at((x - 200., y));
    h.settle();
    assert!(h.find(Role::Label, "Configure Tabs").is_some());
    assert!(h.find(Role::Label, "Close Others").is_none());
    h.click(Role::Label, "Split Left");
    h.settle();
    let clone = h.app.editor_groups.active_group_id;
    assert_eq!(h.app.editor_groups.leaf_ids(), [clone, original]);
    h.click_at(more(&h));
    h.settle();
    assert!(h.find(Role::Label, "Show Opened Editors").is_some());
    assert!(h.find(Role::Label, "Close Others").is_none());
    h.click(Role::Label, "Close All");
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_ids(), [original]);
    assert!(!h.app.editor_groups.active_group().unwrap().tabs.is_empty());
}

#[test]
fn hidden_editor_action_moves_to_more_and_reset_restores_it() {
    let mut h = desktop();
    let (x, y) = more(&h);
    h.secondary_click_at((x - 26., y));
    h.settle();
    h.click(Role::Label, "Hide 'Split Editor Right'");
    h.settle();
    h.click_at(more(&h));
    h.settle();
    assert!(h.find(Role::Label, "Split Editor Right").is_some());
    h.key(cpui::Key::Escape);
    h.secondary_click_at(more(&h));
    h.settle();
    assert!(h.find(Role::Label, "Configure Keybinding").is_none());
    h.click(Role::Label, "Reset Menu");
    h.settle();
    h.click_at(more(&h));
    h.settle();
    assert!(h.find(Role::Label, "Split Editor Right").is_none());
    h.click(Role::Label, "Configure Editors");
    h.settle();
    assert_eq!(h.app.settings_editor.query, "workbench.editor");
}

#[test]
fn close_preconditions_follow_the_clicked_tab_and_its_neighbours() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let app = WorkbenchApp::new(vec![root.to_owned(), root.join("Cargo.toml")]);
    let mut h = Harness::with(Setup::new().size(1280, 800).motion(false), app);
    h.settle();
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 1);
    let disabled = |h: &mut Harness<WorkbenchApp>, tab: &str| {
        let y = more(h).1;
        let p = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some(tab) && (e.center().1 - y).abs() < 8.)
            .expect("visible editor tab")
            .center();
        h.secondary_click_at(p);
        h.settle();
        let entries = active_menu_entries();
        let bits = ["Close Others", "Close to the Right"].map(|title| {
            entries
                .iter()
                .find_map(|entry| match entry {
                    VscMenuEntry::Item {
                        label, disabled, ..
                    } if label == title => Some(*disabled),
                    _ => None,
                })
                .expect("close command")
        });
        h.key(cpui::Key::Escape);
        h.settle();
        assert!(active_menu_entries().is_empty());
        bits
    };
    assert_eq!(disabled(&mut h, "Cargo.toml"), [true, true]);
    h.app.open_memory_buffer("second.rs".into(), "", false);
    h.settle();
    assert_eq!(disabled(&mut h, "second.rs"), [false, true]);
    assert_eq!(disabled(&mut h, "Cargo.toml"), [false, false]);
}
