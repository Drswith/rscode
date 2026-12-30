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
fn lock_group_toggles_the_clicked_group_without_stealing_focus() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    use rscode_workspace::CommandId;

    let mut h = desktop();
    let left = h.app.editor_groups.active_group_id;
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.settle();
    let right = h.app.editor_groups.active_group_id;
    assert_ne!(left, right);
    for locked in [false, true] {
        let r = h.app.group_more_button_rect_for_test(left).unwrap();
        h.click_at((r.x + r.w / 2., r.y + r.h / 2.));
        h.settle();
        let row = active_menu_entries().into_iter().find_map(|entry| match entry {
            VscMenuEntry::Item { label, disabled, checked, .. } if label == "Lock Group" => {
                Some((disabled, checked))
            }
            _ => None,
        });
        assert_eq!(row, Some((false, locked)));
        h.click(Role::Label, "Lock Group");
        h.settle();
        assert_eq!(h.app.editor_groups.root.find_group(left).unwrap().is_locked, !locked);
        assert_eq!(h.app.editor_groups.active_group_id, right);
        assert!(!h.app.editor_groups.active_group().unwrap().is_locked);
    }
}

#[test]
fn a_locked_dirty_editor_stays_open_when_the_last_group_is_locked() {
    use rscode_workspace::CommandId;

    let mut h = desktop();
    let id = h.app.open_memory_buffer("draft.rs".into(), "", true);
    h.settle();
    h.type_text("draft");
    h.settle();
    let original = h.app.editor_groups.active_group_id;
    h.app.execute_command(CommandId("workbench.action.lockEditorGroup"));
    assert!(h.app.open_file(Path::new("draft.rs"), true));
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    h.app.open_memory_buffer("other.rs".into(), "", true);
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    assert_ne!(h.app.editor_groups.active_group_id, original);
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 1);
    h.app.execute_command(CommandId("workbench.action.lockEditorGroup"));
    assert!(h.app.open_file(Path::new("draft.rs"), true));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, original);
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let tab = h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap();
    assert!(tab.is_dirty && !tab.is_preview);
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("draft".into(), true)));
}

fn tab_label(h: &Harness<WorkbenchApp>, name: &str) -> (f32, f32) {
    let y = more(h).1;
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && (e.center().1 - y).abs() < 8.)
        .unwrap_or_else(|| panic!("missing tab label {name}"))
        .center()
}

#[test]
fn copy_breadcrumbs_follows_the_active_pane_in_each_group() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    use rscode_workspace::CommandId;

    let mut h = desktop();
    h.app.open_memory_buffer("outline.ts".into(), "function one() {}\n\nfunction two() {}", false);
    h.settle();
    let copy_enabled = |h: &mut Harness<WorkbenchApp>, point| {
        h.secondary_click_at(point);
        h.settle();
        let enabled = active_menu_entries().iter().find_map(|entry| match entry {
            VscMenuEntry::Item { label, disabled, .. } if label == "Copy Breadcrumbs Path" => Some(!disabled),
            _ => None,
        });
        h.key(cpui::Key::Escape);
        h.settle();
        enabled
    };
    let tab = tab_label(&h, "outline.ts");
    assert_eq!(copy_enabled(&mut h, tab), Some(true));
    h.app.goto_line_in_active_tab(2, Some(1));
    h.settle();
    assert!(h.find(Role::Label, "…").is_some());
    assert_eq!(copy_enabled(&mut h, tab), Some(true));
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.app.open_memory_buffer("plain.txt".into(), "no outline", false);
    h.settle();
    let plain = tab_label(&h, "plain.txt");
    assert_eq!(copy_enabled(&mut h, plain), None);
    assert!(!h.app.menu_when_env().breadcrumbs_has_symbols);
    let left = tab_label(&h, "Cargo.toml");
    assert_eq!(copy_enabled(&mut h, left), Some(true));
}

#[test]
fn copy_breadcrumbs_copies_only_the_active_outline_and_preserves_the_gap() {
    let mut h = desktop();
    h.app.open_memory_buffer("outline.ts".into(), "class Foo {\n  run() {}\n}\n\nfunction bar() {}", false);
    h.app.goto_line_in_active_tab(2, Some(1));
    h.settle();
    let copy = |h: &mut Harness<WorkbenchApp>| {
        h.secondary_click_at(tab_label(h, "Cargo.toml"));
        h.settle();
        h.click(Role::Label, "Copy Breadcrumbs Path");
        h.settle();
        assert_eq!(h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().title, "outline.ts");
    };
    copy(&mut h);
    assert_eq!(h.app.last_copied_rel_path.as_deref(), Some("Foo.run"));
    h.app.apply_settings_jsonc(Some(r#"{"[typescript]":{"breadcrumbs.symbolPathSeparator":"::"}}"#), None).unwrap();
    h.settle();
    copy(&mut h);
    assert_eq!(h.app.last_copied_rel_path.as_deref(), Some("Foo::run"));
    h.app.goto_line_in_active_tab(4, Some(1));
    h.settle();
    copy(&mut h);
    assert_eq!(h.app.last_copied_rel_path.as_deref(), Some("Foo::run"));
}

#[test]
fn keep_open_and_pin_follow_the_clicked_tab_and_unpin_keeps_dirty_text() {
    use rscode_theme::IconThemeProvider;
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};

    let mut h = desktop();
    let id = h.app.open_memory_buffer("preview.rs".into(), "", true);
    h.app.open_memory_buffer("other.rs".into(), "", false);
    h.settle();
    let open_menu = |h: &mut Harness<WorkbenchApp>| {
        h.secondary_click_at(tab_label(h, "preview.rs"));
        h.settle();
        let entries = active_menu_entries();
        ["Keep Open", "Pin", "Unpin"].map(|title| {
            entries.iter().find_map(|entry| match entry {
                VscMenuEntry::Item { label, disabled, .. } if label == title => Some(!disabled),
                _ => None,
            })
        })
    };
    assert_eq!(open_menu(&mut h), [Some(true), Some(true), None]);
    h.click(Role::Label, "Keep Open");
    h.settle();
    assert_eq!(open_menu(&mut h), [Some(false), Some(true), None]);
    h.click(Role::Label, "Pin");
    h.settle();
    h.click_at(tab_label(&h, "preview.rs"));
    h.settle();
    h.type_text("unsaved");
    h.settle();
    let env = h.app.menu_when_env();
    assert!(env.lookup_bool("activeEditorIsPinned"));
    assert!(env.lookup_bool("activeEditorIsNotPreview"));
    assert!(env.lookup_bool("activeEditorIsDirty"));
    h.click_at(tab_label(&h, "other.rs"));
    h.settle();
    assert!(!h.app.menu_when_env().lookup_bool("activeEditorIsPinned"));
    assert_eq!(open_menu(&mut h), [Some(false), None, Some(true)]);
    h.key(cpui::Key::Escape);
    h.settle();
    let icon = h.app.icon_theme().codicon_char("pinned-dirty").unwrap();
    h.click_at(tab_label(&h, &icon.to_string()));
    h.settle();
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("unsaved".into(), true)));
    assert_eq!(open_menu(&mut h), [Some(false), Some(true), None]);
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
        h.secondary_click_at(tab_label(h, tab));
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

#[test]
fn close_all_preserves_the_dirty_sticky_editor_and_keyboard_close_skips_it() {
    use rscode_workspace::CommandId;

    let mut h = desktop();
    h.app.force_close_editor_group(h.app.editor_groups.active_group_id);
    let ordinary = h.app.open_memory_buffer("ordinary.rs".into(), "", false);
    let id = h.app.open_memory_buffer("stay.rs".into(), "", true);
    h.settle();
    h.app.execute_command(CommandId::PIN_EDITOR);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    assert!(h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().is_sticky);
    h.type_text("draft");
    h.settle();
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(h.app.pending_close_group.is_none());
    assert_eq!(h.app.active_buffer_id(), Some(ordinary));
    h.app.execute_command(CommandId::CLOSE_ALL_EDITORS);
    assert!(h.app.pending_close_group.is_none());
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("draft".into(), true)));
    let group = h.app.editor_groups.active_group().unwrap();
    assert_eq!(group.tabs.len(), 1);
    assert!(group.tabs[0].is_sticky);
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.editor.preventPinnedEditorClose":"never"}"#), None,
    ).unwrap();
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(h.app.pending_close_group.as_ref().unwrap().dirty_titles, ["stay.rs"]);
}

#[test]
fn an_old_discard_does_not_close_a_reopened_buffer_with_the_same_path() {
    use rscode_workbench::DirtyGroupCloseAction;
    use rscode_workspace::CommandId;

    let mut h = desktop();
    h.app.open_memory_buffer("draft.rs".into(), "", false);
    h.settle();
    h.type_text("first");
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(h.app.pending_close_group.is_some());
    let replacement = h.app.open_memory_buffer("draft.rs".into(), "second", false);
    h.app.resolve_pending_group_close(DirtyGroupCloseAction::DontSave);
    assert_eq!(h.app.active_buffer_id(), Some(replacement));
    assert_eq!(h.app.buffer_text_and_dirty(replacement), Some(("second".into(), false)));
}

#[test]
fn open_editors_chord_reveals_and_expands_the_pane() {
    use cpui::Shortcut;
    use rscode_workbench::explorer::ExplorerPaneId::OpenEditors;
    use rscode_workbench::focus_zone::{FocusZone, current_focus_zone};

    let mut h = desktop();
    h.app.explorer_panes.set_visible(OpenEditors, false);
    h.app.explorer_panes.set_expanded(OpenEditors, false);
    h.shortcut(Shortcut::command('k'));
    h.shortcut(Shortcut::new('e'));
    h.settle();
    assert!(h.app.explorer_panes.is_visible(OpenEditors));
    assert!(h.app.explorer_panes.is_expanded(OpenEditors));
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
}

#[test]
fn closing_a_shared_group_only_confirms_the_last_dirty_copy() {
    use rscode_workspace::CommandId;

    let mut h = desktop();
    h.app.force_close_editor_group(h.app.editor_groups.active_group_id);
    let id = h.app.open_memory_buffer("shared.rs".into(), "", false);
    h.settle();
    h.type_text("draft");
    h.settle();
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    assert!(h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().is_dirty);
    h.shortcut(cpui::Shortcut::command('k'));
    h.shortcut(cpui::Shortcut::new('w'));
    h.settle();
    assert!(h.app.pending_close_group.is_none());
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("draft".into(), true)));
    h.app.execute_command(CommandId::CLOSE_EDITOR_GROUP);
    assert_eq!(h.app.pending_close_group.as_ref().unwrap().dirty_titles, ["shared.rs"]);
}
