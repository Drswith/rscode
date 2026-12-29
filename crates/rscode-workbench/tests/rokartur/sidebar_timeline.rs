use super::*;

fn timeline(tmp: &Fixture, subject: &str) -> Desktop {
    timeline_history(tmp, subject, 1)
}
fn timeline_history(tmp: &Fixture, subject: &str, count: usize) -> Desktop {
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        cmd.current_dir(tmp.0.join("repo"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", &tmp.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", tmp.0.join("gitconfig"));
        if let Some(root) = std::env::var_os("SYSTEMROOT") {
            cmd.env("SYSTEMROOT", root);
        }
        let out = cmd
            .args([
                "-c",
                "user.name=Timeline",
                "-c",
                "user.email=timeline@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "--template=", "-q"]);
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", subject]);
    for n in 1..count {
        fs::write(tmp.0.join("repo/a.txt"), format!("entry {n}")).unwrap();
        git(&["commit", "-qam", subject]);
    }
    fs::write(tmp.0.join("repo/a.txt"), "working tree\n").unwrap();
    let mut h = open(tmp);
    if count > 1 {
        h.app
            .apply_settings_jsonc(Some(r#"{"timeline.pageSize":null}"#), None)
            .unwrap();
    }
    h.app
        .explorer_panes
        .set_visible(ExplorerPaneId::Timeline, true);
    h.app
        .explorer_panes
        .set_expanded(ExplorerPaneId::Timeline, true);
    h.settle();
    click(&mut h, "a.txt");
    wait_for(&mut h, |app| {
        !app.timeline_state.commits().is_empty() && !app.timeline_state.is_loading()
    });
    assert_eq!(h.app.timeline_state.commits()[0].subject, subject);
    h
}

#[test]
fn timeline_commit_click_opens_comparison() {
    let tmp = tree();
    let mut h = timeline(&tmp, "old");
    let hash = h.app.timeline_state.commits()[0].short_hash.clone();
    click(&mut h, "old");
    wait_for(&mut h, |app| app.active_diff_tab().is_some());
    let diff = h.app.active_diff_tab().unwrap();
    assert_eq!(diff.source, DiffSource::Timeline);
    assert_eq!(diff.left_title, hash);
    assert_eq!(diff.left_rope.to_string(), "alpha beta\nAlpha\n");
    assert_eq!(diff.right_title, "Working Tree");
    assert_eq!(diff.rel_path, Path::new("a.txt"));
}

#[test]
#[ignore = "explicit difference suite"]
fn timeline_renders_embedded_github_icon() {
    let tmp = tree();
    let h = timeline(&tmp, "$(github) Merge pull request");
    let commit = label(&h, side(&h), &icon("git-commit"));
    let area = Rect {
        x: commit.x,
        y: commit.y,
        w: side(&h).right() - commit.x,
        h: commit.h,
    };
    assert!(
        visible(&h, area, &icon("github")),
        "[RK-701] GitHub glyph missing from Timeline commit row"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn timeline_first_toolbar_click_pins_active_resource() {
    let tmp = tree();
    let mut h = timeline(&tmp, "alpha");
    let pane = &h.app.explorer_panes;
    let idx = pane
        .visible_ordinal(ExplorerPaneId::Timeline, true, true)
        .unwrap();
    let title = center(pane.stack.header_rects[idx]);
    h.move_to(title);
    h.settle();
    let bar = h.app.explorer_panes.stack.header_rects[idx];
    let action = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            let (x, y) = e.center();
            x > title.0
                && bar.contains(x, y)
                && (y - title.1).abs() < 8.
                && e.name().is_some_and(|n| n.chars().count() == 1)
        })
        .min_by(|a, b| a.center().0.total_cmp(&b.center().0))
        .unwrap();
    h.click_at(action.center());
    h.settle();
    assert!(h.app.explorer_panes.is_expanded(ExplorerPaneId::Timeline));
    assert!(h.app.open_file(Path::new("sub/b.txt"), false));
    h.settle();
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("sub/b.txt"));
    let target = h.app.timeline_state.active_rel_path();
    assert!(
        target == Some(Path::new("a.txt")),
        "[RK-720] first Timeline action did not pin a.txt when switching editors"
    );
}
