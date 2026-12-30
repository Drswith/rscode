//! SCM menu, list and tree ports. See the attribution on the test entry point.
use super::{
    Desktop, Key, Role, VscMenuEntry, active_menu_entries, active_menu_rect, by_name, center,
    configure, hover, icon, label, menu, names, side, single, snap,
};
use rscode_workbench::vsc_ui::floating_menu::active_submenu_rect;

fn more(h: &mut Desktop) {
    let (x, y) = by_name(h, &icon("refresh"));
    h.click_at((x + 24., y));
    h.settle();
    assert!(active_menu_rect().is_some());
}
pub(super) fn children(name: &str) -> Vec<VscMenuEntry> {
    active_menu_entries()
        .into_iter()
        .find_map(|e| match e {
            VscMenuEntry::Submenu {
                label, children, ..
            } if label == name => Some(children),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {name} submenu"))
}
fn click_menu(h: &mut Desktop, name: &str) {
    h.click_at(center(label(h, active_menu_rect().unwrap(), name)));
    h.settle();
}
fn exit_menu(h: &mut Desktop) {
    h.key(Key::Escape);
    h.settle();
}
fn row_names(h: &Desktop) -> Vec<String> {
    names(h)
        .into_iter()
        .filter(|s| s.ends_with(".txt") || s.ends_with(".ts"))
        .collect()
}
fn tree(paths: &[&str]) -> Desktop {
    let mut h = single(snap(paths));
    more(&mut h);
    click_menu(&mut h, "View as Tree");
    assert!(h.app.scm_view().view_as_tree);
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn the_more_actions_menu_shows_view_and_sort() {
    let mut h = single(snap(&["a.txt"]));
    more(&mut h);
    let actions = children("View & Sort");
    let rows = actions
        .iter()
        .filter_map(|item| match item {
            VscMenuEntry::Item {
                label,
                checked,
                disabled,
                ..
            } => Some((label.as_str(), *checked, *disabled)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        [
            "View as List",
            "View as Tree",
            "Sort Changes by Name",
            "Sort Changes by Path",
            "Sort Changes by Status"
        ]
    );
    let path_checked = rows[3] == ("Sort Changes by Path", true, false);
    click_menu(&mut h, "View as Tree");
    more(&mut h);
    let actions = children("View & Sort");
    assert!(
        path_checked,
        "[RK-621] View & Sort lists all five actions but leaves the default Sort Changes by Path unchecked"
    );
    assert!(actions.iter().any(|e|matches!(e,VscMenuEntry::Item{label,checked:true,disabled:false,..} if label=="View as Tree")));
    assert!(actions.iter().any(
        |e| matches!(e,VscMenuEntry::Item{label,disabled:true,..} if label=="Sort Changes by Name")
    ));
}
#[test]
fn contributed_scm_title_submenus_stay_nested_in_more_actions() {
    let mut h = single(snap(&["a.txt"]));
    more(&mut h);
    let actions = menu();
    for name in ["View & Sort", "Commit", "Stash"] {
        assert!(actions.contains(&format!("{name} >")));
        assert!(!actions.iter().any(|s| s == name));
    }
    let stash = children("Stash");
    assert!(
        stash
            .iter()
            .any(|e| matches!(e,VscMenuEntry::Item{label,..} if label=="Stash")),
        "{stash:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_merged_changes_view_shows_the_views_submenu_in_its_more_actions() {
    let mut h = single(snap(&["a.txt"]));
    more(&mut h);
    let items = menu();
    assert_eq!(&items[..2], ["View as Tree", "-"]);
    assert!(
        items.get(2).is_some_and(|x| x == "Views >"),
        "[RK-616] Changes alone omits the Views submenu before View & Sort"
    );
    assert!(children("Views").iter().any(
        |e| matches!(e,VscMenuEntry::Item{label,checked:false,disabled:false,..} if label=="Graph")
    ));
}
#[test]
fn a_title_action_is_hidden_into_more_actions_and_reset() {
    let mut h = single(snap(&["a.txt"]));
    let refresh = icon("refresh");
    let check = icon("check");
    h.secondary_click_at(by_name(&h, &refresh));
    h.settle();
    assert!(!menu().iter().any(|n| n == "Reset Menu"));
    click_menu(&mut h, "Hide 'Refresh'");
    assert!(!names(&h).contains(&refresh));
    let (x, y) = by_name(&h, &check);
    h.click_at((x + 24., y));
    h.settle();
    assert!(menu().iter().any(|s| s == "Refresh"));
    click_menu(&mut h, "Refresh");
    assert!(active_menu_rect().is_none());
    assert!(!names(&h).contains(&refresh));
    h.secondary_click_at((x + 24., y));
    h.settle();
    assert_eq!(menu(), ["Hide", "-", "View as Tree", "Commit", "Refresh", "-", "Reset Menu"]);
    assert!(active_menu_entries().iter().any(|row| matches!(row,
        VscMenuEntry::Item { label, checked: false, disabled: false, .. } if label == "Refresh"
    )));
    exit_menu(&mut h);
    h.secondary_click_at(by_name(&h, &check));
    h.settle();
    click_menu(&mut h, "Reset Menu");
    assert!(names(&h).contains(&refresh));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_changes_row_draws_its_count_and_hovers_its_path() {
    let mut h = single(snap(&["a.ts"]));
    let p = by_name(&h, "a.ts");
    let count = by_name(&h, "1");
    assert!(count.1 < p.1);
    hover(&mut h, p);
    let tip = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.rect().y > p.1 && e.name().is_some_and(|s| s.contains("a.ts")))
        .expect("row tooltip");
    assert!(
        tip.name().unwrap().ends_with("a.ts • Modified"),
        "[RK-617] resource tooltip should include the status after the path, got {:?}",
        tip.name().unwrap()
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_tree_puts_folders_first_and_compresses_single_folders() {
    let h = tree(&[
        "b.txt",
        "src/deep/x.ts",
        "a.txt",
        "lib/one.ts",
        "lib/sub/two.ts",
    ]);
    let shown = names(&h);
    let tree = shown
        .iter()
        .map(String::as_str)
        .filter(|n| {
            [
                "lib", "sub", "two.ts", "one.ts", "src/deep", "x.ts", "a.txt", "b.txt",
            ]
            .contains(n)
        })
        .collect::<Vec<_>>();
    assert!(
        tree == [
            "lib", "sub", "two.ts", "one.ts", "src/deep", "x.ts", "a.txt", "b.txt"
        ],
        "[RK-618] SCM tree does not place folders and compressed src/deep before root files"
    );
}
#[test]
fn deleting_the_last_child_keeps_the_parent_resource() {
    let mut h = tree(&["a/foo", "a/foo/x/file.txt", "b/bar.txt"]);
    by_name(&h, "file.txt");
    h.app.scm_view_mut().set_snapshot(snap(&["a/foo"]));
    h.settle();
    by_name(&h, "foo");
    assert!(row_names(&h).is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn the_list_sorts_by_path_then_by_name() {
    let mut h = single(snap(&["z/a.txt", "b.txt", "a/c.txt"]));
    let paths = row_names(&h);
    more(&mut h);
    let p = center(label(&h, active_menu_rect().unwrap(), "View & Sort"));
    hover(&mut h, p);
    h.click_at(center(label(
        &h,
        active_submenu_rect().unwrap(),
        "Sort Changes by Name",
    )));
    h.settle();
    assert_eq!(row_names(&h), ["a.txt", "b.txt", "c.txt"]);
    assert!(
        paths == ["b.txt", "c.txt", "a.txt"],
        "[RK-619] SCM path order should place b.txt before a/c.txt, got {paths:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_tree_indentation_aligns_folder_and_file_icons_and_respects_tree_indent() {
    let mut h = tree(&["src/file.ts", "src/nested/child.ts"]);
    let indent = |h: &Desktop| label(h, side(h), "child.ts").x - label(h, side(h), "file.ts").x;
    assert_eq!(indent(&h), 8.);
    configure(&mut h, r#"{"workbench.tree.indent":16}"#);
    let dx = indent(&h);
    assert!(
        dx == 16.,
        "[RK-620] workbench.tree.indent=16 gives {dx}px between SCM file label levels"
    );
}
