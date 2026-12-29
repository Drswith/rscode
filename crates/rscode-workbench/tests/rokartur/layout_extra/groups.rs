use super::{Desktop, launch, run, save, start};
use cpui_test::Role;
use rscode_workbench::{EditorGroupNode as Node, SplitAxis};
use rscode_workspace::CommandId;
use std::path::Path;

#[test]
fn an_extension_resizes_the_group_it_opened_through_the_editor_layout() {
    let (_ws, mut h) = start(r#"{"workbench.editor.closeEmptyGroups":false}"#);
    assert!(h.app.open_file(Path::new("a.txt"), false));
    let one = h.app.editor_groups.active_group_id;
    let two = h.app.editor_groups.split_active(SplitAxis::Vertical);

    let Node::Split { ratio, .. } = &mut h.app.editor_groups.root else {
        unreachable!()
    };
    *ratio = 0.75;
    h.settle();
    let height = h.app.last_layout.editor_rect.h;
    let mut ys = h
        .all(Role::Label)
        .iter()
        .filter(|e| e.name() == Some("a.txt") && e.center().0 > 350.)
        .map(|e| e.rect().y)
        .collect::<Vec<_>>();
    ys.sort_by(f32::total_cmp);
    assert_eq!(ys.len(), 4, "{ys:?}");
    assert!(
        (ys[2] - ys[0] - 0.75 * height).abs() < 1.,
        "{ys:?}, {height}"
    );
    h.app
        .editor_groups
        .close_tab_in_group_with_policy(two, 0, false);
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, two);
    assert!(h.app.editor_groups.active_group().unwrap().tabs.is_empty());
    assert_eq!(
        h.app.editor_groups.root.find_group(one).unwrap().tabs[0].rel_path,
        Path::new("a.txt")
    );
}

#[test]
fn the_editor_layout_commands_apply_a_layout() {
    let (ws, mut h) = start("{}");
    assert!(h.app.open_file(Path::new("a.txt"), false));
    run(&mut h, CommandId::SPLIT_EDITOR);
    h.app.editor_groups.split_active(SplitAxis::Vertical);
    h.settle();
    save(&ws, &h);
    drop(h);
    let mut h = launch(&ws);
    let groups = &mut h.app.editor_groups;
    let ids = groups.leaf_ids();
    assert_eq!(ids.len(), 3);
    assert!(
        matches!(&groups.root,Node::Split{axis:SplitAxis::Horizontal,second,..} if matches!(&**second,Node::Split{axis:SplitAxis::Vertical,..}))
    );
    groups.close_group(ids[2]);
    assert_eq!(groups.leaf_ids(), &ids[..2]);
    assert!(matches!(
        groups.root,
        Node::Split {
            axis: SplitAxis::Horizontal,
            ..
        }
    ));
    groups.close_group(ids[1]);
    groups.split_active(SplitAxis::Vertical);
    assert!(matches!(
        groups.root,
        Node::Split {
            axis: SplitAxis::Vertical,
            ..
        }
    ));
}
fn gutter(h: &Desktop) -> Vec<u32> {
    let s = h.snapshot();
    let r = h.app.last_layout.editor_rect;
    let x = r.x as usize;
    let y = r.y as usize;
    let mut result = vec![];
    for row in y + 40..y + 110 {
        let off = row * s.width as usize + x;
        result.extend_from_slice(&s.pixels[off..off + 55]);
    }
    result
}
fn inactive_marker(breakpoint: bool) -> bool {
    let (_ws, mut h) = start("{}");
    let path = Path::new("a.txt");
    assert!(h.app.open_file(path, false));
    run(&mut h, CommandId::SPLIT_EDITOR);
    assert!(h.app.open_file(Path::new("b.txt"), false));
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    let before = gutter(&h);
    if breakpoint {
        h.app.toggle_breakpoint_at(path, 1);
    } else {
        h.app.debug_state_mut().stopped_location = Some((path.to_owned(), 1));
        h.app.debug_state_mut().gutter_revision += 1;
    }
    h.frame();
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    let marked = |p: &u32| *p & 0xffffff == if breakpoint { 0xe51400 } else { 0xffcc00 };
    !before.iter().any(marked) && gutter(&h).iter().any(marked)
}

#[test]
fn a_column_breakpoint_in_another_group_gets_its_inline_widget() {
    assert!(inactive_marker(true));
}

#[test]
fn a_stopped_frame_in_another_group_gets_its_column_marker() {
    assert!(inactive_marker(false));
}

#[test]
#[ignore = "explicit difference suite"]
fn a_press_on_a_native_panel_activates_its_group() {
    let (_ws, mut h) = start("{}");
    assert!(h.app.open_file(Path::new("a.txt"), false));
    run(&mut h, CommandId::SPLIT_EDITOR);
    run(&mut h, CommandId::OPEN_SETTINGS);
    h.app.dock_settings_editor_to_tab();
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert!(h.app.editor_groups.focus_group(ids[0]));
    h.settle();
    let point = h
        .all(Role::TextInput)
        .iter()
        .filter(|e| e.center().0 > 800.)
        .max_by_key(|e| e.rect().w as usize)
        .unwrap()
        .center();
    assert_eq!(h.app.editor_groups.active_group_id, ids[0]);
    h.press_at(point);
    assert!(
        h.app.editor_groups.active_group_id == ids[1],
        "[RK-6666] Pressing the docked Settings search field in the inactive right pane should focus its group on pointer down, the left group remained active"
    );
}
