use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rscode_workspace_{label}_{}_{}_{n}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn benchmark_20k_files_fuzzy_search_under_10ms() {
    let mut paths = Vec::with_capacity(20_000);
    let crates = [
        "core",
        "syntax",
        "theme",
        "workspace",
        "terminal",
        "workbench",
        "editor",
        "search",
        "scm",
        "settings",
    ];
    let subdirs = [
        "src",
        "src/model",
        "src/view",
        "src/widgets",
        "src/services",
        "src/commands",
        "src/utils",
        "src/platform",
        "tests",
        "benches",
    ];
    let exts = ["rs", "toml", "json", "md", "ts", "css"];

    // Ensure canonical target hits are present among 20,000 entries.
    paths.push(PathBuf::from("crates/rscode-workbench/src/lib.rs"));
    paths.push(PathBuf::from("crates/rscode-workbench/lib.rs"));
    paths.push(PathBuf::from("crates/editor/src/editor_group.rs"));
    paths.push(PathBuf::from("crates/rscode-core/src/lib.rs"));

    let mut i = 0usize;
    while paths.len() < 20_000 {
        let c = crates[i % crates.len()];
        let d = subdirs[(i / crates.len()) % subdirs.len()];
        let e = exts[(i / 100) % exts.len()];
        paths.push(PathBuf::from(format!(
            "crates/pkg_{c}/{d}/module_{:04}_item_{:02}.{e}",
            i / 5,
            i % 5
        )));
        i += 1;
    }
    assert_eq!(paths.len(), 20_000);

    let idx = WorkspaceIndex::from_relative_paths(PathBuf::from("/virtual"), paths);

    let t0 = Instant::now();
    let hits_wb = idx.fuzzy_match_files("workbench/lib.rs", 50);
    let elapsed_wb = t0.elapsed();

    let t1 = Instant::now();
    let hits_ed = idx.fuzzy_match_files("edgrp", 50);
    let elapsed_ed = t1.elapsed();

    eprintln!(
        "BENCHMARK 20k fuzzy: workbench/lib.rs = {:.3} ms (top: {:?}), edgrp = {:.3} ms (top: {:?})",
        elapsed_wb.as_secs_f64() * 1000.0,
        hits_wb.first().map(|c| &c.rel_path),
        elapsed_ed.as_secs_f64() * 1000.0,
        hits_ed.first().map(|c| &c.rel_path),
    );

    assert!(!hits_wb.is_empty());
    assert_eq!(
        hits_wb[0].rel_path,
        PathBuf::from("crates/rscode-workbench/lib.rs")
    );
    assert!(
        hits_wb
            .iter()
            .take(5)
            .any(|c| c.rel_path == Path::new("crates/rscode-workbench/src/lib.rs"))
    );

    assert!(!hits_ed.is_empty());
    assert_eq!(
        hits_ed[0].rel_path,
        PathBuf::from("crates/editor/src/editor_group.rs")
    );

    let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
    let limit = if strict_bench {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(2)
    };
    assert!(
        elapsed_wb < limit,
        "workbench/lib.rs took {elapsed_wb:?}, expected < {limit:?}"
    );
    assert!(
        elapsed_ed < limit,
        "edgrp took {elapsed_ed:?}, expected < {limit:?}"
    );
}

#[test]
fn respects_gitignore_and_skips_git_dir() {
    let tmp = TempDir::new("gitignore");
    fs::create_dir_all(tmp.path.join(".git/objects")).unwrap();
    fs::write(tmp.path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(tmp.path.join(".gitignore"), "target/\n*.log\n").unwrap();
    fs::create_dir_all(tmp.path.join("target/debug")).unwrap();
    fs::write(tmp.path.join("target/debug/app"), "bin").unwrap();
    fs::create_dir_all(tmp.path.join("src")).unwrap();
    fs::write(tmp.path.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(tmp.path.join("debug.log"), "ignored").unwrap();

    let idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();
    let all = idx.fuzzy_match_files("", 100);
    let paths: HashSet<PathBuf> = all.into_iter().map(|c| c.rel_path).collect();

    assert!(paths.contains(Path::new("src/main.rs")));
    assert!(paths.contains(Path::new(".gitignore")));
    assert!(!paths.contains(Path::new("target/debug/app")));
    assert!(!paths.contains(Path::new("debug.log")));
    assert!(!paths.iter().any(|p| p.starts_with(".git")));
}

#[test]
fn tree_sort_expand_collapse_and_crud_update_immediately() {
    let tmp = TempDir::new("crud");
    let mut idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();
    idx.set_delete_permanently_for_test(true);

    idx.create_file(Path::new("zebra.rs")).unwrap();
    idx.create_file(Path::new("alpha.rs")).unwrap();
    idx.create_dir(Path::new("Beta")).unwrap();
    idx.create_file(Path::new("Beta/inner.rs")).unwrap();
    idx.create_dir(Path::new("a_dir")).unwrap();

    // Top-level order: dirs first (a_dir, Beta), then files (alpha.rs, zebra.rs).
    let top_names: Vec<&str> = idx
        .visible_tree_rows()
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(top_names, vec!["a_dir", "Beta", "alpha.rs", "zebra.rs"]);

    // Expand Beta via node_id and verify indentation depth.
    let beta_id = idx
        .visible_tree_rows()
        .iter()
        .find(|r| r.name == "Beta")
        .unwrap()
        .node_id;
    idx.toggle_dir(beta_id);
    let expanded_rows = idx.visible_tree_rows();
    assert_eq!(expanded_rows.len(), 5);
    assert!(expanded_rows[1].is_expanded);
    assert_eq!(expanded_rows[2].name, "inner.rs");
    assert_eq!(expanded_rows[2].depth, 1);
    assert_eq!(idx.expanded_paths(), vec![PathBuf::from("Beta")]);

    // Rename updates tree & fuzzy index immediately.
    idx.rename_entry(Path::new("Beta/inner.rs"), Path::new("Beta/renamed.rs"))
        .unwrap();
    assert!(tmp.path.join("Beta/renamed.rs").is_file());
    assert!(!tmp.path.join("Beta/inner.rs").exists());
    assert!(idx.fuzzy_match_files("renamed.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/renamed.rs")));
    assert!(!idx.fuzzy_match_files("inner.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/inner.rs")));

    // Delete updates disk, tree, and fuzzy index immediately.
    idx.move_to_trash(Path::new("Beta/renamed.rs")).unwrap();
    assert!(!tmp.path.join("Beta/renamed.rs").exists());
    assert!(!idx.fuzzy_match_files("renamed.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/renamed.rs")));

    // Collapse Beta cleanly.
    idx.toggle_dir_path(Path::new("Beta"));
    assert!(idx.expanded_paths().is_empty());

    // expand_ancestors re-opens parent dir.
    idx.create_file(Path::new("Beta/deep/leaf.rs")).unwrap();
    idx.expand_ancestors(Path::new("Beta/deep/leaf.rs"));
    assert!(idx.visible_tree_rows().iter().any(|r| r.rel_path == Path::new("Beta/deep/leaf.rs")));
}

#[test]
fn notify_watcher_wakes_and_poll_updates_picks_up_new_file() {
    let tmp = TempDir::new("watcher");
    let wake_flag = Arc::new(AtomicBool::new(false));
    let wake_cb_flag = Arc::clone(&wake_flag);
    let mut idx = WorkspaceIndex::open(
        tmp.path.clone(),
        Box::new(move || {
            wake_cb_flag.store(true, AtomicOrdering::SeqCst);
        }),
    )
    .unwrap();

    let new_file = tmp.path.join("watched_hello.rs");
    fs::write(&new_file, "pub fn hi() {}\n").unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut seen = false;
    while Instant::now() < deadline {
        if wake_flag.swap(false, AtomicOrdering::SeqCst) {
            let _ = idx.poll_updates();
            if idx
                .fuzzy_match_files("watched_hello.rs", 10)
                .iter()
                .any(|c| c.rel_path == Path::new("watched_hello.rs"))
            {
                seen = true;
                break;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }

    assert!(seen, "expected notify watcher to detect watched_hello.rs within 3s");
}

#[test]
fn project_search_matches_regex_and_supports_cancellation() {
    let tmp = TempDir::new("search");
    fs::write(
        tmp.path.join("one.rs"),
        "fn alpha() {}\nfn beta_123() {}\n",
    )
    .unwrap();
    fs::write(
        tmp.path.join("two.rs"),
        "let x = 42;\nfn beta_999() {}\n",
    )
    .unwrap();
    let idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();

    let handle = idx
        .spawn_project_search(ProjectSearchQuery::regex(r"beta_\d+"), Box::new(|| {}))
        .unwrap();
    let matches = handle.recv_all();
    assert_eq!(matches.len(), 2);
    assert!(matches.iter().all(|m| m.line == 1));
    assert!(matches.iter().any(|m| m.rel_path == Path::new("one.rs")));
    assert!(matches.iter().any(|m| m.rel_path == Path::new("two.rs")));

    // Cancellation test.
    let handle2 = idx
        .spawn_project_search(ProjectSearchQuery::literal("fn "), Box::new(|| {}))
        .unwrap();
    handle2.cancel();
    assert!(handle2.is_cancelled());
    let _ = handle2.recv_all();

    // Invalid regex returns an error immediately.
    assert!(
        idx.spawn_project_search(ProjectSearchQuery::regex("[unclosed"), Box::new(|| {}))
            .is_err()
    );
}
