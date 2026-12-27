//! End-to-end tests for `rscode-workspace::git` porcelain v2 parsing, stateless SCM helpers,
//! hunk staging/reverting with `rscode-core::build_hunk_patch`, and background `GitScmWorker`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rscode_core::{BufferId, TextBuffer, build_hunk_patch};
use rscode_workspace::{
    GitError, GitFileStatus, GitScmWorker, commit, discard_changes, parse_porcelain_v2_z,
    read_head_blob, read_index_blob, read_scm_snapshot, resolve_git_dir, revert_hunk_patch,
    stage_all, stage_file, stage_hunk_patch, unstage_all, unstage_file,
};

struct TempRepo {
    path: PathBuf,
}

impl TempRepo {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rscode_git_scm_{label}_{}_{}_{n}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn init_git(&self) {
        self.git(&["init", "-b", "main"]);
        self.git(&["config", "user.email", "test@example.com"]);
        self.git(&["config", "user.name", "RSCode Test"]);
        self.git(&["config", "commit.gpgsign", "false"]);
        self.git(&["config", "core.autocrlf", "false"]);
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.path)
            .args(args)
            .output()
            .expect("failed to execute git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn parse_porcelain_v2_z_covers_branch_ab_spaces_cjk_renames_conflicts_untracked() {
    let mut raw = Vec::new();
    for entry in [
        "# branch.oid 0123456789abcdef",
        "# branch.head feature/scm-panel",
        "# branch.upstream origin/feature/scm-panel",
        "# branch.ab +3 -2",
        "1 MM N... 100644 100644 100644 aaa bbb dir with spaces/中文文件.rs",
        "1 A. N... 000000 100644 100644 000 ccc added.txt",
        "2 R. N... 100644 100644 100644 ddd eee R100 new name/文件.rs",
        "old name/旧文件.rs",
        "u UU N... 100644 100644 100644 100644 111 222 333 conflict dir/a b.rs",
        "? untracked folder/测试 文件.md",
        "! ignored.log",
    ] {
        raw.extend_from_slice(entry.as_bytes());
        raw.push(0);
    }

    let snap = parse_porcelain_v2_z(&raw);
    assert_eq!(snap.branch.as_deref(), Some("feature/scm-panel"));
    assert_eq!(snap.ahead, 3);
    assert_eq!(snap.behind, 2);

    assert_eq!(snap.staged.len(), 3);
    assert_eq!(
        snap.staged[0].rel_path,
        PathBuf::from("dir with spaces/中文文件.rs")
    );
    assert_eq!(snap.staged[0].status, GitFileStatus::Modified);
    assert!(snap.staged[0].staged);

    assert_eq!(snap.staged[1].rel_path, PathBuf::from("added.txt"));
    assert_eq!(snap.staged[1].status, GitFileStatus::Added);

    assert_eq!(snap.staged[2].rel_path, PathBuf::from("new name/文件.rs"));
    assert_eq!(
        snap.staged[2].old_path,
        Some(PathBuf::from("old name/旧文件.rs"))
    );
    assert_eq!(snap.staged[2].status, GitFileStatus::Renamed);

    assert_eq!(snap.working_tree.len(), 3);
    assert_eq!(
        snap.working_tree[0].rel_path,
        PathBuf::from("dir with spaces/中文文件.rs")
    );
    assert_eq!(snap.working_tree[0].status, GitFileStatus::Modified);
    assert!(!snap.working_tree[0].staged);

    assert_eq!(
        snap.working_tree[1].rel_path,
        PathBuf::from("conflict dir/a b.rs")
    );
    assert_eq!(snap.working_tree[1].status, GitFileStatus::Conflicted);

    assert_eq!(
        snap.working_tree[2].rel_path,
        PathBuf::from("untracked folder/测试 文件.md")
    );
    assert_eq!(snap.working_tree[2].status, GitFileStatus::Untracked);

    // Detached HEAD & unborn branch.
    let detached = parse_porcelain_v2_z(b"# branch.oid abc\0# branch.head (detached)\0");
    assert_eq!(detached.branch, None);

    let unborn = parse_porcelain_v2_z(b"# branch.oid (initial)\0# branch.head main\0");
    assert_eq!(unborn.branch.as_deref(), Some("main"));
    assert_eq!(unborn.ahead, 0);
    assert_eq!(unborn.behind, 0);
}

#[test]
fn non_git_directory_returns_not_a_repository() {
    let dir = TempRepo::new("non_git");
    assert!(matches!(
        read_scm_snapshot(&dir.path),
        Err(GitError::NotARepository(_))
    ));
}

#[test]
fn resolve_git_dir_supports_gitdir_pointer_file() {
    let dir = TempRepo::new("gitdir_ptr");
    let real_git = dir.path.join("actual-git-meta");
    fs::create_dir_all(&real_git).unwrap();
    let wt = dir.path.join("worktree");
    fs::create_dir_all(&wt).unwrap();
    fs::write(wt.join(".git"), "gitdir: ../actual-git-meta\n").unwrap();

    let resolved = resolve_git_dir(&wt).unwrap();
    assert_eq!(
        fs::canonicalize(resolved).unwrap(),
        fs::canonicalize(real_git).unwrap()
    );
}

#[test]
fn scm_e2e_unborn_head_stage_unstage_discard_rename_and_multiline_commit() {
    let repo = TempRepo::new("e2e");
    repo.init_git();

    let rel_cjk = Path::new("docs/hello 世界.txt");
    fs::create_dir_all(repo.path.join("docs")).unwrap();
    fs::write(repo.path.join(rel_cjk), "first line\n").unwrap();

    // Unborn HEAD: read_head_blob returns empty cleanly.
    assert!(read_head_blob(&repo.path, rel_cjk).unwrap().is_empty());
    let snap0 = read_scm_snapshot(&repo.path).unwrap();
    assert_eq!(snap0.branch.as_deref(), Some("main"));
    assert!(snap0.staged.is_empty());
    assert_eq!(snap0.working_tree.len(), 1);
    assert_eq!(snap0.working_tree[0].status, GitFileStatus::Untracked);

    // Stage & unstage on unborn HEAD must keep file intact on disk.
    stage_file(&repo.path, rel_cjk).unwrap();
    let snap1 = read_scm_snapshot(&repo.path).unwrap();
    assert_eq!(snap1.staged.len(), 1);
    assert_eq!(snap1.staged[0].status, GitFileStatus::Added);
    assert_eq!(
        read_index_blob(&repo.path, rel_cjk).unwrap(),
        b"first line\n"
    );

    unstage_file(&repo.path, rel_cjk).unwrap();
    assert!(repo.path.join(rel_cjk).is_file());
    let snap2 = read_scm_snapshot(&repo.path).unwrap();
    assert!(snap2.staged.is_empty());
    assert_eq!(snap2.working_tree.len(), 1);
    assert_eq!(snap2.working_tree[0].status, GitFileStatus::Untracked);

    // Stage all & unstage all on unborn HEAD.
    stage_all(&repo.path).unwrap();
    assert_eq!(read_scm_snapshot(&repo.path).unwrap().staged.len(), 1);
    unstage_all(&repo.path).unwrap();
    assert!(read_scm_snapshot(&repo.path).unwrap().staged.is_empty());

    // Empty commit message rejected.
    stage_file(&repo.path, rel_cjk).unwrap();
    assert!(matches!(
        commit(&repo.path, "   \n\t "),
        Err(GitError::EmptyCommitMessage)
    ));

    // Multi-line commit.
    let msg = "feat: initial commit\n\nSecond paragraph line.\n- item one";
    commit(&repo.path, msg).unwrap();
    let actual_msg = repo.git(&["log", "-1", "--format=%B"]);
    assert_eq!(actual_msg.trim(), msg);
    assert_eq!(
        read_head_blob(&repo.path, rel_cjk).unwrap(),
        b"first line\n"
    );

    // Discard tracked modification restores committed content.
    fs::write(repo.path.join(rel_cjk), "dirty edit\n").unwrap();
    assert_eq!(read_scm_snapshot(&repo.path).unwrap().working_tree.len(), 1);
    discard_changes(&repo.path, rel_cjk).unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join(rel_cjk)).unwrap(),
        "first line\n"
    );

    // Discard untracked file deletes it.
    let temp_untracked = Path::new("temp_scratch.txt");
    fs::write(repo.path.join(temp_untracked), "bye\n").unwrap();
    discard_changes(&repo.path, temp_untracked).unwrap();
    assert!(!repo.path.join(temp_untracked).exists());

    // Stage/unstage on normal HEAD.
    fs::write(repo.path.join(rel_cjk), "second version\n").unwrap();
    stage_file(&repo.path, rel_cjk).unwrap();
    assert_eq!(
        read_index_blob(&repo.path, rel_cjk).unwrap(),
        b"second version\n"
    );
    unstage_file(&repo.path, rel_cjk).unwrap();
    assert_eq!(
        read_index_blob(&repo.path, rel_cjk).unwrap(),
        b"first line\n"
    );

    // Rename detection via git mv.
    discard_changes(&repo.path, rel_cjk).unwrap();
    let new_rel = Path::new("docs/renamed 文件.txt");
    repo.git(&[
        "mv",
        "docs/hello 世界.txt",
        "docs/renamed 文件.txt",
    ]);
    let snap_ren = read_scm_snapshot(&repo.path).unwrap();
    assert_eq!(snap_ren.staged.len(), 1);
    assert_eq!(snap_ren.staged[0].rel_path, new_rel);
    assert_eq!(snap_ren.staged[0].old_path, Some(rel_cjk.to_path_buf()));
    assert_eq!(snap_ren.staged[0].status, GitFileStatus::Renamed);
}

#[test]
fn hunk_stage_and_revert_apply_cleanly_with_git() {
    let repo = TempRepo::new("hunks");
    repo.init_git();

    let rel = Path::new("src/app code.rs");
    fs::create_dir_all(repo.path.join("src")).unwrap();
    let base = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\n";
    let modified = "l0\nL1_CHANGED\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nL9_CHANGED\nl10\n";
    fs::write(repo.path.join(rel), base).unwrap();
    stage_file(&repo.path, rel).unwrap();
    commit(&repo.path, "base").unwrap();

    fs::write(repo.path.join(rel), modified).unwrap();
    let left_buf = TextBuffer::from_str(BufferId(1), base);
    let right_buf = TextBuffer::from_str(BufferId(2), modified);

    let patch_h0 = build_hunk_patch(rel, left_buf.rope(), right_buf.rope(), 0).unwrap();
    let patch_h1 = build_hunk_patch(rel, left_buf.rope(), right_buf.rope(), 1).unwrap();

    // Stage only hunk 0.
    stage_hunk_patch(&repo.path, &patch_h0).unwrap();
    let indexed = String::from_utf8(read_index_blob(&repo.path, rel).unwrap()).unwrap();
    assert!(indexed.contains("L1_CHANGED"));
    assert!(indexed.contains("l9\n"));
    assert!(!indexed.contains("L9_CHANGED"));

    // Revert hunk 1 from working tree.
    revert_hunk_patch(&repo.path, &patch_h1).unwrap();
    let working = fs::read_to_string(repo.path.join(rel)).unwrap();
    assert!(working.contains("L1_CHANGED"));
    assert!(working.contains("l9\n"));
    assert!(!working.contains("L9_CHANGED"));

    // Now working tree matches index cleanly (only staged hunk 0 remains).
    let snap = read_scm_snapshot(&repo.path).unwrap();
    assert_eq!(snap.staged.len(), 1);
    assert!(snap.working_tree.is_empty());
}

#[test]
fn hunk_patch_eof_no_newline_preserves_exact_bytes() {
    let cases: &[(&str, &str)] = &[
        ("a", "a\nb\n"),
        ("a", "a\nb"),
        ("a\nb", "a"),
        ("a\nb\n", "a\nb"),
    ];
    for (idx, &(left, right)) in cases.iter().enumerate() {
        let repo = TempRepo::new(&format!("eof_nl_{idx}"));
        repo.init_git();
        let rel = Path::new("eof.txt");
        fs::write(repo.path.join(rel), left).unwrap();
        stage_file(&repo.path, rel).unwrap();
        commit(&repo.path, "base").unwrap();

        fs::write(repo.path.join(rel), right).unwrap();
        let left_buf = TextBuffer::from_str(BufferId(1), left);
        let right_buf = TextBuffer::from_str(BufferId(2), right);
        let patch = build_hunk_patch(rel, left_buf.rope(), right_buf.rope(), 0)
            .unwrap_or_else(|| panic!("expected hunk patch for {left:?} -> {right:?}"));
        stage_hunk_patch(&repo.path, &patch)
            .unwrap_or_else(|e| panic!("stage_hunk_patch failed for {left:?} -> {right:?}\n{patch}\n{e}"));
        let staged = read_index_blob(&repo.path, rel).unwrap();
        assert_eq!(
            String::from_utf8(staged).unwrap(),
            right,
            "staged blob mismatch for {left:?} -> {right:?}\npatch:\n{patch}"
        );
    }
}

#[test]
fn discard_changes_rejects_traversal_and_removes_untracked_symlink_safely() {
    let repo = TempRepo::new("discard_safe");
    repo.init_git();
    let outside = TempRepo::new("discard_outside");
    fs::write(outside.path.join("precious.txt"), "do not delete").unwrap();

    // Parent directory traversal must be rejected.
    assert!(matches!(
        discard_changes(&repo.path, Path::new("../escape.txt")),
        Err(GitError::InvalidPath(_))
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        // Symlink pointing to an external directory: discard removes the symlink itself without
        // touching the target directory or its files.
        let link_dir = repo.path.join("ext_link");
        symlink(&outside.path, &link_dir).unwrap();
        discard_changes(&repo.path, Path::new("ext_link")).unwrap();
        assert!(fs::symlink_metadata(&link_dir).is_err(), "symlink must be removed");
        assert!(
            outside.path.join("precious.txt").exists(),
            "external directory contents must NOT be deleted"
        );

        // Broken symlink: discard removes it cleanly instead of skipping.
        let broken = repo.path.join("broken_link");
        symlink(outside.path.join("does_not_exist"), &broken).unwrap();
        discard_changes(&repo.path, Path::new("broken_link")).unwrap();
        assert!(fs::symlink_metadata(&broken).is_err(), "broken symlink must be removed");

        // Intermediate symlink escaping the repo root must be rejected.
        let dir_link = repo.path.join("escape_dir");
        symlink(&outside.path, &dir_link).unwrap();
        assert!(matches!(
            discard_changes(&repo.path, Path::new("escape_dir/precious.txt")),
            Err(GitError::InvalidPath(_))
        ));
        assert!(outside.path.join("precious.txt").exists());
    }
}

#[test]
fn git_scm_worker_wakes_on_actions_and_external_index_changes() {
    let repo = TempRepo::new("worker");
    repo.init_git();
    let rel = Path::new("tracked.rs");
    fs::write(repo.path.join(rel), "fn a() {}\n").unwrap();
    stage_file(&repo.path, rel).unwrap();
    commit(&repo.path, "init").unwrap();

    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);
    let mut worker = GitScmWorker::open(
        repo.path.clone(),
        Box::new(move || {
            wakes_cb.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();

    // Wait for initial snapshot.
    let wait_for = |w: &mut GitScmWorker, pred: &dyn Fn(&rscode_workspace::GitScmSnapshot) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if let Some(snap) = w.poll_snapshot()
                && pred(&snap)
            {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    };

    assert!(wait_for(&mut worker, &|s| s.branch.as_deref() == Some("main") && s.staged.is_empty()));
    assert!(worker.latest_snapshot().is_some());
    assert_eq!(worker.branch_has_upstream(), Some(false));
    repo.git(&["branch", "tracking"]);
    repo.git(&["branch", "--set-upstream-to=tracking", "main"]);
    worker.refresh();
    assert!(wait_for(&mut worker, &|s| s.ahead == 0 && s.behind == 0));
    assert_eq!(worker.branch_has_upstream(), Some(true));
    assert!(wakes.load(Ordering::SeqCst) >= 1);

    // Modify file and stage externally via `git add` -> .git/index watcher refreshes worker.
    fs::write(repo.path.join(rel), "fn a() { 1 }\n").unwrap();
    repo.git(&["add", "tracked.rs"]);
    assert!(
        wait_for(&mut worker, &|s| s.staged.len() == 1 && s.staged[0].rel_path == rel),
        "expected .git/index watcher to refresh worker after external git add"
    );

    // Async commit via worker.
    worker.commit("feat: via worker\n\nline 2".to_owned());
    assert!(
        wait_for(&mut worker, &|s| s.staged.is_empty() && s.working_tree.is_empty()),
        "expected worker commit to clear staged and working tree"
    );
    assert!(worker.poll_error().is_none());
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).trim(),
        "feat: via worker\n\nline 2"
    );
}
