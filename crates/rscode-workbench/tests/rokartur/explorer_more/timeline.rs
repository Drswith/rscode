//! Timeline cases from rokartur/rscode edb1012d, using a private two-commit Git history.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
use super::{
    Desktop, Fixture, Key, Path, Rect, Role, active_menu_rect, click, fs, labels, project, row,
    side, wait_for, window,
};
use rscode_workbench::ExplorerPaneId;

fn history(t: &Fixture) -> Desktop {
    let root = t.0.join("repo");
    let git = |args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        cmd.current_dir(&root)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &t.0)
            .env("GIT_CONFIG_GLOBAL", t.0.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        if let Some(systemroot) = std::env::var_os("SYSTEMROOT") {
            cmd.env("SYSTEMROOT", systemroot);
        }
        let status = cmd
            .args([
                "-c",
                "core.hooksPath=disabled-hooks",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "user.name=Timeline",
                "-c",
                "user.email=timeline@example.invalid",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    };
    git(&["init", "--template=", "-q"]);
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "First"]);
    fs::write(root.join("a.txt"), "second").unwrap();
    git(&["commit", "-qam", "Second"]);
    fs::write(root.join("a.txt"), "working").unwrap();
    let mut h = window(t);
    h.app
        .explorer_panes
        .set_visible(ExplorerPaneId::Timeline, true);
    h.app
        .explorer_panes
        .set_expanded(ExplorerPaneId::Timeline, true);
    h.settle();
    click(&mut h, "a.txt");
    wait_for(&mut h, |a| {
        !a.timeline_state.is_loading() && a.timeline_state.commits().len() == 2
    });
    let commits = h.app.timeline_state.commits();
    assert_eq!(
        [commits[0].subject.as_str(), commits[1].subject.as_str()],
        ["Second", "First"]
    );
    assert_eq!(
        h.app.timeline_state.active_rel_path(),
        Some(Path::new("a.txt"))
    );
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn timeline_select_older_then_newer_exposes_compare_selected() {
    let t = project();
    let mut h = history(&t);
    click(&mut h, "First");
    wait_for(&mut h, |a| a.active_diff_tab().is_some());
    let first = h.app.active_diff_tab().unwrap();
    assert_eq!(first.left_rope.to_string(), "hello");
    h.secondary_click_at(row(&h, "First"));
    h.settle();
    if let Some(area) = active_menu_rect() {
        assert!(!labels(&h, area).iter().any(|s| s == "Compare Selected"));
        h.key(Key::Escape);
        h.settle();
    }
    h.hold_command(true);
    click(&mut h, "Second");
    h.hold_command(false);
    h.secondary_click_at(row(&h, "Second"));
    h.settle();
    let item = active_menu_rect().and_then(|area| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some("Compare Selected") && area.contains(e.center().0, e.center().1)
            })
            .map(|e| e.center())
    });
    assert!(
        item.is_some(),
        "[RK-8408] Cmd-selecting the newer Timeline entry after First should expose Compare Selected on the second row"
    );
    h.click_at(item.unwrap());
    h.settle();
    let d = h.app.active_diff_tab().unwrap();
    assert_eq!(d.left_rope.to_string(), "hello");
    assert_eq!(
        d.right_rope_override.as_ref().unwrap().to_string(),
        "second"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn timeline_without_provider_after_last_editor_closes() {
    let t = project();
    let mut h = history(&t);
    h.app.execute_command(rscode_workspace::CommandId(
        "workbench.action.closeAllEditors",
    ));
    h.settle();
    assert!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .is_none()
    );
    let pane = &h.app.explorer_panes;
    let idx = pane
        .visible_ordinal(ExplorerPaneId::Timeline, true, true)
        .unwrap();
    let header = pane.stack.header_rects[idx];
    let area = Rect::new(
        header.x,
        header.y + header.h,
        header.w,
        side(&h).bottom() - header.y - header.h,
    );
    let messages = labels(&h, area);
    assert!(
        messages
            .iter()
            .any(|s| s == "The active editor cannot provide timeline information."),
        "[RK-8409] Without a workspace provider closing the last editor should explain that the active editor cannot provide timeline information, got {messages:?}"
    );
}
