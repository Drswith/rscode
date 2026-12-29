use super::{
    app, isolated,
    support::{Desktop, center, desktop, shortcut, wait_for},
};
use cpui::Key;
use cpui_test::Role;
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::{CommandId, RootId};
use std::{fs, path::Path, process::Command};

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

pub(super) fn repo(dir: &Path, files: &[&str]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-b", "main"]);
    git(dir, &["config", "user.name", "Fixture"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "a\n").unwrap();
    }
    git(dir, &["add", "--", "."]);
    git(dir, &["commit", "--allow-empty", "-m", "initial"]);
}
pub(super) fn head(a: &WorkbenchApp) -> Option<&str> {
    a.scm_view().history()?.head_hash.as_deref()
}
pub(super) fn open(root: &Path) -> Desktop {
    let mut h = desktop(app(root, Some("repo")));
    h.app.refresh_git_scm();
    wait_for(&mut h, |a| {
        a.scm_view().snapshot().is_some() && head(a).is_some()
    });
    shortcut(&mut h, "ctrl-shift-g");
    assert_eq!(h.app.activity_view, ActivityView::SourceControl);
    h
}
fn input(h: &mut Desktop, value: &str) {
    h.click_at(center(h.app.scm_view().commit_input_rect.unwrap()));
    h.settle();
    assert!(h.app.scm_view().commit_input_focused);
    h.type_text(value);
    h.settle();
    assert_eq!(h.app.scm_view().commit_message, value);
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_history_returns_commit_then_draft() {
    isolated(|root| {
        let dir = root.join("repo");
        repo(&dir, &["a.txt"]);
        fs::write(dir.join("a.txt"), "fixed").unwrap();
        git(&dir, &["add", "--", "a.txt"]);
        let mut h = open(root);
        input(&mut h, "fix bug");
        h.app.execute_command(CommandId::GIT_COMMIT);
        assert!(h.app.scm_view().commit_message.is_empty());
        wait_for(&mut h, |a| {
            a.scm_view().history().unwrap().commits[0].subject == "fix bug"
        });
        assert_eq!(git(&dir, &["show", "HEAD:a.txt"]), "fixed");
        input(&mut h, "draft");
        shortcut(&mut h, "alt-up");
        assert!(
            h.app.scm_view().commit_message == "fix bug",
            "[RK-6801] Alt+Up did not recall the previous Git commit from the draft"
        );
        h.key(Key::Up);
        h.settle();
        assert_eq!(h.app.scm_view().commit_message, "fix bug");
        h.key(Key::End);
        h.key(Key::Down);
        h.settle();
        assert_eq!(h.app.scm_view().commit_message, "draft");
    });
}

pub(super) fn tree(root: &Path, paths: &[&str]) -> Desktop {
    let dir = root.join("repo");
    repo(&dir, paths);
    for path in paths {
        fs::write(dir.join(path), "changed\n").unwrap();
    }
    let mut h = open(root);
    wait_for(&mut h, |a| {
        a.scm_view().snapshot().unwrap().working_tree.len() == paths.len()
    });

    let sidebar = h.app.last_layout.side_bar_rect.unwrap();
    let refresh = super::support::label(&h, sidebar, &super::support::icon("refresh"));
    let (x, y) = center(refresh);
    h.click_at((x + 24., y));
    h.settle();
    let tree = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("View as Tree"))
        .unwrap()
        .center();
    h.click_at(tree);
    h.frame();
    h.settle();
    assert!(h.app.scm_view().view_as_tree);
    h
}
pub(super) fn labels(h: &Desktop) -> Vec<(String, cpui::Rect)> {
    let sidebar = h.app.last_layout.side_bar_rect.unwrap();
    h.all(Role::Label)
        .into_iter()
        .filter(|e| sidebar.contains(e.center().0, e.center().1))
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_tree_folder_context_stages_only_descendants() {
    isolated(|root| {
        let mut h = tree(root, &["src/a.ts", "c.ts", "src/b.ts"]);
        let list = labels(&h);
        for file in ["a.ts", "b.ts", "c.ts"] {
            assert!(list.iter().any(|(name, _)| name == file), "{list:?}");
        }
        let row = list
            .iter()
            .find(|(name, _)| name == "src")
            .expect("[RK-6804] Git tree lacks a src folder row for the two nested changes");
        h.secondary_click_at(center(row.1));
        h.settle();
        let stage = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("Stage Changes"))
            .unwrap()
            .center();
        h.click_at(stage);
        h.settle();
        wait_for(&mut h, |a| {
            a.scm_view().snapshot().unwrap().staged.len() == 2
        });
        assert_eq!(
            git(&root.join("repo"), &["diff", "--cached", "--name-only"]),
            "src/a.ts\nsrc/b.ts"
        );
    });
}
fn repositories(root: &Path, paths: [&str; 3]) -> (Desktop, [RootId; 3]) {
    let mut a = app(root, None);
    a.apply_settings_jsonc(Some(r#"{"scm.repositories.sortOrder":"path"}"#), None)
        .unwrap();
    let ids = paths.map(|p| {
        let dir = root.join(p);
        repo(&dir, &[]);
        a.add_root_folder(dir, None)
    });
    let mut h = desktop(a);
    shortcut(&mut h, "ctrl-shift-g");
    wait_for(&mut h, |a| {
        a.scm_view().repo_entries.len() == 3
            && a.scm_view()
                .repo_entries
                .iter()
                .all(|r| r.snapshot.is_some())
    });
    (h, ids)
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_path_sort_keeps_nested_repository_by_its_parent() {
    isolated(|root| {
        let (mut h, [sibling, nested, parent]) = repositories(root, ["a-b", "a/c", "a"]);
        h.app.execute_command(CommandId(
            "workbench.scm.action.repositories.setSortKey.path",
        ));
        h.frame();
        h.settle();
        let actual: Vec<_> = h
            .app
            .scm_view()
            .repo_entries
            .iter()
            .map(|r| r.root_id)
            .collect();
        assert!(
            actual == [parent, nested, sibling],
            "[RK-6806] Git repository path order should be a, a/c, a-b"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_matching_repository_names_show_short_parent_descriptions() {
    isolated(|root| {
        let (h, _) = repositories(root, ["a/src/app", "b/src/app", "other"]);
        let list = labels(&h);
        assert!(list.iter().any(|(s, _)| s == "other"), "{list:?}");
        let sep = std::path::MAIN_SEPARATOR_STR;
        assert!(
            ["a", "b"].iter().all(|d| list
                .iter()
                .any(|(s, _)| s.contains(&format!("{sep}{d}{sep}…")))),
            "[RK-6807] duplicate app repositories lack shortened a and b parent descriptions"
        );
    });
}
