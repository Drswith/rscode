//! Native Local History and title-bar behavior in an isolated profile.
use super::{CommandId, Desktop, Key, Project, run, support::shortcut, wait_for};
use cpui_test::Role;
use rscode_workbench::DiffSource;
use rscode_workspace::{LocalHistoryConfig, record_snapshot};

fn snapshot(p: &Project, h: &Desktop, name: &str, bytes: &[u8], time: u64) {
    let file = h.app.active_local_history_target().unwrap();
    assert_eq!(
        file.canonicalize().unwrap(),
        p.file().canonicalize().unwrap()
    );
    record_snapshot(
        h.app.timeline_state.local_history().history_root(),
        &file,
        bytes,
        &LocalHistoryConfig::default(),
        time,
        Some(name),
    )
    .unwrap()
    .unwrap();
}

#[test]
#[ignore = "explicit difference suite"]
fn history_restore_command_id_opens_picker() {
    let p = Project::new("changed");
    let mut h = p.opened();
    snapshot(&p, &h, "Before refactor", b"saved", 1000);
    run(&mut h, "workbench.action.localHistory.restoreViaPicker");
    assert!(
        h.app.quick_input_open,
        "[RK-3770] restoreViaPicker did not open a picker"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn history_picker_compares_before_replacing() {
    let p = Project::new("changed");
    let mut h = p.opened();
    snapshot(&p, &h, "Before refactor", b"saved", 1000);
    run(&mut h, CommandId::LOCAL_HISTORY_FIND_ENTRY.0);
    assert!(h.app.quick_input_open);
    wait_for(&mut h, |a| {
        a.timeline_state
            .local_history()
            .entries()
            .first()
            .is_some_and(|e| e.source.as_deref() == Some("Before refactor"))
    });
    assert_eq!(p.disk(), "changed");
    h.key(Key::Enter);
    h.settle();
    if h.app.quick_input_open {
        h.key(Key::Enter);
        h.settle();
    }
    wait_for(&mut h, |a| {
        a.active_diff_tab().is_some() || p.disk() != "changed"
    });
    let disk = p.disk();
    let diff = h.app.active_diff_tab().map(|d| d.left_rope.to_string());
    assert!(
        diff.as_deref() == Some("saved") && disk == "changed",
        "[RK-3771] local picker after selection: diff original={diff:?}, disk={disk:?}"
    );
}

#[test]
fn history_entry_order_and_previous_comparison() {
    let p = Project::new("second");
    let mut h = p.opened();
    snapshot(&p, &h, "First", b"saved", 1000);
    snapshot(&p, &h, "Second", b"second", 2000);
    let path = h.app.active_local_history_target().unwrap();
    h.app
        .timeline_state
        .local_history_mut()
        .ensure_entries(&path, true, Box::new(|| {}));
    wait_for(&mut h, |a| {
        a.timeline_state.local_history().entries().len() == 2
    });
    let history = h.app.timeline_state.local_history();
    let labels: Vec<_> = history
        .entries()
        .iter()
        .map(|e| e.source.as_deref())
        .collect();
    assert_eq!(labels, [Some("Second"), Some("First")]);
    history.spawn_load(0, true, false, Box::new(|| {}));
    wait_for(&mut h, |a| a.active_diff_tab().is_some());
    let d = h.app.active_diff_tab().unwrap();
    assert_eq!(d.source, DiffSource::Timeline);
    assert_eq!(d.left_rope.to_string(), "saved");
    assert_eq!(
        d.right_rope_override.as_ref().unwrap().to_string(),
        "second"
    );
    assert_eq!(p.disk(), "second");
}

fn title(h: &Desktop) -> Vec<String> {
    let area = h.app.last_command_center_rect.unwrap();
    h.all(Role::Label)
        .into_iter()
        .filter(|el| area.contains(el.center().0, el.center().1))
        .filter_map(|el| el.name().map(str::to_string))
        .collect()
}
#[test]
#[ignore = "explicit difference suite"]
fn command_center_follows_live_window_settings() {
    let p = Project::new("a");
    let mut h = p.opened();
    h.resize(1640., 900.);
    h.settle();
    let labels = ["MyTitle", "a\r\nb\nc"].map(|title_setting| {
        let settings =
            serde_json::json!({"window.title":title_setting,"window.commandCenter":true})
                .to_string();
        h.app.apply_settings_jsonc(Some(&settings), None).unwrap();
        h.settle();
        title(&h)
    });
    assert!(
        labels[0].iter().any(|s| s == "MyTitle") && labels[1].iter().any(|s| s == "a⏎b⏎c"),
        "[RK-3773] title bar displayed custom literal={}, normalized multiline={}",
        labels[0].iter().any(|s| s == "MyTitle"),
        labels[1].iter().any(|s| s == "a⏎b⏎c")
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn breadcrumbs_use_quick_pick_from_disabled() {
    let p = Project::new("text\n");
    p.settings(r#"{"breadcrumbs.enabled":false,"breadcrumbs.useQuickPick":true}"#);
    let mut h = p.opened();
    shortcut(&mut h, "ctrl-shift-.");
    let visible = h.app.quick_input_open;
    let empty = h.app.quick_input_query.is_empty();
    assert!(
        visible && empty,
        "[RK-3774] breadcrumbs shortcut with useQuickPick set: quick input visible={visible}, empty={empty}"
    );
}
