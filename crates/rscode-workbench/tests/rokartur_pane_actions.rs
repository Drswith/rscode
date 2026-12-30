//! Pane layout, view visibility, Outline and activity checks from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};
use rscode_workbench::{
    ExplorerPaneId as Pane,
    vsc_ui::{
        PaneDescriptor, compute_pane_heights,
        floating_menu::{VscMenuEntry as Entry, active_menu_entries},
    },
};
use rscode_workspace::{CommandId, GitFileStatus, GitScmSnapshot, RootId, ScmFileEntry};
use support::{Desktop, center, icon, sample, workspace};

fn pane(key: &'static str, expanded: bool, ratio: f32, min_body_h: f32) -> PaneDescriptor<'static> {
    PaneDescriptor {
        key,
        title: key,
        expanded,
        ratio,
        min_body_h,
    }
}

fn heights<const N: usize>(descriptors: [PaneDescriptor<'_>; N]) -> [f32; N] {
    let mut body = [0.; N];
    compute_pane_heights(662., 28., &descriptors, &mut body);
    body.map(|n| n + 28.)
}

fn click_header(h: &mut Desktop, index: usize) {
    let r = h.app.explorer_panes.stack.header_rects[index];
    h.click_at((r.x + 40., center(r).1));
    h.settle();
}

fn explorer_heights(h: &Desktop) -> [f32; 3] {
    let state = &h.app.explorer_panes;
    heights([Pane::Folders, Pane::Outline, Pane::Timeline].map(|p| {
        pane(
            p.key(),
            state.is_expanded(p),
            state.ratio(p),
            p.min_body_height(),
        )
    }))
}

fn rendered_heights(h: &Desktop) -> [f32; 3] {
    let stack = &h.app.explorer_panes.stack;
    std::array::from_fn(|i| stack.body_rects[i].h + stack.header_rects[i].h)
}

fn explorer_at_reference_height() -> Desktop {
    // view_panes.rs uses a 662px stack for both the sash drag and the size assertions.
    let mut h = sample();
    h.resize(1024, 762);
    h.settle();
    assert_eq!(h.app.explorer_panes.stack.last_total_height, 662.);
    h
}

#[test]
fn expanding_outline_and_timeline_gives_each_its_header_and_minimum_body_as_the_reference_does() {
    let mut h = explorer_at_reference_height();
    click_header(&mut h, 1);
    click_header(&mut h, 2);
    for p in [Pane::Outline, Pane::Timeline] {
        assert!(h.app.explorer_panes.is_expanded(p));
    }
    let sizes = explorer_heights(&h);
    assert_eq!(rendered_heights(&h), sizes);
    h.app.explorer_panes.set_expanded(Pane::Timeline, true);
    assert_eq!(sizes, explorer_heights(&h));
    assert!(
        sizes == [366., 148., 148.],
        "Expanding Outline and Timeline in 662px should produce [366, 148, 148], got {sizes:?}"
    );
}

fn drag(h: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
    h.move_to(from);
    h.press_at(from);
    h.frame();
    h.move_to(to);
    h.frame();
    h.release_at(to);
    h.settle();
}

#[test]
fn a_collapsed_pane_comes_back_at_its_expanded_size() {
    let mut h = explorer_at_reference_height();
    click_header(&mut h, 1);
    let p = center(h.app.explorer_panes.stack.sash_rects[0].unwrap());
    let before = explorer_heights(&h);
    drag(&mut h, p, (p.0, p.1 - 80.));
    let resized = explorer_heights(&h);
    assert!(resized[1] > before[1]);
    click_header(&mut h, 1);
    assert_eq!(explorer_heights(&h), [606., 28., 28.]);
    click_header(&mut h, 1);
    let after = explorer_heights(&h);
    assert_eq!(resized, after);
    assert_eq!(rendered_heights(&h), after);
    assert!(
        after == [406., 228., 28.],
        "Reopening Outline after dragging the sash 80px up should restore [406, 228, 28], got {after:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drop_on_the_lower_half_puts_the_pane_after_the_target() {
    let (_ws, mut h) = workspace();
    let stack = h.app.explorer_panes.stack;
    let timeline = center(stack.header_rects[2]);
    let folder = stack.header_rects[0];
    drag(&mut h, timeline, (center(folder).0, folder.bottom() - 4.));
    let index = h
        .app
        .explorer_panes
        .visible_ordinal(Pane::Timeline, true, true);
    assert!(
        index == Some(1),
        "[RK-4404] Dropping Timeline below Folders should put it at index 1, got {index:?}"
    );
}

fn badge(n: usize) -> GitScmSnapshot {
    GitScmSnapshot {
        working_tree: (0..n)
            .map(|i| ScmFileEntry {
                rel_path: format!("file{i}.txt").into(),
                status: GitFileStatus::Modified,
                staged: false,
                old_path: None,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn progress_wins_and_numbers_add_up() {
    let mut h = sample();
    let state = h.app.scm_view_mut();
    assert_eq!(state.uncommitted_badge_str(), None);
    state.set_snapshot(badge(0));
    assert_eq!(state.uncommitted_badge_str(), None);
    state.sync_multi_repos(vec![
        (RootId(1), "a".into(), Some(badge(2))),
        (RootId(2), "b".into(), Some(badge(3))),
    ]);
    assert_eq!(state.uncommitted_badge_str(), Some("5"));
}

#[test]
#[ignore = "explicit difference suite"]
fn numbers_past_999_show_thousands() {
    let mut h = sample();
    for (n, expected) in [(999, "999"), (1000, "1K"), (1500, "1K+")] {
        h.app.scm_view_mut().set_snapshot(badge(n));
        let actual = h.app.scm_view().uncommitted_badge_str();
        assert!(
            actual == Some(expected),
            "[RK-4405] {n} pending changes should show {expected} on the activity badge, got {actual:?}"
        );
    }
}

fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn find(h: &Desktop, area: Rect, s: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name().is_some_and(|n| n.eq_ignore_ascii_case(s))
                && area.contains(e.center().0, e.center().1)
        })
        .map(|e| e.rect())
}
fn more(h: &mut Desktop) -> Vec<Entry> {
    let sb = side(h);
    h.click_at((sb.right() - 22., sb.y + 17.));
    h.settle();
    active_menu_entries()
}
fn close(h: &mut Desktop) {
    h.key(Key::Escape);
    h.settle();
}
fn item(rows: &[Entry], label: &str, checked: bool, disabled: bool) -> Option<usize> {
    rows.iter().position(|e|matches!(e,Entry::Item{label:n,checked:c,disabled:d,..} if n==label && *c==checked && *d==disabled))
}
#[test]
fn a_merged_view_without_actions_lists_the_view_toggles_flat() {
    let mut h = sample();
    h.app.explorer_panes.set_visible(Pane::Outline, false);
    h.app.explorer_panes.set_visible(Pane::Timeline, false);
    h.settle();
    assert_eq!(h.app.explorer_panes.stack.last_count, 1);
    let rows = more(&mut h);
    assert!(rows.iter().all(|e| matches!(e, Entry::Item { .. })));
    assert!(item(&rows, "Outline", false, false).is_some());
    assert!(item(&rows, "Timeline", false, false).is_some());
    let p = h.find(Role::Label, "Outline").unwrap().center();
    h.click_at(p);
    h.settle();
    assert!(h.app.explorer_panes.is_visible(Pane::Outline));
}

fn context(h: &mut Desktop, p: (f32, f32)) -> Vec<Entry> {
    h.secondary_click_at(p);
    h.settle();
    let rows = active_menu_entries();
    close(h);
    rows
}

#[test]
fn folders_visibility_menu_preserves_roots_and_can_restore_a_hidden_tree() {
    let (_ws, mut h) = workspace();
    let sb = side(&h);
    let rows = context(&mut h, (sb.x + 37., sb.y + 17.));
    assert!(item(&rows, "Folders", true, true).is_some());
    assert!(item(&more(&mut h), "Folders", true, true).is_some());
    h.click_at(h.find(Role::Label, "Folders").unwrap().center());
    h.settle();
    assert!(h.app.explorer_panes.is_visible(Pane::Folders));
    close(&mut h);
    h.app.explorer_panes.set_visible(Pane::Folders, false);
    h.settle();
    assert!(item(&more(&mut h), "Folders", false, false).is_some());
    h.click_at(h.find(Role::Label, "Folders").unwrap().center());
    h.settle();
    assert!(h.app.explorer_panes.is_visible(Pane::Folders));
}

#[test]
fn a_right_click_on_a_pane_header_hides_the_view_and_lists_the_container_toggles() {
    let (_ws, mut h) = workspace();
    let p = center(h.app.explorer_panes.stack.header_rects[1]);
    let rows = context(&mut h, p);
    let hide = item(&rows, "Hide 'Outline'", false, false);
    let order = [
        item(&rows, "Folders", true, true),
        item(&rows, "Outline", true, false),
        item(&rows, "Timeline", true, false),
    ];
    assert!(
        hide == Some(0)
            && matches!(rows.get(1), Some(Entry::Separator))
            && matches!(order,[Some(a),Some(b),Some(c)] if a<b && b<c),
        "[RK-4406] Outline context menu should begin with Hide 'Outline' and a separator then checked Folders (disabled), Outline and Timeline, got hide index {hide:?} and toggles {order:?}"
    );
}

#[test]
fn explorer_title_context_lists_views_without_a_hide_action() {
    let (_ws, mut h) = workspace();
    h.app.explorer_panes.set_visible(Pane::Outline, false);
    h.settle();
    let sb = side(&h);
    let rows = context(&mut h, (sb.x + 37., sb.y + 17.));
    let show = item(&rows, "Outline", false, false).is_some()
        && item(&rows, "Timeline", true, false).is_some();
    let hide = rows
        .iter()
        .any(|e| matches!(e,Entry::Item{label,..} if label.starts_with("Hide '")));
    assert!(
        show && !hide,
        "Explorer title context should show Outline and Timeline without a Hide action, got toggles={show} hide={hide}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_debug_container_more_actions_list_its_view_container_title_items() {
    let mut h = sample();
    h.app.execute_command(CommandId::VIEW_DEBUG);
    h.settle();
    let rows = more(&mut h);
    close(&mut h);
    let views = rows
        .iter()
        .any(|e| matches!(e,Entry::Submenu{label,..} if label=="Views"));
    assert!(
        views,
        "[RK-4408] Run and Debug More Actions should include a Views submenu headed by Debug Console, no Views submenu opened"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_launch_picker_shrinks_before_the_run_and_debug_title() {
    let (ws, mut h) = workspace();
    let name = "Launch a configuration whose name is wider than the side bar";
    let dir = ws.0.join(".vscode");
    std::fs::create_dir(&dir).unwrap();
    let data =
        serde_json::json!({"configurations":[{"name":name,"type":"node","request":"launch"}]});
    std::fs::write(dir.join("launch.json"), data.to_string()).unwrap();
    h.app.load_debug_launch_configs();
    support::wait_for(&mut h, |app| !app.debug.launch_configs.is_empty());
    assert_eq!(h.app.debug.selected_config().unwrap().name, name);
    h.app.execute_command(CommandId::VIEW_DEBUG);
    h.settle();
    let mut title = side(&h);
    title.h = 35.;
    let picker = find(&h, title, name);
    assert!(
        picker.is_some(),
        "[RK-4409] The long selected launch configuration should fit alongside Run and Debug, the picker label is absent from the title row"
    );
}

#[allow(deprecated)]
fn symbol(name: &str, kind: SymbolKind, line: u32, end: u32) -> DocumentSymbol {
    let range = Range::new(Position::new(line, 0), Position::new(end, 19));
    DocumentSymbol {
        name: name.into(),
        kind,
        detail: None,
        tags: None,
        deprecated: None,
        range,
        selection_range: range,
        children: None,
    }
}
fn outline(source: &str, syms: Vec<DocumentSymbol>) -> Desktop {
    let mut h = sample();
    let path = std::path::PathBuf::from("fixture.txt");
    h.app.open_memory_buffer(path.clone(), source, false);
    let count = syms.len();
    h.app.outline_state.set_lsp_symbols(path, syms);
    h.settle();
    click_header(&mut h, 1);
    assert!(h.app.explorer_panes.is_expanded(Pane::Outline));
    assert!(h.app.outline_state.cached_rows().len() >= count);
    h
}
fn body(h: &Desktop) -> Rect {
    h.app.explorer_panes.stack.body_rects[1]
}
fn class(name: &str, detail: Option<&str>) -> Desktop {
    let mut b = symbol(name, SymbolKind::CLASS, 0, 2);
    b.detail = detail.map(String::from);
    outline("class B {\n  run() {}\n}\n", vec![b])
}

#[test]
#[ignore = "explicit difference suite"]
fn a_row_s_contents_start_30px_into_the_row() {
    let h = class("B", None);
    let glyph = find(&h, body(&h), &icon("symbol-class")).unwrap();
    // The list has 4px outer padding on both sides, excluded from the row.
    let offset = glyph.x - (body(&h).x + 4.);
    assert!(
        offset == 30.,
        "[RK-4410] The first Outline class icon should start 30px into the row, got {offset}px"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_detail_follows_the_name_s_exact_width() {
    let h = class("Bb", Some("d"));
    let region = body(&h);
    let start = find(&h, region, &icon("symbol-class")).unwrap().x;
    let name = find(&h, region, "Bb").unwrap();
    let detail = find(&h, region, "d");
    assert!(
        detail.is_some(),
        "[RK-4411] The Outline detail d should follow Bb, only the symbol name was rendered"
    );
    let offset = detail.unwrap().x - start;
    assert!((offset - 22. - name.w - 5.85).abs() <= 0.5);
}

fn constants(count: u32, with_class: bool) -> Desktop {
    let mut source = String::new();
    let mut syms = Vec::new();
    let first = if with_class {
        source.push_str("class B {\n  run() {}\n}\n");
        let mut b = symbol("B", SymbolKind::CLASS, 0, 2);
        b.children = Some(vec![symbol("run", SymbolKind::METHOD, 1, 1)]);
        syms.push(b);
        3
    } else {
        0
    };
    for i in 0..count {
        use std::fmt::Write;
        writeln!(&mut source, "const s{i} = 1;").unwrap();
        syms.push(symbol(
            &format!("s{i}"),
            SymbolKind::CONSTANT,
            first + i,
            first + i,
        ));
    }
    let mut h = outline(&source, syms);
    h.app.execute_command(CommandId("outline.focus"));
    h.settle();
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn the_outline_draws_only_the_rows_in_view() {
    let mut h = constants(2000, false);
    let area = body(&h);
    assert!(find(&h, area, "s0").is_some());
    assert!(find(&h, area, "s1999").is_none());
    h.key(Key::End);
    h.settle();
    let first = find(&h, area, "s0");
    let last = find(&h, area, "s1999");
    assert!(
        first.is_none() && last.is_some(),
        "[RK-4412] End in a 2000-symbol Outline should reveal s1999 and hide s0, visible first={} last={}",
        first.is_some(),
        last.is_some()
    );
    assert_eq!(center(last.unwrap()).1 + 11., area.bottom());
}

#[test]
#[ignore = "explicit difference suite"]
fn the_keys_move_the_focus_and_the_list_commands_act_on_it() {
    let mut h = constants(40, true);
    assert_eq!(h.app.outline_state.cached_rows().len(), 42);
    for key in [Key::Down, Key::Down] {
        h.key(key);
        h.settle();
    }
    for cmd in [
        "list.toggleSelection",
        "list.toggleSelection",
        "list.focusParent",
    ] {
        h.app.execute_command(CommandId(cmd));
        h.settle();
    }
    h.key(Key::Space);
    h.settle();
    let n = h.app.outline_state.cached_rows().len();
    assert!(
        n == 41,
        "[RK-4413] Down twice, focusParent and Space should collapse B and leave 41 rows, got {n}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_help_follows_open_editors() {
    let mut h = sample();
    let count = h.app.editor_groups.active_group().unwrap().tabs.len();
    for _ in 0..count {
        h.app.editor_groups.close_active_tab_or_group();
    }
    h.settle();
    assert!(h.app.active_tab_view().is_none());
    let open = find(&h, side(&h), "Open Folder").is_some();
    h.app.open_memory_buffer("a.txt".into(), "a", false);
    h.settle();
    assert!(h.app.active_tab_view().is_some());
    let add = h.all(Role::Label).into_iter().any(|e| {
        side(&h).contains(e.center().0, e.center().1)
            && e.name().is_some_and(|s| s.contains("add a folder"))
    });
    assert!(
        open && add,
        "[RK-4414] Empty Explorer should offer Open Folder before opening an editor and add a folder after, observed open={open} add={add}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_welcome_uses_the_pack_and_keeps_git_content_and_trust_command() {
    let mut h = sample();
    let module = "vs/workbench/contrib/scm/browser/scm.contribution";
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [(
            module,
            [
                ("no history items", "Brak historii."),
                ("no open repo", "Brak dostawców."),
                (
                    "no open repo in an untrusted workspace",
                    "Tryb ograniczony.",
                ),
                ("manageWorkspaceTrustAction", "Zarządzaj zaufaniem"),
            ],
        )],
    );
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, "no open repo"));
    h.app.execute_command(CommandId::VIEW_SCM);
    h.settle();
    let message = find(&h, side(&h), "Brak dostawców.");
    assert!(
        message.is_some(),
        "[RK-4417] Empty Source Control should display Brak dostawców. from the Polish pack, the translated provider message is absent"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_pending_change_counts_follow_the_same_activity_template() {
    let mut h = sample();
    let module = "vs/workbench/contrib/scm/browser/activity";
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [(
            module,
            [("scmPendingChangesBadge", "Oczekujące zmiany: {0}")],
        )],
    );
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, "scmPendingChangesBadge"));
    for count in [1, 17] {
        h.app.scm_view_mut().set_snapshot(badge(count));
        h.settle();
        let bar = h.app.last_layout.activity_bar_rect.unwrap();
        let p = center(find(&h, bar, &icon("source-control")).unwrap());
        h.move_to(p);
        h.frame();
        h.advance(std::time::Duration::from_millis(1600));
        h.frame();
        assert!(rscode_workbench::vsc_ui::active_tooltip_id().is_some());
        let expected = format!("Oczekujące zmiany: {count}");
        let localized = h
            .all(Role::Label)
            .into_iter()
            .any(|e| e.name().is_some_and(|s| s.contains(&expected)));
        assert!(
            localized,
            "[RK-4418] Source Control tooltip should include {expected}, the translated count is absent"
        );
        h.move_to((700., 350.));
        h.frame();
    }
}

fn welcome(contents: serde_json::Value) -> (support::Fixture, Desktop) {
    let dir = support::fixture();
    let mut h = sample();
    let manifest = serde_json::json!({"publisher":"vscode","name":"git","version":"1.0.0","enabledApiProposals":["contribViewsWelcome"],"contributes":{"viewsWelcome":contents}});
    std::fs::write(dir.0.join("package.json"), manifest.to_string()).unwrap();
    let pkg = rscode_vsix::InstalledVsixPackage {
        id: rscode_vsix::ExtensionId::new("vscode", "git"),
        version: "1.0.0".into(),
        display_name: "git".into(),
        install_dir: dir.0.clone(),
        has_ignored_js_entrypoint: false,
        contributes: serde_json::from_value(manifest["contributes"].clone()).unwrap(),
    };
    h.app.mount_and_hot_reload_package(pkg);
    h.settle();
    (dir, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn extension_contents_map_the_view_and_sort_by_group_and_order() {
    let (_dir, h) = welcome(serde_json::json!([
    {"view":"explorer","contents":"learn","group":"5_scm@10"},
    {"view":"explorer","contents":"clone","group":"5_scm@1"},
    {"view":"scm","contents":"other view"}
    ]));
    let r = side(&h);
    let clone = find(&h, r, "clone");
    let learn = find(&h, r, "learn");
    assert!(
        matches!((clone,learn),(Some(a),Some(b)) if a.y<b.y) && find(&h, r, "other view").is_none(),
        "[RK-4420] Explorer should list clone before learn and exclude SCM, visible clone={} learn={}",
        clone.is_some(),
        learn.is_some()
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_welcome_button_draws_its_label_icons() {
    let (_dir, h) = welcome(
        serde_json::json!([{"view":"explorer","contents":"[$(github) Publish to GitHub](command:github.publish)"}]),
    );
    assert!(
        find(&h, side(&h), &icon("github")).is_some(),
        "[RK-4421] The Publish to GitHub welcome action should draw the GitHub codicon, the glyph is absent from Explorer"
    );
}
