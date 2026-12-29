//! More Explorer and extension cases from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/explorer_more/timeline.rs"]
mod timeline;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    QuickInputAction, ViewContainerId, ViewSlot, WorkbenchApp,
    vsc_ui::floating_menu::active_menu_rect,
};
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut, wait_for};

fn project() -> Fixture {
    let t = fixture();
    let repo = t.0.join("repo");
    fs::create_dir_all(repo.join("sub")).unwrap();
    fs::create_dir(t.0.join("extensions")).unwrap();
    fs::write(repo.join("a.txt"), "hello").unwrap();
    t
}

fn window(t: &Fixture) -> Desktop {
    let mut app = WorkbenchApp::with_options(
        vec![t.0.join("repo")],
        Platform::MacOs,
        Some(t.0.join("settings.json")),
        Some(t.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(t.0.join("History"));
    app.set_extensions_dir(t.0.join("extensions"));
    let mut h = desktop(app);
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h
}

fn install(t: &Fixture, h: &mut Desktop, publisher: &str, name: &str, contributes: Value) {
    let pkg =
        t.0.join("extensions")
            .join(format!("{publisher}.{name}"))
            .join("extension");
    fs::create_dir_all(&pkg).unwrap();
    let manifest =
        json!({"publisher":publisher,"name":name,"version":"1.0.0","contributes":contributes});
    fs::write(pkg.join("package.json"), manifest.to_string()).unwrap();
    h.app.refresh_installed_extensions();
    wait_for(h, |a| a.extensions.installed.len() == 1);
    h.settle();
    assert!(!h.app.extensions.installed[0].disabled);
}

fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn row(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(h, side(h), name))
}
fn labels(h: &Desktop, r: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| r.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn click(h: &mut Desktop, name: &str) {
    h.click_at(row(h, name));
    h.settle();
}
fn menu(h: &mut Desktop, name: &str) -> Vec<String> {
    h.secondary_click_at(row(h, name));
    h.settle();
    let items = labels(h, active_menu_rect().unwrap());
    h.key(Key::Escape);
    h.settle();
    items
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_context_preview_follows_clicked_resource() {
    let t = project();
    let mut h = window(&t);
    install(
        &t,
        &mut h,
        "test",
        "text",
        json!({
            "commands":[{"command":"text.preview","title":"Open Text Preview"}],
            "menus":{"explorer/context":[{"command":"text.preview","group":"navigation","when":"resourceExtname == .txt && resourceFilename == a.txt"}]}
        }),
    );
    assert_eq!(
        h.app.extensions.installed[0]
            .pkg
            .contributes
            .menus
            .explorer_context
            .len(),
        1
    );
    let file = menu(&mut h, "a.txt");
    let folder = menu(&mut h, "sub");
    assert!(file.iter().any(|s| s == "Open With..."));
    assert!(folder.iter().any(|s| s.starts_with("New File")));
    let title = "Open Text Preview";
    let visible = [file, folder].map(|items| items.iter().any(|s| s == title));
    assert!(
        visible == [true, false],
        "[RK-8400] Open Text Preview on a.txt and sub should follow the clicked filename and extension, got {visible:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn palette_lists_contributed_gitignore_once_with_canonical_title() {
    let t = project();
    let mut h = window(&t);
    const ADD: &str = "gitignore.addgitignore";
    install(
        &t,
        &mut h,
        "codezombiech",
        "gitignore",
        json!({"commands":[{"command":ADD,"title":"Add gitignore"}]}),
    );
    assert_eq!(
        h.app.extensions.installed[0].pkg.contributes.commands[0].command,
        ADD
    );
    shortcut(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    h.type_text("gitignore");
    h.settle();
    let titles: Vec<_> = h
        .app
        .quick_input_items()
        .into_iter()
        .filter(|item| matches!(item.action, QuickInputAction::RunCommand(id) if id.0==ADD))
        .map(|i| i.label)
        .collect();
    assert!(
        titles == ["Add Gitignore"],
        "[RK-8401] The contributed gitignore.addgitignore should appear once with canonical title Add Gitignore, got {titles:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn extension_tree_welcome_follows_empty_row_transitions() {
    use rscode_ext_host::{ExtensionTreeRow, PureCpuExtensionUiOp};
    let t = project();
    let mut h = window(&t);
    const VIEW: &str = "test.tree";
    install(
        &t,
        &mut h,
        "test",
        "trees",
        json!({
            "views":{"explorer":[{"id":VIEW,"name":"Test Tree"}]},
            "viewsWelcome":[{"view":VIEW,"contents":"[$(github) Add Account](command:test.add)"}]
        }),
    );
    assert_eq!(
        h.app.extensions.installed[0].pkg.contributes.views["explorer"][0].id,
        VIEW
    );
    let publish = |h: &mut Desktop, rows| {
        h.app.ext_ui_mut().apply_ui_op(
            "test.trees",
            PureCpuExtensionUiOp::PublishTreeViewRows {
                view_id: VIEW.into(),
                rows,
            },
        );
        h.settle();
    };
    publish(&mut h, vec![]);
    h.app.view_containers.sync_extension_trees(&[VIEW.into()]);
    let view = ViewContainerId::ExtensionTree(VIEW.into());
    h.app
        .move_view_to_slot(view.clone(), ViewSlot::SecondarySideBar);
    h.app.view_containers.set_active(&view);
    h.settle();
    let shown = |h: &Desktop| labels(h, h.app.last_layout.secondary_side_bar_rect.unwrap());
    let github = icon("github");
    let initial = shown(&h).contains(&github);
    publish(
        &mut h,
        vec![ExtensionTreeRow {
            id: "a".into(),
            label: "a".into(),
            depth: 0,
            description: None,
            expandable: false,
            expanded: false,
            command: None,
        }],
    );
    let filled = shown(&h);
    assert!(filled.iter().any(|s| s == "a"));
    let visibility = [initial, filled.contains(&github)];
    assert!(
        visibility == [true, false],
        "[RK-8404] Tree welcome GitHub icon should appear for an empty provider and hide when populated, got {visibility:?}"
    );
}

fn background(h: &Desktop, name: &str) -> u32 {
    let s = h.snapshot();
    let (_, y) = row(h, name);
    s.pixels[y as usize * s.width as usize + (side(h).right() - 42.) as usize]
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_command_click_toggles_the_second_row_on_macos() {
    let t = project();
    let mut h = window(&t);
    h.leave();
    h.settle();
    let paths = ["sub", "a.txt"];
    let before = paths.map(|p| background(&h, p));
    let selected = |h: &Desktop| {
        paths
            .into_iter()
            .zip(before)
            .filter(|(p, old)| background(h, p) != *old)
            .count()
    };
    click(&mut h, "sub");
    h.leave();
    h.settle();
    let first = selected(&h);
    let toggles = [0, 1].map(|_| {
        h.hold_command(true);
        click(&mut h, "a.txt");
        h.hold_command(false);
        h.leave();
        h.settle();
        selected(&h)
    });
    assert!(
        first == 1 && toggles == [2, 1],
        "[RK-8405] Explorer row fills should mark sub then add and remove a.txt with Cmd-click, counts {first} and {toggles:?}"
    );
}
