use super::support::{Desktop, Fixture, center, icon};
use super::tab_fixture::{files, grid, run};
use super::{active, labels};
use cpui::{Font, FontKind, Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    settings_editor::SettingsScopeTab, vsc_ui::floating_menu::active_menu_rect,
};
use rscode_workspace::CommandId;
use std::{fs, path::Path, time::Duration};

const TAB_LABELS: [&str; 6] = [".gitignore", "a.ts", "b.tsx", "d.py", "Dockerfile", "e.rs"];
#[derive(Default)]
struct LabelRow([f32; 6]);

impl cpui::App for LabelRow {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        ui.row().gap(0).children(|ui| {
            for (i, label) in TAB_LABELS.iter().enumerate() {
                self.0[i] = ui
                    .font_system()
                    .measure(Font::new(FontKind::Ui, 13.), label);
                ui.text(*label).text_size(13).font(FontKind::Ui);
            }
        });
    }
}
// The source test also uses an isolated six-label row rather than tabs with icons.
#[test]
#[ignore = "explicit difference suite"]
fn six_tab_labels_end_at_the_sum_of_shaped_widths() {
    let mut h = cpui_test::Harness::new(LabelRow::default());
    h.settle();
    let row = h.all(Role::Label);
    assert_eq!(row.len(), TAB_LABELS.len());
    let mut end = row[0].rect().x;
    for (i, name) in TAB_LABELS.iter().enumerate() {
        let rect = row[i].rect();
        assert_eq!(row[i].name(), Some(*name));
        let shaped = h.app.0[i];
        assert!(shaped > 0.);
        end += shaped;
        assert!(
            rect.w - shaped < 0.5 && (rect.right() - end).abs() <= 0.25,
            "[RK-3080] fractional tab label {name} exceeded width or right edge tolerance"
        );
    }
}
fn workspace() -> (Fixture, Desktop) {
    let (ws, mut h) = files(0);
    for dir in ["a", "b"] {
        let path = ws.0.join(dir).join(".vscode");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("settings.json"), "{}").unwrap();
    }
    let file = ws.0.join("w.code-workspace");
    fs::write(&file, r#"{"folders":[{"path":"a"},{"path":"b"}]}"#).unwrap();
    h.app.open_workspace_file(&file).unwrap();
    h.frame();
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 2);
    (ws, h)
}
fn title(h: &Desktop) -> Rect {
    let mut r = h.app.last_layout.editor_rect;
    r.h = 35.;
    r
}
fn action(h: &Desktop) -> Option<(f32, f32)> {
    let strip = title(h);
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            strip.contains(e.center().0, e.center().1) && e.name() == Some(&icon("go-to-file"))
        })
        .map(|e| e.center())
}
#[test]
fn workspace_folder_settings_open_as_a_regular_editor_from_the_file_tree() {
    let (_ws, mut h) = workspace();
    let id = h.app.multi_root().roots()[0].id;
    assert!(
        h.app
            .open_file_in_root(id, Path::new(".vscode/settings.json"), false)
    );
    h.settle();
    assert!(!h.app.preferences_modal_open());
    assert!(active(&h).rel_path.ends_with("a/.vscode/settings.json"));
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_folder_settings_title_reopens_the_owning_folder_in_settings() {
    let (_ws, mut h) = workspace();
    let id = h.app.multi_root().roots()[1].id;
    assert!(
        h.app
            .open_file_in_root(id, Path::new(".vscode/settings.json"), false)
    );
    h.settle();
    assert!(active(&h).rel_path.ends_with("b/.vscode/settings.json"));
    let Some(at) = action(&h) else {
        panic!("[RK-3081] missing Open Settings (UI) action on folder settings.json")
    };
    h.click_at(at);
    h.settle();
    assert_eq!(h.app.settings_editor.scope_tab, SettingsScopeTab::Folder);
    assert_eq!(h.app.settings_editor.active_folder_root, Some(id));
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_file_title_reopens_workspace_settings() {
    let (_ws, mut h) = workspace();
    assert!(h.app.open_workspace_config_file());
    h.settle();
    assert!(active(&h).rel_path.ends_with("w.code-workspace"));
    let Some(at) = action(&h) else {
        panic!("[RK-3082] missing Open Settings (UI) action on the workspace file")
    };
    h.click_at(at);
    h.settle();
    assert_eq!(h.app.settings_editor.scope_tab, SettingsScopeTab::Workspace);
}
#[test]
#[ignore = "explicit difference suite"]
fn unpin_hover_returns_after_dismissing_the_tab_menu() {
    let (_ws, mut h) = files(2);
    run(&mut h, CommandId("workbench.action.pinEditor"));
    assert_eq!(active(&h).title, "b.txt");
    let strip = title(&h);
    let action = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            strip.contains(e.center().0, e.center().1) && matches!(e.name(), Some("\u{ecee}" | "×"))
        })
        .unwrap()
        .center();
    let visible = |h: &Desktop| {
        labels(h, Rect::new(0., 0., 1024., 768.))
            .iter()
            .any(|s| s.contains("Unpin Editor"))
    };
    h.move_to(action);
    h.advance(Duration::from_millis(1500));
    h.settle();
    let initial = visible(&h);
    h.secondary_click_at(action);
    h.settle();
    let menu = active_menu_rect().is_some();
    h.key(Key::Escape);
    h.frame();
    h.frame();
    h.advance(Duration::from_millis(1500));
    h.settle();
    let restored = visible(&h);
    assert!(
        initial && menu && restored,
        "[RK-3083] unpin hover before={initial} menu={menu} after={restored}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_a_terminal_tab_into_the_right_editor_group_removes_it_from_the_panel() {
    let (_ws, mut h) = files(1);
    run(&mut h, CommandId::SPLIT_EDITOR);
    run(&mut h, CommandId("workbench.action.lockEditorGroup"));
    super::click_tab(&mut h, "a.txt");
    assert_eq!(grid(&h).1, 0);
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    assert_eq!(h.app.terminals().len(), 1);
    run(&mut h, CommandId::TERMINAL_NEW);
    assert_eq!(h.app.terminals().len(), 2);
    assert!(h.app.terminals().iter().all(|t| t.child_pid().is_none()));
    let first = h.app.terminals()[0].id;
    let second = h.app.terminals()[1].id;
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    let terminal = icon("terminal");
    let from = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            e.name() == Some(terminal.as_str())
                && e.center().0 > pane.right()
                && e.center().1 > pane.y
        })
        .map(|e| e.center())
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let area = h.app.last_layout.editor_rect;
    let to = (area.x + area.w * 0.75, center(area).1);
    h.move_to(from);
    h.press_at(from);
    for point in [
        (from.0 - 10., from.1 - 10.),
        (from.0 - 20., from.1 - 60.),
        (to.0 - 5., to.1),
        to,
    ] {
        h.move_to(point);
    }
    h.release_at(to);
    h.settle();
    let groups = h.app.terminal_split_groups();
    let alive = h.app.terminals().iter().any(|t| t.id == first);
    let actual = grid(&h);
    assert!(
        groups.len() == 1 && groups[0].session_ids == [second] && alive && actual.0[1].len() == 2,
        "[RK-3084] terminal drag left {} panel groups, original alive={alive}, editor groups {actual:?}",
        groups.len()
    );
}
