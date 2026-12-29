use super::{EditorGroups, EditorTab, SplitAxis, tab};

fn ids(tabs: &[EditorTab]) -> Vec<u64> {
    tabs.iter().map(|t| t.id).collect()
}

#[test]
fn sticky_boundary_keeps_focus_dirty_state_and_preview_replacement_separate() {
    let mut groups = EditorGroups::new(vec![tab(1, "a"), tab(2, "b")]);
    let group = groups.active_group_mut().unwrap();
    group.tabs[1].mark_dirty();
    group.open_or_focus(tab(3, "c"), true);
    group.set_sticky(2, true);
    group.set_sticky(2, true);
    group.set_sticky(0, true);
    group.set_sticky(99, true);
    assert_eq!(ids(&group.tabs), [3, 2, 1]);
    assert_eq!(group.active_tab_ref().unwrap().id, 3);
    assert_eq!(group.sticky_count(), 2);
    assert!(group.tabs[1].is_dirty);
    assert!(!group.tabs[0].is_preview);

    group.set_sticky(0, false);
    assert_eq!(ids(&group.tabs), [2, 3, 1]);
    assert_eq!(group.active_tab_ref().unwrap().id, 3);
    assert_eq!(group.sticky_count(), 1);
    group.open_or_focus(tab(4, "d"), true);
    group.open_or_focus(tab(5, "e"), true);
    assert_eq!(ids(&group.tabs), [2, 3, 1, 5]);
}

#[test]
fn bulk_close_excludes_sticky_tabs_and_preserves_surviving_focus() {
    let mut groups = EditorGroups::new(vec![tab(1, "a"), tab(2, "b"), tab(3, "c"), tab(4, "d")]);
    let group = groups.active_group_mut().unwrap();
    group.set_sticky(0, true);
    group.set_sticky(1, true);
    group.tabs[3].mark_dirty();
    assert_eq!(ids(&groups.clone().close_tabs_to_right(1)), [3, 4]);
    assert_eq!(ids(&groups.clone().close_other_tabs(1)), [3, 4]);
    groups.active_group_mut().unwrap().active_tab = 3;
    assert_eq!(ids(&groups.clone().close_saved_tabs(1, true)), [3]);
    assert_eq!(ids(&groups.close_other_tabs(1)), [3]);
    let group = groups.active_group().unwrap();
    assert_eq!(ids(&group.tabs), [1, 2, 4]);
    assert_eq!(group.active_tab_ref().unwrap().id, 4);
}

#[test]
fn moving_and_joining_merge_sticky_duplicates_before_ordinary_tabs() {
    let mut groups = EditorGroups::new(vec![tab(1, "a"), tab(2, "b")]);
    groups.split_active(SplitAxis::Horizontal);
    let right = groups.active_group_mut().unwrap();
    right.tabs[0].mark_dirty();
    right.set_sticky(0, true);
    right.open_or_focus(tab(4, "d"), false);
    right.set_sticky(1, true);
    assert!(groups.move_active_tab_to_adjacent_group(-1, true));
    let left = groups.active_group().unwrap();
    assert_eq!(ids(&left.tabs), [4, 1, 2]);
    assert_eq!(left.active_tab_ref().unwrap().id, 4);
    groups.focus_group(2);
    groups.join_all_groups();
    let merged = groups.active_group().unwrap();
    assert_eq!(ids(&merged.tabs), [4, 1, 2]);
    assert_eq!(merged.sticky_count(), 2);
    assert_eq!(merged.active_tab_ref().unwrap().id, 1);
    assert!(merged.tabs[1].is_dirty);
}
