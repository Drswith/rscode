use std::{fs, path::Path, process::Command};

fn run_git_ok(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap_or_else(|e| panic!("failed to run git {args:?}: {e}"));
    assert!(status.success(), "git {args:?} failed with {status}");
}

pub fn build_branch_merge_repo(ws: &Path) {
    run_git_ok(ws, &["init", "-b", "main"]);
    run_git_ok(ws, &["config", "user.email", "t3@rscode.local"]);
    run_git_ok(ws, &["config", "user.name", "rscode-t3"]);

    // Commit 1: base on main.
    fs::write(ws.join("README.md"), "# demo\n").unwrap();
    run_git_ok(ws, &["add", "README.md"]);
    run_git_ok(ws, &["commit", "-m", "initial commit"]);

    // Branch `feature` -> Commit 2.
    run_git_ok(ws, &["checkout", "-b", "feature"]);
    fs::write(ws.join("feature.rs"), "pub fn feat() -> u32 { 1 }\n").unwrap();
    run_git_ok(ws, &["add", "feature.rs"]);
    run_git_ok(ws, &["commit", "-m", "add feature"]);

    // Back to `main` -> Commit 3.
    run_git_ok(ws, &["checkout", "main"]);
    fs::write(ws.join("main.rs"), "fn main() {}\n").unwrap();
    run_git_ok(ws, &["add", "main.rs"]);
    run_git_ok(ws, &["commit", "-m", "main progress"]);

    // Merge `feature` into `main` -> Commit 4 (merge commit).
    run_git_ok(ws, &["merge", "--no-ff", "feature", "-m", "merge feature"]);
    run_git_ok(ws, &["tag", "v1"]);
}
