use crate::terminal_panel::{MAX_SPLIT_TERMINAL_PANES, TerminalSelection};
use crate::{PanelTab, ViewContainerId, ViewSlot, WorkbenchApp};
use rscode_workspace::Platform;

#[test]
fn split_to_editor_and_back_preserves_grid_and_detaches_only_the_moved_session() {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.new_terminal();
    let parent = app.active_terminal_idx;
    let parent_id = app.terminals[parent].id;
    app.split_terminal(Some(parent));
    let child = app.active_terminal_idx;
    let child_id = app.terminals[child].id;
    assert_eq!(app.terminal_split_pairs(), &[(parent_id, child_id)]);
    app.terminals[child].feed_output(b"\r\nkeep my grid");
    app.move_session_to_editor(child);
    app.move_session_to_editor(child);
    app.terminal_split.sync_with_sessions(&app.terminals);
    assert_eq!(app.active_terminal().unwrap().id, child_id);
    assert_eq!(app.panel_terminal_idx(), Some(parent));
    assert!(app.terminal_split_pairs().is_empty());
    assert_eq!(app.terminal_split.editor_ids, [child_id]);
    assert!(app.active_terminal_group().is_none());
    let group = &app.terminal_split.groups[app.terminal_split.group_index_of(parent_id).unwrap()];
    assert_eq!(group.session_ids, [parent_id]);
    assert_eq!(group.ratios, [1.0]);
    assert!(app.terminal_split.group_index_of(child_id).is_none());
    app.move_session_to_panel(child);
    app.move_session_to_panel(child);
    assert!(app.terminal_split.editor_ids.is_empty());
    assert_eq!(app.active_terminal_group().unwrap().session_ids, [child_id]);
    assert!(
        app.terminals[child]
            .selection_text((0, 0), (2, 64))
            .contains("keep my grid")
    );
    assert_eq!(app.terminal_split_groups().len(), app.terminals.len());
}

#[test]
fn passive_panel_reveal_keeps_editor_selection_and_active_id_across_index_changes() {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.panel_visible = false;
    app.kill_active_terminal();
    let first = app.spawn_editor_session();
    let second = app.spawn_editor_session();
    assert!(!app.panel_visible);
    assert_eq!(app.panel_terminal_idx(), None);
    assert_eq!(app.terminal_split.editor_ids, [first, second]);
    assert_eq!(
        app.terminal_split
            .cell_width_for_slot(MAX_SPLIT_TERMINAL_PANES, 8.5),
        8.5
    );
    let selection = Some(TerminalSelection {
        start: (0, 0),
        end: (0, 3),
        dragging: false,
    });
    app.terminal_selection = selection;
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    app.terminal_focused = true;
    app.focus_terminal_pending = false;
    app.ensure_terminal_for_panel();
    app.ensure_terminal_for_panel();
    assert_eq!(app.terminals.len(), 3);
    assert_eq!(app.active_terminal().unwrap().id, second);
    assert_eq!(app.panel_terminal_idx(), Some(2));
    assert_eq!(app.terminal_selection, selection);
    assert!(app.terminal_focused && !app.focus_terminal_pending);
    app.kill_terminal_at(0);
    assert_eq!(app.terminal_split.editor_ids, [second]);
    assert_eq!(app.active_terminal().unwrap().id, second);
    assert_eq!(app.panel_terminal_idx(), Some(1));
    app.focus_panel_terminal();
    assert_eq!(app.active_terminal_idx, 1);
    assert_eq!(app.terminal_selection, None);
    let panel = app.active_terminal().unwrap().id;
    app.spawn_editor_session();
    assert_eq!(app.terminals[app.panel_terminal_idx().unwrap()].id, panel);
}

#[cfg(unix)]
#[test]
fn editor_pty_follows_moves_and_receives_input_typed_before_startup() {
    use std::time::{Duration, Instant};
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.enable_live_pty();
    app.terminal_settings.shell_override = Some("/bin/cat".into());
    let old = app.spawn_editor_session();
    let keep = app.spawn_editor_session();
    app.write_terminal_input(1, b"ready\r");
    app.move_session_to_panel(1);
    app.kill_terminal_at(0);
    assert!(!app.terminal_split.editor_ids.contains(&old));
    assert_eq!(app.active_terminal().unwrap().id, keep);
    app.move_session_to_editor(0);
    let start = Instant::now();
    loop {
        app.poll_terminal_spawns();
        let session = app.active_terminal_mut().unwrap();
        session.drain_pty_output();
        if session.cursor_state().row >= 2 {
            assert_eq!(session.id, keep);
            assert!(session.child_pid().is_some());
            assert_eq!(session.selection_text((1, 0), (1, 4)), "ready");
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            app.last_settings_error
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let pid = app.active_terminal().unwrap().child_pid();
    app.move_session_to_panel(0);
    assert_eq!(app.active_terminal().unwrap().child_pid(), pid);
    app.kill_active_terminal();
    assert!(app.terminals.is_empty());
    assert!(app.terminal_split.pending_spawns.is_empty());
}

#[test]
fn relocated_terminal_view_gets_a_session_without_reusing_the_editor() {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.kill_active_terminal();
    let editor = app.spawn_editor_session();
    app.panel_visible = false;
    app.move_view_to_slot(ViewContainerId::Terminal, ViewSlot::SecondarySideBar);
    app.ensure_terminal_for_panel();
    assert_eq!(app.terminals.len(), 2);
    assert_ne!(app.terminals[app.panel_terminal_idx().unwrap()].id, editor);
    assert_eq!(app.terminal_split.editor_ids, [editor]);
}
