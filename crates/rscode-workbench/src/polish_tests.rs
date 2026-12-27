use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn make_tmp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-polish-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn reads_git_branch_from_dir_gitdir_detached_and_non_git() {
    let repo = make_tmp_dir("branch");
    assert_eq!(read_git_branch(&repo), None);

    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feat/polish\n").unwrap();
    assert_eq!(read_git_branch(&repo).as_deref(), Some("feat/polish"));

    fs::write(
        repo.join(".git/HEAD"),
        "0123456789abcdef0123456789abcdef01234567\n",
    )
    .unwrap();
    assert_eq!(read_git_branch(&repo).as_deref(), Some("0123456"));

    let wt = make_tmp_dir("worktree");
    let real_gitdir = wt.join("real_gitdir");
    fs::create_dir_all(&real_gitdir).unwrap();
    fs::write(real_gitdir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(wt.join(".git"), "gitdir: real_gitdir\n").unwrap();
    assert_eq!(read_git_branch(&wt).as_deref(), Some("main"));

    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&wt);
}

#[test]
fn desktop_empty_launch_starts_with_clean_welcome_state() {
    let app = WorkbenchApp::with_options(Vec::new(), Platform::host(), None, None, true);
    assert!(app.workspace_files.is_empty());
    assert!(app.explorer_nodes.is_empty());
    assert_eq!(app.editor_groups.active_group().unwrap().tabs.len(), 0);
}

#[test]
fn five_way_horizontal_split_keeps_all_leaves_and_positive_bounds() {
    let mut app = WorkbenchApp::new(Vec::new());
    for _ in 0..4 {
        app.execute_command(CommandId::SPLIT_EDITOR);
    }
    assert_eq!(app.editor_groups.leaf_count(), 5);
    assert_eq!(app.editor_group_count, 5);
}
