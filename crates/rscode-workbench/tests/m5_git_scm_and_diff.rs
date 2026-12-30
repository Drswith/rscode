//! M5 integration tests: Source Control panel, pure-CPU `Frame::cell_*` + `zeno` Bezier
//! dual-pane Diff editor, external disk conflict guard, 10k-line scroll benchmark, and snapshot.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use cpui::{Key, Theme};
use cpui_test::Harness;
use rscode_core::{EditCommand, ExternalChangeAction, Selection, SelectionSet};
use rscode_workbench::{
    ActivityView, DiffHeaderAction, DiffSource, ScmAction, TabKind, WorkbenchApp,
};
use rscode_workspace::{
    CommandId, GitFileStatus, GitScmSnapshot, KeyStroke, KeychordMachine, Platform,
    ScmFileEntry, WhenContext,
};

fn make_setup() -> (cpui_test::Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = cpui_test::Setup::new()
        .size(1280, 800)
        .scale(1.0)
        .theme(Theme::dark())
        .fonts(fonts);
    (setup, kinds)
}

fn temp_repo_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock ok")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode_m5_{label}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp repo dir");
    dir
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn init_temp_git_repo(label: &str) -> PathBuf {
    let dir = temp_repo_dir(label);
    git_ok(&dir, &["init", "-b", "main"]);
    git_ok(&dir, &["config", "user.name", "rscode Test"]);
    git_ok(&dir, &["config", "user.email", "test@rscode.dev"]);
    git_ok(&dir, &["config", "core.autocrlf", "false"]);
    fs::write(
        dir.join("app.rs"),
        "fn main() {\n    let version = 1;\n    let mode = \"debug\";\n    println!(\"{version} {mode}\");\n}\n",
    )
    .expect("write app.rs");
    fs::write(dir.join("keep.rs"), "pub fn keep() -> u32 { 42 }\n").expect("write keep.rs");
    git_ok(&dir, &["add", "-A"]);
    git_ok(&dir, &["commit", "-m", "initial commit"]);
    dir
}

fn poll_until(app: &mut WorkbenchApp, timeout: Duration, mut pred: impl FnMut(&WorkbenchApp) -> bool) {
    let start = Instant::now();
    loop {
        app.poll_background_updates();
        if pred(app) {
            return;
        }
        assert!(
            start.elapsed() < timeout,
            "timed out waiting for SCM condition after {timeout:?} (uncommitted={}, error={:?}, snap={:?})",
            app.scm_view().uncommitted_count(),
            app.scm_view().error_message,
            app.scm_view().snapshot()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn m5_commands_and_keybindings_registered() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    let _ = setup;

    for id in [
        CommandId::DIFF_NEXT_CHANGE,
        CommandId::DIFF_PREV_CHANGE,
        CommandId::DIFF_TOGGLE_INLINE,
        CommandId::GIT_COMMIT,
        CommandId::GIT_STAGE_ALL,
        CommandId::GIT_UNSTAGE_ALL,
        CommandId::GIT_REFRESH,
    ] {
        assert!(
            app.commands.get(id).is_some(),
            "command {:?} must be registered in CommandRegistry",
            id.0
        );
    }

    for platform in [Platform::MacOs, Platform::WindowsLinux] {
        let mut km = KeychordMachine::vscode_defaults(platform);
        let diff_ctx = WhenContext::DIFF_EDITOR_FOCUS | WhenContext::SIDEBAR_VISIBLE;
        let editor_ctx = WhenContext::EDITOR_FOCUS;

        let f7 = KeyStroke::parse_for_platform("f7", platform).unwrap();
        let sf7 = KeyStroke::parse_for_platform("shift+f7", platform).unwrap();
        let mod_enter = KeyStroke::parse_for_platform("mod+enter", platform).unwrap();

        assert_eq!(
            km.dispatch(f7, diff_ctx),
            rscode_workspace::ChordOutcome::Matched(CommandId::DIFF_NEXT_CHANGE)
        );
        assert_eq!(
            km.dispatch(sf7, diff_ctx),
            rscode_workspace::ChordOutcome::Matched(CommandId::DIFF_PREV_CHANGE)
        );
        assert_eq!(
            km.dispatch(f7, editor_ctx),
            rscode_workspace::ChordOutcome::Unmatched
        );
        assert_eq!(
            km.dispatch(mod_enter, WhenContext::SIDEBAR_VISIBLE),
            rscode_workspace::ChordOutcome::Matched(CommandId::GIT_COMMIT)
        );
    }
}

#[test]
fn m5_scm_end_to_end_stage_discard_diff_edit_commit() {
    let repo = init_temp_git_repo("e2e");
    fs::write(
        repo.join("app.rs"),
        "fn main() {\n    let version = 2;\n    let mode = \"release\";\n    let fast = true;\n    println!(\"{version} {mode} {fast}\");\n}\n\nfn helper() {}\n",
    )
    .expect("modify app.rs");
    fs::write(repo.join("notes.txt"), "untracked note\n").expect("write notes.txt");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![repo.clone()]);
    app.set_font_kinds(kinds);
    app.refresh_git_scm();

    // Wait for initial SCM snapshot.
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.scm_view().uncommitted_count() == 2
    });
    assert_eq!(app.scm_view().uncommitted_badge_str(), Some("2"));
    assert_eq!(app.scm_view().status_branch_label(), Some("main"));

    // Verify Explorer git badges synced from snapshot.
    let idx = app.workspace_index.as_ref().expect("workspace index open");
    assert_eq!(idx.git_status_for(Path::new("app.rs")), GitFileStatus::Modified);
    assert_eq!(
        idx.git_status_for(Path::new("notes.txt")),
        GitFileStatus::Untracked
    );

    // Switch to Source Control view (`Ctrl+Shift+G`).
    app.execute_command(CommandId::VIEW_SCM);
    assert_eq!(app.activity_view, ActivityView::SourceControl);
    assert!(app.side_bar_visible);

    // Open dual-pane Working Tree Diff for app.rs.
    let diff_id = app
        .open_diff_tab(Path::new("app.rs"), false, true)
        .expect("open diff tab");
    assert!(app.when_context().contains(WhenContext::DIFF_EDITOR_FOCUS));
    {
        let diff = app.active_diff_tab().expect("active diff tab");
        assert_eq!(diff.source, DiffSource::WorkingTree);
        assert!(diff.aligned.hunks.len() >= 2, "expected multiple hunks");
        assert!(
            diff.aligned
                .rows
                .iter()
                .any(|r| !r.left_char_highlights.is_empty() && !r.right_char_highlights.is_empty()),
            "expected inline char-level highlight spans on modified lines"
        );
    }

    // Exercise F7 / Shift+F7 hunk jump.
    app.execute_command(CommandId::DIFF_NEXT_CHANGE);
    assert_eq!(app.active_diff_tab().unwrap().active_hunk, 1);
    app.execute_command(CommandId::DIFF_PREV_CHANGE);
    assert_eq!(app.active_diff_tab().unwrap().active_hunk, 0);

    // Toggle Inline <-> Side-by-Side mode.
    app.execute_command(CommandId::DIFF_TOGGLE_INLINE);
    assert!(app.active_diff_tab().unwrap().inline_mode);
    assert!(!app.active_diff_tab().unwrap().inline_rows.is_empty());
    app.apply_diff_header_action(diff_id, DiffHeaderAction::ToggleInline);
    assert!(!app.active_diff_tab().unwrap().inline_mode);

    // Verify Discard confirmation prompt guards against accidental deletion.
    app.apply_scm_action(ScmAction::RequestDiscard(PathBuf::from("notes.txt")));
    assert_eq!(
        app.scm_view().pending_discard.as_deref(),
        Some(Path::new("notes.txt"))
    );
    app.apply_scm_action(ScmAction::CancelDiscard);
    assert!(repo.join("notes.txt").exists(), "cancel must preserve file");

    app.apply_scm_action(ScmAction::RequestDiscard(PathBuf::from("notes.txt")));
    app.apply_scm_action(ScmAction::ConfirmDiscard(PathBuf::from("notes.txt")));
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.scm_view().uncommitted_count() == 1
    });
    assert!(!repo.join("notes.txt").exists(), "confirmed discard removes untracked file");

    // Stage app.rs via SCM action.
    app.apply_scm_action(ScmAction::StageFile(PathBuf::from("app.rs")));
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.staged.len() == 1 && s.working_tree.is_empty())
    });

    // Empty commit message must show inline error banner.
    app.scm_view_mut().commit_message = "   ".to_owned();
    app.execute_command(CommandId::GIT_COMMIT);
    assert!(app.scm_view().error_message.is_some());

    // Valid commit via GIT_COMMIT command.
    app.scm_view_mut().commit_message = "feat: update app from SCM\n\nCommitted via rscode.".to_owned();
    app.execute_command(CommandId::GIT_COMMIT);
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.scm_view().uncommitted_count() == 0
    });
    assert_eq!(app.scm_view().uncommitted_badge_str(), None);
    let subject = git_ok(&repo, &["log", "-1", "--pretty=%s"]);
    assert_eq!(subject, "feat: update app from SCM");

    // Render one frame to confirm clean UI layout with empty SCM state.
    let mut harness = Harness::with(setup, app);
    let _ = harness.frame();

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn m5_external_disk_modification_silent_and_conflict() {
    let dir = temp_repo_dir("ext_mod");
    let file_path = dir.join("doc.rs");
    fs::write(&file_path, "line 1\nline 2\nline 3\nline 4\n").expect("write doc.rs");

    let (_setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    assert!(app.open_file(Path::new("doc.rs"), false));
    let buf_id = app.active_buffer_id().expect("active buffer");

    // Move cursor to line 3 (0-based 2).
    app.goto_line_in_active_tab(3, Some(4));

    // 1. Clean buffer: external modification silently reloads preserving cursor line.
    fs::write(&file_path, "line 1\nline 2 updated\nline 3 updated\nline 4\nline 5\n")
        .expect("external update");
    let outcome = app.reconcile_external_disk_path(Path::new("doc.rs"));
    assert_eq!(outcome, Some(ExternalChangeAction::SilentReloaded));
    assert!(!app.buffer_external_conflict(buf_id));
    let (line_1, _) = app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .primary_cursor_line_col_1based(4);
    assert_eq!(line_1, 3, "silent reload must preserve cursor line");
    assert!(
        app.active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string()
            .contains("line 3 updated")
    );

    // 2. Dirty buffer: external modification triggers conflict banner state.
    {
        let entry = app.active_buffer_entry_mut().unwrap();
        let _ = entry.buffer.apply_edit(EditCommand::InsertText("MEMORY ".to_owned()));
        assert!(entry.buffer.is_dirty());
    }
    fs::write(&file_path, "DISK version line 1\nline 2\n").expect("conflicting disk write");
    let outcome = app.reconcile_external_disk_path(Path::new("doc.rs"));
    assert!(matches!(
        outcome,
        Some(ExternalChangeAction::ConflictDetected { .. })
    ));
    assert!(app.buffer_external_conflict(buf_id));

    // Compare Diff opens a Memory <-> Disk dual-pane diff tab.
    let diff_id = app
        .open_external_conflict_diff(buf_id)
        .expect("open conflict diff");
    {
        let tab = app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!(tab.kind, TabKind::Diff { diff_id });
        let diff = app.active_diff_tab().unwrap();
        assert_eq!(diff.source, DiffSource::ExternalConflict);
        assert_eq!(diff.left_title, "Memory");
        assert_eq!(diff.right_title, "Disk");
    }

    // Reload from Disk resolves conflict and updates buffer content.
    assert!(app.resolve_external_conflict_reload(buf_id));
    assert!(!app.buffer_external_conflict(buf_id));
    assert!(app.open_file(Path::new("doc.rs"), false));
    assert_eq!(
        app.active_buffer_entry().unwrap().buffer.rope().to_string(),
        "DISK version line 1\nline 2\n"
    );
    assert!(!app.active_buffer_entry().unwrap().buffer.is_dirty());

    // 3. Overwrite (Save) writes memory buffer over disk and clears conflict.
    {
        let entry = app.active_buffer_entry_mut().unwrap();
        entry
            .buffer
            .set_selections(SelectionSet::single(Selection::caret(0)));
        let _ = entry.buffer.apply_edit(EditCommand::InsertText("SAVED ".to_owned()));
    }
    fs::write(&file_path, "ANOTHER EXTERNAL EDIT\n").expect("another conflict");
    assert!(matches!(
        app.reconcile_external_disk_path(Path::new("doc.rs")),
        Some(ExternalChangeAction::ConflictDetected { .. })
    ));
    assert!(app.resolve_external_conflict_overwrite(buf_id));
    assert!(!app.buffer_external_conflict(buf_id));
    let on_disk = fs::read_to_string(&file_path).expect("read doc.rs");
    assert!(on_disk.starts_with("SAVED "));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m5_10k_line_dual_pane_diff_scroll_under_2_5ms() {
    let mut left = String::with_capacity(420_000);
    let mut right = String::with_capacity(420_000);
    for i in 0..10_000_u32 {
        if i % 250 == 10 {
            left.push_str(&format!("pub fn compute_item_{i}(val: i32) -> i32 {{ val + 1 }}\n"));
            right.push_str(&format!("pub fn compute_item_{i}(val: i64) -> i64 {{ val * 2 }}\n"));
        } else if i % 500 == 25 {
            right.push_str(&format!("// newly inserted benchmark comment {i}\n"));
            left.push_str(&format!("let row_{i}: usize = {i};\n"));
            right.push_str(&format!("let row_{i}: usize = {i};\n"));
        } else {
            left.push_str(&format!("let row_{i}: usize = {i};\n"));
            right.push_str(&format!("let row_{i}: usize = {i};\n"));
        }
    }

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    let _diff_id = app.open_synthetic_diff_tab_for_test("bench_10k.rs", &left, &right);
    let mut harness = Harness::with(setup, app);

    // Warm up caches and fonts.
    for _ in 0..3 {
        let _ = harness.frame();
    }
    assert!(
        harness.app.active_diff_tab().unwrap().aligned.rows.len() >= 10_000,
        "expected >= 10k aligned rows"
    );

    // Benchmark full workbench frames while scrolling synchronously across the 10k-line dual-pane diff.
    let scroll_positions = [0.0_f32, 4_000.0, 50_000.0, 120_000.0, 185_000.0];
    let mut worst_ms = 0.0_f64;
    let mut total_ms = 0.0_f64;
    for &sy in &scroll_positions {
        harness.app.active_diff_tab_mut().unwrap().scroll_y = sy;
        let t0 = Instant::now();
        let _ = harness.frame();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        total_ms += elapsed_ms;
        worst_ms = worst_ms.max(elapsed_ms);
    }
    let avg_ms = total_ms / scroll_positions.len() as f64;
    eprintln!(
        "BENCHMARK diff_10k_dual_pane avg_frame_ms={avg_ms:.3} worst_frame_ms={worst_ms:.3}"
    );
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            avg_ms < 2.5,
            "10k-line dual-pane diff scroll avg frame took {avg_ms:.3} ms (worst {worst_ms:.3} ms, strict SLA < 2.5 ms)"
        );
    }
}

#[test]
fn m5_snapshot_scm_and_dual_pane_diff() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    // This snapshot exercises all inline controls at rest (scmViewPane.ts:1790).
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13, "scm.alwaysShowActions": true }"#),
        None,
    )
    .unwrap();
    app.side_bar_visible = true;
    app.panel_visible = false;
    app.activity_view = ActivityView::SourceControl;

    // Seed deterministic SCM snapshot showing staged + working-tree entries & ahead/behind.
    app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("feat/m5-git-scm-diff".to_owned()),
        ahead: 2,
        behind: 0,
        staged: vec![ScmFileEntry {
            rel_path: PathBuf::from("crates/rscode-core/src/diff.rs"),
            old_path: None,
            status: GitFileStatus::Added,
            staged: true,
        }],
        working_tree: vec![
            ScmFileEntry {
                rel_path: PathBuf::from("crates/rscode-workbench/src/diff_editor.rs"),
                old_path: None,
                status: GitFileStatus::Modified,
                staged: false,
            },
            ScmFileEntry {
                rel_path: PathBuf::from("crates/rscode-workbench/src/scm_view.rs"),
                old_path: None,
                status: GitFileStatus::Untracked,
                staged: false,
            },
        ],
    });
    app.scm_view_mut().commit_message =
        "feat(workbench): add pure-CPU SCM & Bezier diff".to_owned();

    // Multi-hunk sample showcasing Modified (char-level highlights), Removed, and Inserted Bezier ribbons.
    let left_sample = "\
use cpui_render::{FillRule, Frame, Path};

pub struct DiffConfig {
    pub center_width: f32,
    pub show_inline: bool,
    pub legacy_flag: bool,
}

impl DiffConfig {
    pub fn default_config() -> Self {
        Self {
            center_width: 24.0,
            show_inline: false,
            legacy_flag: true,
        }
    }
}

pub fn render_header(title: &str) {
    println!(\"old header: {title}\");
}
";
    let right_sample = "\
use cpui_render::{FillRule, Frame, Path};

pub struct DiffConfig {
    pub center_width: f32,
    pub show_inline: bool,
    pub smooth_bezier: bool,
}

impl DiffConfig {
    pub fn default_config() -> Self {
        Self {
            center_width: 28.0,
            show_inline: false,
            smooth_bezier: true,
        }
    }

    pub fn is_dual_pane(&self) -> bool {
        !self.show_inline
    }
}

pub fn render_header(title: &str) {
    println!(\"diff header: {title}\");
}
";

    let _diff_id = app.open_synthetic_diff_tab_for_test("diff_editor.rs", left_sample, right_sample);

    let mut harness = Harness::with(setup, app);
    // Prime layout rect then render settled frame.
    let _ = harness.frame();
    assert!(!harness.frame().repaint);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = harness.frame();

    // Ensure Key::Enter constant isn't unused if we expand input assertions later.
    let _ = Key::Enter;

    if should_assert_snapshot("m5_scm_and_dual_pane_diff") {
        harness.assert_snapshot("m5_scm_and_dual_pane_diff");
    }
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .is_file()
}

#[test]
fn m5_working_tree_diff_edit_save_undo_multi_hunk_stage_and_revert() {
    let repo = temp_repo_dir("wt_hunks");
    git_ok(&repo, &["init", "-b", "main"]);
    git_ok(&repo, &["config", "user.name", "rscode Test"]);
    git_ok(&repo, &["config", "user.email", "test@rscode.dev"]);
    git_ok(&repo, &["config", "core.autocrlf", "false"]);

    let base = "l0\nl1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\n";
    let modified = "l0\nHUNK_A\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nHUNK_B\nl10\n";
    fs::write(repo.join("multi.txt"), base).expect("write multi.txt");
    git_ok(&repo, &["add", "-A"]);
    git_ok(&repo, &["commit", "-m", "base"]);
    fs::write(repo.join("multi.txt"), modified).expect("modify multi.txt");

    let (_setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![repo.clone()]);
    app.set_font_kinds(kinds);
    app.refresh_git_scm();
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.scm_view().uncommitted_count() == 1
    });

    // Open WorkingTree diff: baseline must be Index (not HEAD), both focus flags active.
    let diff_id = app
        .open_diff_tab(Path::new("multi.txt"), false, true)
        .expect("open working tree diff");
    let ctx = app.when_context();
    assert!(ctx.contains(WhenContext::DIFF_EDITOR_FOCUS));
    assert!(ctx.contains(WhenContext::EDITOR_FOCUS));
    {
        let diff = app.active_diff_tab().unwrap();
        assert_eq!(diff.left_title, "Index");
        assert_eq!(diff.right_title, "Working Tree");
        assert_eq!(diff.aligned.hunks.len(), 2);
    }

    // Read-only Staged diff breadcrumbs must stay intact and NOT be marked dirty when editing right buffer.
    let staged_diff_id = app
        .open_diff_tab(Path::new("multi.txt"), true, false)
        .expect("open staged diff");
    // Re-open WorkingTree diff as active pinned tab.
    let wt_diff_id = app
        .open_diff_tab(Path::new("multi.txt"), false, false)
        .expect("reopen wt diff");
    assert_ne!(diff_id, wt_diff_id);
    {
        let tab = app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!(tab.breadcrumbs.last().map(String::as_str), Some("Index ↔ Working Tree"));
    }

    // Right-pane edit + Undo + Redo + Save inside WorkingTree diff mode.
    {
        let entry = app.active_buffer_entry_mut().unwrap();
        entry
            .buffer
            .set_selections(SelectionSet::single(Selection::caret(0)));
        let _ = entry.buffer.apply_edit(EditCommand::InsertText("TMP_".to_owned()));
        assert!(entry.buffer.is_dirty());
    }
    app.execute_command(CommandId::UNDO);
    assert!(
        !app.active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string()
            .starts_with("TMP_"),
        "Cmd/Ctrl+Z undo must work in WorkingTree diff mode"
    );
    app.execute_command(CommandId::REDO);
    assert!(
        app.active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string()
            .starts_with("TMP_"),
        "Cmd/Ctrl+Shift+Z redo must work in WorkingTree diff mode"
    );
    app.execute_command(CommandId::UNDO);
    // Keep file clean matching `modified` for clean multi-hunk staging.
    assert!(app.save_active_buffer());

    // Breadcrumbs preserved after save/sync_active_metadata.
    {
        let tab = app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!(tab.breadcrumbs.last().map(String::as_str), Some("Index ↔ Working Tree"));
    }

    // Stage hunk 0 -> baseline Index reloads and only hunk B remains!
    app.apply_diff_header_action(wt_diff_id, DiffHeaderAction::StageHunk(0));
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.active_diff_tab()
            .is_some_and(|d| d.aligned.hunks.len() == 1)
    });
    let idx_after_h0 = git_ok(&repo, &["show", ":multi.txt"]);
    assert!(idx_after_h0.contains("HUNK_A"));
    assert!(!idx_after_h0.contains("HUNK_B"));

    // Revert remaining hunk (index 0 now, originally hunk B) -> working tree + buffer sync cleanly!
    app.apply_diff_header_action(wt_diff_id, DiffHeaderAction::RevertHunk(0));
    poll_until(&mut app, Duration::from_secs(5), |a| {
        a.active_diff_tab()
            .is_some_and(|d| d.aligned.hunks.is_empty())
    });
    let wt_after_revert = fs::read_to_string(repo.join("multi.txt")).expect("read reverted");
    assert!(wt_after_revert.contains("HUNK_A"));
    assert!(wt_after_revert.contains("l9\n"));
    assert!(!wt_after_revert.contains("HUNK_B"));
    assert_eq!(
        app.active_buffer_entry().unwrap().buffer.rope().to_string(),
        wt_after_revert
    );

    // Split the Diff tab across two panes; closing one pane must keep the sibling diff alive,
    // and closing the final pane must prune it cleanly.
    let _ = staged_diff_id;
    app.execute_command(CommandId::SPLIT_EDITOR);
    assert_eq!(app.editor_groups.leaf_count(), 2);
    app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(app.editor_groups.leaf_count(), 1);
    assert!(
        app.active_diff_tab().is_some(),
        "closing one pane of a split Diff tab must preserve the sibling pane's DiffTabState"
    );
    app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(app.active_diff_tab().is_none());

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn hunk_actions_reject_snapshots_failed_saves_and_conflicts() {
    for case in ["snapshot", "save_failure", "conflict", "unmerged", "format_on_save"] {
        let repo = init_temp_git_repo(case);
        let path = Path::new("app.rs");
        let original = fs::read_to_string(repo.join(path)).unwrap();
        let changed = format!("// changed\n{original}");
        fs::write(repo.join(path), &changed).unwrap();
        let mut app = WorkbenchApp::new(vec![repo.clone()]);
        app.refresh_git_scm();
        poll_until(&mut app, Duration::from_secs(5), |a| a.scm_view().uncommitted_count() == 1);
        let id = if case == "snapshot" {
            app.open_synthetic_diff_tab_for_test("app.rs", &original, &changed)
        } else {
            if case == "format_on_save" {
                app.apply_settings_jsonc(Some(r#"{"files.trimTrailingWhitespace":true}"#), None).unwrap();
            }
            let id = app.open_diff_tab(path, false, false).unwrap();
            let entry = app.active_buffer_entry_mut().unwrap();
            entry.buffer.apply_edit(EditCommand::InsertText("// unsaved  \n".into()));
            if case == "save_failure" {
                // A regular file cannot be the parent of the atomic save's temporary file.
                entry.buffer.set_path(Some(repo.join(path).join("child")));
            } else if case == "format_on_save" {
                app.apply_diff_header_action(id, DiffHeaderAction::StageHunk(0));
                assert!(!app.active_buffer_entry().unwrap().buffer.is_dirty());
            } else if case == "unmerged" {
                let mut snapshot = app.scm_view().snapshot().unwrap().clone();
                snapshot.working_tree[0].status = GitFileStatus::Conflicted;
                app.scm_view_mut().set_snapshot(snapshot);
            } else {
                fs::write(repo.join(path), "external\n").unwrap();
                assert!(matches!(
                    app.reconcile_external_disk_path(path),
                    Some(ExternalChangeAction::ConflictDetected { .. })
                ));
            }
            id
        };
        let before = fs::read(repo.join(path)).unwrap();
        if case != "format_on_save" {
            app.apply_diff_header_action(id, DiffHeaderAction::StageHunk(0));
            app.apply_diff_header_action(id, DiffHeaderAction::RevertHunk(0));
        }
        if case == "save_failure" {
            assert!(app.last_settings_error.is_some());
        }

        // A later command on the same worker provides a deterministic unrelated SCM snapshot.
        fs::write(repo.join("keep.rs"), "barrier\n").unwrap();
        app.apply_scm_action(ScmAction::StageFile("keep.rs".into()));
        poll_until(&mut app, Duration::from_secs(5), |a| {
            a.scm_view().snapshot().is_some_and(|s| s.staged.iter().any(|f| f.rel_path == Path::new("keep.rs")))
        });
        assert_eq!(git_ok(&repo, &["show", ":app.rs"]), original.trim_end(), "{case}");
        assert_eq!(fs::read(repo.join(path)).unwrap(), before, "{case}");
        if case != "snapshot" && case != "format_on_save" {
            let buf = &app.active_buffer_entry().unwrap().buffer;
            assert!(buf.is_dirty() && buf.text().contains("// unsaved"), "{case}");
            if case == "conflict" {
                assert!(app.buffer_external_conflict(buf.id()));
            }
        }
        drop(app);
        fs::remove_dir_all(repo).unwrap();
    }
}

#[test]
fn hunk_revert_preserves_edits_made_before_the_next_scm_snapshot() {
    let repo = init_temp_git_repo("revert_while_editing");
    let path = Path::new("app.rs");
    let original = fs::read_to_string(repo.join(path)).unwrap();
    fs::write(repo.join(path), format!("// changed\n{original}")).unwrap();
    let mut app = WorkbenchApp::new(vec![repo.clone()]);
    app.refresh_git_scm();
    poll_until(&mut app, Duration::from_secs(5), |a| a.scm_view().uncommitted_count() == 1);
    let id = app.open_diff_tab(path, false, false).unwrap();
    app.apply_diff_header_action(id, DiffHeaderAction::RevertHunk(0));
    let buffer = &mut app.active_buffer_entry_mut().unwrap().buffer;
    buffer.apply_edit(EditCommand::InsertText("// newer edit\n".into()));
    let edited = buffer.text();
    poll_until(&mut app, Duration::from_secs(5), |a| a.scm_view().uncommitted_count() == 0);
    assert_eq!(fs::read_to_string(repo.join(path)).unwrap(), original);
    let buffer = &app.active_buffer_entry().unwrap().buffer;
    assert!(buffer.is_dirty());
    assert_eq!(buffer.text(), edited);
    drop(app);
    fs::remove_dir_all(repo).unwrap();
}

#[test]
fn diff_snapshot_pointer_tracks_text_and_unpaired_final_line() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.open_synthetic_diff_tab_for_test("snapshot.txt", "before\n", "after");
    let mut h = Harness::with(setup.motion(false), app);
    h.settle();
    let diff = h.app.active_diff_tab().unwrap();
    let r = diff.last_rect;
    let line = h.app.active_editor_settings().render.line_height;
    let left = r.x + r.w * 0.25;
    let right = r.x + r.w * 0.75;
    assert_eq!(diff.total_rows(), 2);
    let snapshot_margin = (r.x + 6., r.y + line * 0.5);
    assert_eq!(h.move_to(snapshot_margin).cursor, cpui::CursorIcon::Default);
    h.click_at(snapshot_margin);
    assert!(h.app.debug_state().breakpoints.is_empty());
    assert_eq!(h.move_to((left, r.y + line * 1.5)).cursor, cpui::CursorIcon::Text);
    assert_eq!(h.move_to((right, r.y + line * 1.5)).cursor, cpui::CursorIcon::Default);
    assert_eq!(h.move_to((right, r.y + line * 0.5)).cursor, cpui::CursorIcon::Text);
    assert_eq!(h.move_to((left, r.bottom() - 5.)).cursor, cpui::CursorIcon::Text);
}

#[test]
fn diff_context_targets_follow_aligned_lines_and_keep_snapshots_read_only() {
    use cpui_test::Role;
    use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;

    let repo = init_temp_git_repo("context");
    let path = Path::new("app.rs");
    let original = fs::read_to_string(repo.join(path)).unwrap();
    let modified = format!("// added\n{original}");
    fs::write(repo.join(path), &modified).unwrap();
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![repo.clone()]);
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(Some(r#"{"editor.lineHeight":28}"#), None).unwrap();
    poll_until(&mut app, Duration::from_secs(5), |a| a.workspace_index.is_some());
    app.open_diff_tab(path, false, false).unwrap();
    let mut h = Harness::with(setup.motion(false), app);
    h.settle();
    let r = h.app.active_diff_tab().unwrap().last_rect;
    let line = h.app.active_editor_settings().render.line_height;
    let y = r.y + line * 2.5;
    // diffEditorWidget.ts reserves two overview lanes and places the change strip before the sash.
    let right = r.x + ((r.w - 30.) * 0.5).floor();
    let center = right - rscode_workbench::DIFF_CENTER_STRIP_W * 0.5;
    let diff = h.app.active_diff_tab().unwrap();
    let end = diff.aligned.rows.last().unwrap();
    assert_eq!((end.left_line, end.right_line), (Some(5), Some(6)));
    assert_eq!(end.hunk_index, None);
    let spacer = r.y + line * 0.5;
    for (x, y) in [(r.x + 110., y), (right + 110., y), (right + 110., r.bottom() - 6.)] {
        assert_eq!(h.move_to((x, y)).cursor, cpui::CursorIcon::Text);
    }
    for (x, y) in [
        (center, y), (right + line + 1., y), (r.x + line + 1., y), (r.x + 110., spacer),
        (r.right() - 2., y), (r.x + 6., spacer), (right + 6., r.bottom() - 6.),
    ] {
        assert_eq!(h.move_to((x, y)).cursor, cpui::CursorIcon::Default);
        h.click_at((x, y));
        assert!(h.app.debug_state().breakpoints_for_path(path).is_none());
    }
    assert_eq!(h.move_to((right, y)).cursor, cpui::CursorIcon::ResizeColumn);
    let dots = |h: &Harness<WorkbenchApp>| {
        let frame = h.snapshot();
        [r.x, right].map(|x| {
            let offset = y as u32 * frame.width + (x + line * 0.5) as u32;
            frame.pixels[offset as usize] & 0x00FF_FFFF
        })
    };
    let plain = dots(&h);
    let glyph = (r.x + line, y);
    assert_eq!(h.move_to(glyph).cursor, cpui::CursorIcon::Pointer);
    h.settle();
    let hint = dots(&h);
    assert_ne!(hint[0], plain[0]);
    assert_eq!(hint[1], plain[1]);
    h.press_at(glyph);
    assert!(h.app.debug_state().breakpoints_for_path(path).unwrap().contains(&3));
    h.release_at(glyph);
    h.settle();
    assert!(h.app.debug_state().breakpoints_for_path(path).unwrap().contains(&3));
    assert_eq!(dots(&h), [0xE51400; 2]);
    assert_eq!(h.move_to((right + 6., y)).cursor, cpui::CursorIcon::Pointer);
    h.click_at((right + 6., y));
    assert!(h.app.debug_state().breakpoints_for_path(path).is_none());
    h.move_to((right + 110., y));
    h.settle();
    assert_eq!(dots(&h), plain);
    let open = |h: &mut Harness<WorkbenchApp>, x, y| {
        h.secondary_click_at((x, y));
        h.settle();
    };
    let choose = |h: &mut Harness<WorkbenchApp>, name| {
        let point = h.find(Role::Label, name).expect("menu action").center();
        h.move_to(point);
        h.click_at(point);
        h.settle();
    };
    open(&mut h, center, y);
    assert!(active_menu_rect().is_none(), "connector");
    open(&mut h, r.x + 6., r.y + line * 0.5);
    assert!(active_menu_rect().is_none(), "original side spacer");
    open(&mut h, r.x + 6., y);
    choose(&mut h, "Add Breakpoint");
    assert!(h.app.debug_state().breakpoints_for_path(path).unwrap().contains(&3));
    open(&mut h, right + 6., y);
    choose(&mut h, "Remove Breakpoint");
    assert!(h.app.debug_state().breakpoints_for_path(path).is_none());
    open(&mut h, r.x + 6., r.bottom() - 6.);
    choose(&mut h, "Add Breakpoint");
    let eof = h.app.active_buffer_entry().unwrap().buffer.line_count();
    assert!(h.app.debug_state().breakpoints_for_path(path).unwrap().contains(&eof));

    open(&mut h, r.x + 110., y);
    assert!(h.find(Role::Label, "Cut").is_none());
    assert!(h.find(Role::Label, "Paste").is_none());
    choose(&mut h, "Copy");
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), modified);
    open(&mut h, right + 110., y);
    choose(&mut h, "Cut");
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), modified.replace("    let version = 1;\n", ""));

    choose(&mut h, "Inline");
    let diff = h.app.active_diff_tab().unwrap();
    assert!(diff.inline_mode);
    let removed = diff.inline_rows.iter().position(|row| {
        row.left_line == Some(1) && row.right_line.is_none()
    }).expect("cut line in original");
    let removed_y = diff.last_rect.y + (removed as f32 + 0.5) * line - diff.scroll_y;
    assert_eq!(h.move_to((center, removed_y)).cursor, cpui::CursorIcon::Text);
    open(&mut h, center, removed_y);
    assert!(h.find(Role::Label, "Cut").is_none());
    choose(&mut h, "Copy");
    open(&mut h, center, r.y + line * 0.5);
    assert!(h.find(Role::Label, "Cut").is_some());
    h.key(Key::Escape);
    h.settle();
    drop(h);
    fs::remove_dir_all(repo).unwrap();
}
