//! Pinned workbench tree, testing context and search assertions from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Rect;
use cpui_test::Role;
use rscode_ext_host::{
    CapabilityPolicy, ExtensionTreeRow, PureCpuExtensionUiOp, WasmiSandboxLimits,
};
use rscode_workbench::{ViewContainerId, ViewSlot, WorkbenchApp, menus::eval_menu_when};
use rscode_workspace::Platform;
use std::{fs, path::Path, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut, wait_for};

fn app(tmp: &Fixture, folder: bool) -> WorkbenchApp {
    let paths = folder.then(|| tmp.0.join("folder")).into_iter().collect();
    let mut app = WorkbenchApp::with_options(
        paths,
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    app
}

#[test]
#[ignore = "explicit difference suite"]
fn testing_context_before_controller_registration() {
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    let env = h.app.menu_when_env();
    shortcut(&mut h, "cmd-shift-p");

    assert!(h.app.quick_input_open);
    assert!(
        !h.app
            .quick_input_items()
            .iter()
            .any(|item| matches!(item.action,rscode_workbench::QuickInputAction::RunCommand(cmd) if cmd.0=="workbench.view.testing.focus"))
    );
    assert!(!env.lookup_bool("testing.canRefresh"));
    assert!(
        eval_menu_when(Some("testing.providerCount == 0"), &env),
        "[RK-2201] workbench context did not resolve testing.providerCount == 0 without controllers"
    );
}

const VIEW: &str = "test.tree";
fn publish(h: &mut Desktop, rows: Vec<ExtensionTreeRow>) {
    h.app.ext_ui_mut().apply_ui_op(
        "trees",
        PureCpuExtensionUiOp::PublishTreeViewRows {
            view_id: VIEW.into(),
            rows,
        },
    );
    h.settle();
}
fn row(id: &str, depth: u16) -> ExtensionTreeRow {
    ExtensionTreeRow {
        id: id.into(),
        label: id.into(),
        description: None,
        depth,
        expandable: false,
        expanded: false,
        command: None,
    }
}
fn show(h: &mut Desktop) {
    h.app.view_containers.sync_extension_trees(&[VIEW.into()]);
    let view = ViewContainerId::ExtensionTree(VIEW.into());
    h.app
        .move_view_to_slot(view.clone(), ViewSlot::SecondarySideBar);
    h.app.view_containers.set_active(&view);
    h.settle();
    assert_eq!(
        h.app
            .view_containers
            .active_view(ViewSlot::SecondarySideBar),
        Some(&view)
    );
}
fn bounds(h: &Desktop) -> Rect {
    h.app.last_layout.secondary_side_bar_rect.unwrap()
}
fn text(h: &Desktop, s: &str) -> Rect {
    label(h, bounds(h), s)
}
fn is_shown(h: &Desktop, s: &str) -> bool {
    let area = bounds(h);
    h.all(Role::Label)
        .into_iter()
        .any(|el| el.name() == Some(s) && area.contains(el.center().0, el.center().1))
}

#[test]
fn tree_root_and_child_rows_after_provider_update() {
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    let mut a = row("a", 0);
    a.expandable = true;
    publish(&mut h, vec![a.clone(), row("b", 0)]);
    show(&mut h);
    let root = text(&h, "a");
    let second = text(&h, "b");
    assert!(root.y < second.y);
    assert!(!is_shown(&h, "a/1"));
    assert!(is_shown(&h, &icon("chevron-right")));
    a.expanded = true;
    publish(&mut h, vec![a, row("a/1", 1), row("b", 0)]);
    let (root, child, second) = (text(&h, "a"), text(&h, "a/1"), text(&h, "b"));
    assert!(root.y < child.y && child.y < second.y);
    assert!(child.x > second.x);
    assert!(is_shown(&h, &icon("chevron-down")));
}

#[test]
fn tree_update_while_hidden_visible_on_reopen() {
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    publish(&mut h, vec![]);
    show(&mut h);
    assert!(!is_shown(&h, "a"));
    shortcut(&mut h, "cmd-alt-b");
    assert!(h.app.last_layout.secondary_side_bar_rect.is_none());
    publish(&mut h, vec![row("a", 0)]);
    assert!(h.app.last_layout.secondary_side_bar_rect.is_none());
    shortcut(&mut h, "cmd-alt-b");
    assert!(is_shown(&h, "a"));
}

// A tiny UI-only guest. activate registers test.resolved and on_command
// registers test.ran. A second registration confirms execution in wasmi,
// independently of the workbench remembering the last command ID.
fn command_guest() -> Vec<u8> {
    fn section(out: &mut Vec<u8>, id: u8, data: &[u8]) {
        assert!(data.len() < 128);
        out.extend_from_slice(&[id, data.len() as u8]);
        out.extend_from_slice(data);
    }
    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    // register_command(i32, i32, i32, i32) -> i32, guest () -> ()
    section(
        &mut wasm,
        1,
        &[2, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 0],
    );
    section(&mut wasm, 2, b"\x01\x06rscode\x10register_command\0\0");
    section(&mut wasm, 3, &[2, 1, 1]);
    section(&mut wasm, 5, &[1, 0, 1]);
    section(
        &mut wasm,
        7,
        b"\x03\x06memory\x02\0\x08activate\0\x01\x0aon_command\0\x02",
    );
    let mut code = vec![2];
    let mut data = vec![1, 0, 0x41, 0, 0x0b, 0];
    for name in ["test.resolved", "test.ran"] {
        let start = data[5];
        let len = name.len() as u8;
        // i32.const for both (ptr,len) pairs, call import #0, drop, end
        let body = [
            0, 0x41, start, 0x41, len, 0x41, start, 0x41, len, 0x10, 0, 0x1a, 0x0b,
        ];
        code.push(body.len() as u8);
        code.extend_from_slice(&body);
        data.extend_from_slice(name.as_bytes());
        data[5] += len;
    }
    section(&mut wasm, 10, &code);
    section(&mut wasm, 11, &data);
    wasm
}

#[test]
fn tree_click_dispatches_resolved_row_command() {
    let tmp = fixture();
    let mut a = app(&tmp, false);
    a.load_wasm_extension(
        "trees",
        command_guest(),
        CapabilityPolicy::ui_only(),
        WasmiSandboxLimits::default(),
    )
    .unwrap();
    a.invoke_wasm_extension("trees", "activate").unwrap();
    let mut h = desktop(a);
    wait_for(&mut h, |app| {
        app.commands.resolve_id("test.resolved").is_some()
    });
    let mut b = row("b", 0);
    b.command = Some("test.resolved".into());
    publish(&mut h, vec![row("a", 0), b]);
    show(&mut h);
    let b = center(text(&h, "b"));
    assert!(h.app.commands.resolve_id("test.ran").is_none());
    h.click_at(b);
    h.settle();
    assert_eq!(
        h.app.ext_ui().last_invoked_command.as_deref(),
        Some("test.resolved")
    );
    wait_for(&mut h, |app| app.commands.resolve_id("test.ran").is_some());
}

#[test]
fn tree_pointer_reveals_vertical_scrollbar() {
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    publish(&mut h, (0..50).map(|i| row(&format!("i{i}"), 0)).collect());
    show(&mut h);
    let area = bounds(&h);
    let top = text(&h, "i0");
    h.move_to((50., 50.));
    h.advance(Duration::from_millis(1700));
    h.settle();
    let before = h.snapshot().pixels.clone();
    h.move_to(center(area));
    h.advance(Duration::from_millis(250));
    h.settle();
    let after = h.snapshot();
    // At the top of the list, far from the hovered row, the only changed
    // pixels at the trailing edge should be those of the scrollbar thumb.
    let count = (top.y as usize..top.y as usize + 100)
        .filter(|y| {
            let start = *y * after.width as usize + area.right() as usize - 20;
            before[start..start + 20] != after.pixels[start..start + 20]
        })
        .count();
    assert!(
        count >= 90,
        "expected a visible thumb over the tree, changed {count} rows"
    );
}

fn search_setup() -> (Fixture, Desktop) {
    let tmp = fixture();
    let dir = tmp.0.join("folder");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), "alpha beta\nAlpha\n").unwrap();
    fs::write(dir.join("sub/b.txt"), "alphabet alpha\n").unwrap();
    let mut h = desktop(app(&tmp, true));
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|index| index.file_count() == 2)
    });
    (tmp, h)
}
fn files(h: &Desktop) -> Vec<(String, usize)> {
    let mut groups = h
        .app
        .search_view
        .results
        .groups()
        .iter()
        .map(|g| {
            (
                g.rel_path.to_string_lossy().replace('\\', "/"),
                g.matches.len(),
            )
        })
        .collect::<Vec<_>>();
    groups.sort();
    groups
}
fn full() -> Vec<(String, usize)> {
    vec![("a.txt".into(), 2), ("sub/b.txt".into(), 2)]
}
fn short_list(h: &mut Desktop) {
    shortcut(h, "cmd-shift-f");
    h.type_text("alph");
    wait_for(h, |app| !app.search_view.is_searching());
    assert_eq!(files(h), full());
    h.app
        .search_view
        .results
        .dismiss_file(Path::new("sub/b.txt"));
    assert_eq!(files(h), [("a.txt".to_owned(), 2)]);
}
#[test]
fn tree_refresh_search_rechecks_the_whole_folder() {
    let (_tmp, mut h) = search_setup();
    short_list(&mut h);
    h.app.search_view.query = "alpha".into();
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let at = center(label(&h, side, &icon("refresh")));
    h.click_at(at);
    wait_for(&mut h, |app| !app.search_view.is_searching());
    assert_eq!(h.app.search_view.query, "alpha");
    assert_eq!(files(&h), full());
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_enter_search_rechecks_the_whole_folder() {
    let (_tmp, mut h) = search_setup();
    short_list(&mut h);
    h.app.search_view.query = "alpha".into();
    h.settle();
    assert!(h.app.search_view.input_focused);
    assert_eq!(h.app.search_view.query, "alpha");
    assert_eq!(files(&h), [("a.txt".into(), 2)]);
    h.key(cpui::Key::Enter);
    h.settle();
    assert_eq!(h.app.search_view.query, "alpha");
    wait_for(&mut h, |app| !app.search_view.is_searching());
    let found = files(&h);
    assert!(
        found == full(),
        "[RK-2202] Enter after a shortened alph result expected two alpha files, got {found:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_only_open_search_reports_removed_folder() {
    let (tmp, mut h) = search_setup();
    let outside = tmp.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let path = outside.join("only.txt");
    fs::write(&path, "alpha").unwrap();
    assert!(h.app.open_file(&path, false));
    h.settle();
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "alpha"
    );
    fs::remove_dir_all(&outside).unwrap();
    h.app.search_view.only_open_editors = true;
    h.app.search_view.query = "alpha".into();
    h.app.start_project_search();
    wait_for(&mut h, |app| !app.search_view.is_searching());
    let expected = format!("Search path not found: {}", outside.display());
    assert!(
        h.app.search_view.error.as_ref() == Some(&expected),
        "[RK-2203] onlyOpenEditors did not identify the missing parent folder of only.txt"
    );
}

#[test]
fn tree_replace_during_search_changes_only_visible_matches() {
    use std::sync::{Arc, Mutex, mpsc};
    let (tmp, mut h) = search_setup();
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    shortcut(&mut h, "cmd-shift-f");
    h.app.search_view.query = "alpha".into();
    h.app.search_view.replace_text = "omega".into();
    h.app.search_view.replace_expanded = true;
    let query = h.app.search_view.build_query();
    let content = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .rope()
        .to_string();
    let open_matches = rscode_workbench::search_view::search_in_memory_sources(
        &query,
        &[("a.txt".into(), content)],
    )
    .unwrap();

    // Hold the search at its first worker wakeup. Only the open editor's
    // matches are published, while the pending job owns the rest.
    let gate = Arc::new(Mutex::new(()));
    let pause = gate.lock().unwrap();
    let release = gate.clone();
    let (sent, wake) = mpsc::channel();
    let job = h
        .app
        .workspace_index
        .as_ref()
        .unwrap()
        .spawn_project_search(
            query,
            Box::new(move || {
                let _ = sent.send(());
                drop(release.lock());
            }),
        )
        .unwrap();
    h.app.search_view.set_active_job(job);
    wake.recv_timeout(Duration::from_secs(10)).unwrap();
    h.app.search_view.results.ingest(open_matches);
    assert!(h.app.search_view.is_searching());
    assert_eq!(files(&h), [("a.txt".to_owned(), 2)]);
    let count = h.app.execute_project_replace_all();
    drop(pause);
    // Wait until the last worker drops the callback so no thread outlives its files.
    loop {
        match wake.recv_timeout(Duration::from_secs(10)) {
            Ok(()) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("search worker did not drop its callback")
            }
        }
    }
    assert_eq!(count, 2);
    let dir = tmp.0.join("folder");
    assert_eq!(
        fs::read_to_string(dir.join("a.txt")).unwrap(),
        "omega beta\nomega\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("sub/b.txt")).unwrap(),
        "alphabet alpha\n"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn tree_scm_has_nested_folders_to_collapse() {
    use rscode_workspace::{GitFileStatus, GitScmSnapshot, ScmFileEntry};
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    let paths = [
        "b.txt",
        "src/deep/x.ts",
        "src/deep/y.ts",
        "a.txt",
        "lib/one.ts",
        "lib/sub/two.ts",
        "lib/sub/more/three.ts",
        "lib/sub/more/four.ts",
        "lib/z.ts",
    ];
    let entries = paths
        .into_iter()
        .map(|path| ScmFileEntry {
            rel_path: path.into(),
            old_path: None,
            status: GitFileStatus::Modified,
            staged: false,
        })
        .collect();
    h.app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("main".into()),
        working_tree: entries,
        ..Default::default()
    });
    shortcut(&mut h, "ctrl-shift-g");
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let (x, y) = center(label(&h, area, &icon("refresh")));
    h.click_at((x + 24., y));
    h.settle();
    let menu = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    h.click_at(center(label(&h, menu, "View as Tree")));
    h.settle();
    assert!(h.app.scm_view().view_as_tree);
    assert!(label(&h, area, "three.ts").w > 0.);
    let folders = ["src", "deep", "src/deep", "lib", "sub", "more"];
    let rows = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            area.contains(e.center().0, e.center().1)
                && e.name().is_some_and(|name| folders.contains(&name))
        })
        .count();
    assert!(
        rows >= 4,
        "[RK-2204] nested SCM tree expected at least 4 folder rows before collapse, found {rows}"
    );
}

fn focused(h: &Desktop) -> Option<&Path> {
    let id = h.app.explorer_panes.ux.focused_node_id?;
    h.app
        .workspace_index
        .as_ref()?
        .compact_tree_rows()
        .iter()
        .find(|r| r.node_id == id)
        .map(|r| r.rel_path.as_path())
}
fn explorer() -> (Fixture, Desktop) {
    let tmp = fixture();
    let folder = tmp.0.join("folder");
    fs::create_dir_all(folder.join("deep")).unwrap();
    fs::create_dir_all(folder.join("User")).unwrap();
    fs::write(folder.join("a.txt"), "a").unwrap();
    for index in 0..200 {
        fs::write(folder.join(format!("deep/f{index:03}.txt")), "").unwrap();
    }
    let mut h = desktop(app(&tmp, true));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 201)
    });
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, side, "deep")));
    h.settle();
    h.secondary_click_at(center(label(&h, side, "f001.txt")));
    h.settle();
    h.key(cpui::Key::Escape);
    h.settle();
    assert_eq!(focused(&h), Some(Path::new("deep/f001.txt")));
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_list_scroll_down_ten_pixels() {
    let (_tmp, mut h) = explorer();
    assert_eq!(h.app.explorer_panes.ux.scroll_y, 0.);
    h.app
        .execute_command(rscode_workspace::CommandId("list.scrollDown"));
    h.settle();
    let y = h.app.explorer_panes.ux.scroll_y;
    assert!(
        y == 10.,
        "[RK-2206] list.scrollDown expected 10 px, got {y}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_list_focus_parent() {
    let (_tmp, mut h) = explorer();
    h.app
        .execute_command(rscode_workspace::CommandId("list.focusParent"));
    h.settle();
    let path = focused(&h);
    assert!(
        path == Some(Path::new("deep")),
        "[RK-2207] list.focusParent expected deep, got {path:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_sticky_parent_after_scroll() {
    let (_tmp, mut h) = explorer();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let before = label(&h, side, "deep");
    h.scroll_at(center(side), 0., 300.);
    h.settle();
    assert_eq!(h.app.explorer_panes.ux.scroll_y, 300.);
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|el| el.name() == Some("deep") && (el.rect().y - before.y).abs() < 1.),
        "[RK-2208] deep did not stick to the top at scroll 300"
    );
    h.click_at(center(before));
    h.settle();
    let y = h.app.explorer_panes.ux.scroll_y;
    assert!(
        y == 0.,
        "[RK-2208] click on sticky deep expected scroll 0, got {y}"
    );
    assert!(
        focused(&h) == Some(Path::new("deep"))
            && h.all(Role::Label)
                .iter()
                .any(|el| el.name() == Some("f001.txt")),
        "[RK-2208] clicking sticky deep should focus it and keep it expanded"
    );
}
#[test]
fn tree_wheel_after_down_key() {
    let (_tmp, mut h) = explorer();
    h.key(cpui::Key::Down);
    h.settle();
    h.scroll_at(center(h.app.last_layout.side_bar_rect.unwrap()), 0., 50.);
    h.settle();
    assert_eq!(h.app.explorer_panes.ux.scroll_y, 50.);
}
#[test]
fn tree_paints_only_viewport() {
    let (_tmp, mut h) = explorer();
    let painted =
        |h: &Desktop, name: &str| h.all(Role::Label).iter().any(|el| el.name() == Some(name));
    assert!(painted(&h, "f000.txt") && !painted(&h, "f149.txt"));
    h.scroll_at(center(h.app.last_layout.side_bar_rect.unwrap()), 0., 3300.);
    h.settle();
    assert!(painted(&h, "f149.txt") && !painted(&h, "f000.txt"));
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_debug_console_panel_tabs() {
    let tmp = fixture();
    let mut h = desktop(app(&tmp, false));
    let editors = h.app.editor_groups.active_group().unwrap().tabs.len();
    h.app.execute_command(rscode_workspace::CommandId(
        "workbench.debug.action.toggleRepl",
    ));
    h.settle();
    assert!(
        h.app.panel_visible
            && h.app.panel_tab == rscode_workbench::PanelTab::DebugConsole
            && h.app.editor_groups.active_group().unwrap().tabs.len() == editors,
        "[RK-2209] toggleRepl did not open Debug Console in the panel without adding editors"
    );
    let tabs = h
        .app
        .view_containers
        .views_in(ViewSlot::Panel)
        .iter()
        .map(ViewContainerId::title)
        .collect::<Vec<_>>();
    assert!(
        tabs == ["Problems", "Output", "Debug Console", "Terminal"],
        "[RK-2209] initial panel tabs differ, got {tabs:?}"
    );
}
