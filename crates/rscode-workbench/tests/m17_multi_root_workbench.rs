//! M17 / DRS-330 integration tests:
//! 1. Single-folder -> `Add Folder to Workspace` promotes to `UNTITLED WORKSPACE` 2-root tree,
//!    disambiguates tab titles across colliding basenames (`lib.rs — alpha` / `lib.rs — beta`),
//!    and activates multi-repo `SOURCE CONTROL PROVIDERS` SCM across two Git repos.
//! 2. `Settings Editor` shows `Folder` scope tab in multi-root mode and disables non-`Resource`
//!    (`Window` / `Application`) settings in Folder scope.
//! 3. Dynamically adding a 2nd root emits LSP 3.17 `workspace/didChangeWorkspaceFolders` over a
//!    mock `stdio` language server with **zero process restart** (same PID).
//! 4. `Save Workspace As` writes `.code-workspace`, reopening loads both roots cleanly, and
//!    untitled workspace close prompt blocks close until confirmed.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cpui_test::{Harness, Setup};
use rscode_core::{BufferId, TextBuffer};
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::settings_editor::SettingsScopeTab;
use rscode_workbench::{ActivityView, ScmAction, WorkbenchApp};
use rscode_workspace::{SettingScope, WorkspaceMode};

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rscode-m17-ui-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn init_git_repo(dir: &Path, branch: &str) {
    fs::create_dir_all(dir).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git must be installed");
        assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    };
    run(&["init", "-b", branch]);
    run(&["config", "user.email", "m17@example.com"]);
    run(&["config", "user.name", "M17 Test"]);
    fs::write(dir.join("README.md"), "hello\n").unwrap();
    run(&["add", "README.md"]);
    run(&["commit", "-m", "init"]);
}

fn wait_for_text(path: &Path, needle: &str, timeout: Duration) -> String {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && text.contains(needle)
        {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {needle:?} in {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn m17_promote_disambiguate_tabs_and_multi_repo_scm() {
    let base = make_temp_dir("promote-scm");
    let alpha = base.join("alpha");
    let beta = base.join("beta");
    init_git_repo(&alpha, "main");
    init_git_repo(&beta, "feat/beta");
    fs::create_dir_all(alpha.join("src")).unwrap();
    fs::create_dir_all(beta.join("src")).unwrap();
    fs::write(alpha.join("src/lib.rs"), "pub fn alpha() {}\n").unwrap();
    fs::write(beta.join("src/lib.rs"), "pub fn beta() {}\n").unwrap();

    // Start single-folder.
    let mut app = WorkbenchApp::new_desktop(vec![alpha.clone()], None);
    assert!(!app.is_multi_root_mode());
    assert_eq!(app.explorer_workspace_header(), "alpha");

    // Promote to UNTITLED WORKSPACE by adding a 2nd root.
    let r_beta = app.add_root_folder(beta.clone(), None);
    let r_alpha = app.multi_root().roots()[0].id;
    assert_ne!(r_alpha, r_beta);
    assert!(app.is_multi_root_mode());
    assert_eq!(app.explorer_workspace_header(), "UNTITLED WORKSPACE");
    assert_eq!(app.multi_root().roots().len(), 2);

    // Open both roots' `src/lib.rs` -> titles MUST disambiguate with root names.
    assert!(app.open_file_in_root(r_alpha, Path::new("src/lib.rs"), false));
    assert!(app.open_file_in_root(r_beta, Path::new("src/lib.rs"), false));
    let titles: Vec<String> = app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.title.clone())
        .collect();
    assert!(
        titles.iter().any(|t| t == "lib.rs — alpha"),
        "expected 'lib.rs — alpha' in {titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "lib.rs — beta"),
        "expected 'lib.rs — beta' in {titles:?}"
    );

    // Quick Open lists both roots with `folder_name • rel/path`.
    app.open_quick_input(rscode_workbench::QuickInputMode::Files, "lib.rs".to_owned());
    let items = app.quick_input_items();
    assert!(
        items.iter().any(|i| i.detail.contains("alpha •")),
        "expected alpha • badge in {items:?}"
    );
    assert!(
        items.iter().any(|i| i.detail.contains("beta •")),
        "expected beta • badge in {items:?}"
    );
    app.close_quick_input(true);

    // Multi-repo SCM activates `SOURCE CONTROL PROVIDERS` and refreshes both repos.
    app.activity_view = ActivityView::SourceControl;
    assert!(app.scm_view().is_multi_repo());
    assert_eq!(app.scm_view().repo_entries.len(), 2);
    app.apply_scm_action(ScmAction::RefreshRepo(r_alpha));
    app.apply_scm_action(ScmAction::RefreshRepo(r_beta));

    // Render one headless frame to confirm Explorer + multi-repo SCM paint cleanly.
    let mut harness = Harness::with(Setup::new().size(1280.0, 800.0), app);
    harness.frame();
    assert!(harness.app.should_prompt_untitled_workspace_close());
    assert!(!cpui::App::close_requested(&mut harness.app, cpui::Window::MAIN));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn m17_settings_editor_folder_scope_blocks_non_resource_settings() {
    let base = make_temp_dir("settings-folder");
    let alpha = base.join("alpha");
    let beta = base.join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();

    let mut app = WorkbenchApp::new_desktop(vec![alpha.clone()], None);
    assert!(!app.settings_editor.multi_root_mode);

    app.add_root_folder(beta.clone(), None);
    assert!(app.settings_editor.multi_root_mode);
    assert_eq!(app.settings_editor.folder_choices.len(), 2);

    // Switch to Folder scope and verify Window/Application rows are greyed out while Resource is editable.
    app.settings_editor.scope_tab = SettingsScopeTab::Folder;
    app.settings_editor.mark_dirty();
    app.sync_settings_editor_for_test();

    let win_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.scope == SettingScope::Window)
        .expect("expected at least one Window-scoped setting");
    assert!(win_row.blocked_folder_scope);
    assert!(!win_row.is_interactive());

    let app_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.scope == SettingScope::Application)
        .expect("expected at least one Application-scoped setting");
    assert!(app_row.blocked_folder_scope);
    assert!(!app_row.is_interactive());

    let res_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .expect("expected editor.tabSize row");
    assert!(!res_row.blocked_folder_scope);
    assert!(res_row.is_interactive());

    // Attempting to mutate a Window-scoped setting in Folder scope is rejected cleanly.
    assert!(
        app.mutate_setting_in_scope(
            SettingsScopeTab::Folder,
            None,
            "window.commandCenter",
            Some(serde_json::json!(false))
        )
        .is_err()
    );

    // Mutating a Resource-scoped setting in Folder scope updates folder_raw AND 5-layer cascade.
    app.mutate_setting_in_scope(
        SettingsScopeTab::Folder,
        None,
        "editor.tabSize",
        Some(serde_json::json!(2)),
    )
    .expect("Resource setting must persist in Folder scope");
    app.sync_settings_editor_for_test();
    assert_eq!(app.settings_editor.folder_raw.get("editor.tabSize"), Some(&serde_json::json!(2)));
    assert_eq!(app.resolved_settings().editor_tab_size(None), 2);
    let updated_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .unwrap();
    assert!(updated_row.modified_in_active_scope);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn m17_add_remove_root_emits_did_change_workspace_folders_without_restart() {
    let base = make_temp_dir("lsp-hot-folders");
    let root_a = base.join("rootA");
    let root_b = base.join("rootB");
    fs::create_dir_all(&root_a).unwrap();
    fs::create_dir_all(&root_b).unwrap();
    let main_rs = root_a.join("main.rs");
    fs::write(&main_rs, "fn main() {}\n").unwrap();

    let log_file = base.join("lsp.log");
    let pid_file = base.join("lsp.pid");
    let script_path = base.join("mock_lsp.py");
    let script = r#"import json, os, sys
pid_path = sys.argv[1]
log_path = sys.argv[2]
with open(pid_path, "a", encoding="utf-8") as f:
    f.write(f"{os.getpid()}\n")

def read_msg():
    content_length = None
    while True:
        line = sys.stdin.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            break
        if line.lower().startswith("content-length:"):
            content_length = int(line.split(":", 1)[1].strip())
    if content_length is None:
        return None
    body = sys.stdin.read(content_length)
    return json.loads(body)

def send_msg(obj):
    data = json.dumps(obj).encode("utf-8")
    sys.stdout.write(f"Content-Length: {len(data)}\r\n\r\n")
    sys.stdout.write(data.decode("utf-8"))
    sys.stdout.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(msg) + "\n")
    method = msg.get("method")
    if method == "initialize":
        send_msg({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {
                "capabilities": {
                    "workspace": {
                        "workspaceFolders": {
                            "supported": True,
                            "changeNotifications": True
                        }
                    }
                }
            }
        })
    elif method == "shutdown":
        send_msg({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif method == "exit":
        break
"#;
    fs::write(&script_path, script).unwrap();

    let py = if cfg!(windows) { "python" } else { "python3" };
    let spec = LanguageServerSpec::new(
        LanguageId::Rust,
        py,
        vec![
            script_path.to_string_lossy().into_owned(),
            pid_file.to_string_lossy().into_owned(),
            log_file.to_string_lossy().into_owned(),
        ],
    );
    let sup = LspSupervisor::with_specs(root_a.clone(), vec![spec], Box::new(|| {}));
    let buf = TextBuffer::from_bytes_auto_detect(BufferId(1), Some(main_rs), b"fn main() {}\n");
    sup.notify_did_open(&buf, LanguageId::Rust);

    let init_log = wait_for_text(&log_file, "\"workspaceFolders\"", Duration::from_secs(5));
    assert!(init_log.contains("rootA"), "expected initial rootA in {init_log}");
    let pids_before: Vec<String> = fs::read_to_string(&pid_file)
        .unwrap()
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    assert_eq!(pids_before.len(), 1);

    let mut app = WorkbenchApp::new_desktop(vec![root_a.clone()], None);
    app.attach_lsp_supervisor(sup);
    let id_b = app.add_root_folder(root_b.clone(), None);

    let added_log = wait_for_text(
        &log_file,
        "workspace/didChangeWorkspaceFolders",
        Duration::from_secs(5),
    );
    assert!(added_log.contains("rootB"), "expected added rootB in {added_log}");

    app.remove_root_folder(id_b);
    let removed_log = wait_for_text(&log_file, "\"removed\": [{", Duration::from_secs(5));
    assert!(removed_log.contains("rootB"), "expected removed rootB in {removed_log}");

    // Confirm ZERO language server restart (exact same single PID throughout).
    let pids_after: Vec<String> = fs::read_to_string(&pid_file)
        .unwrap()
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    assert_eq!(pids_before, pids_after);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn m17_save_workspace_as_and_reopen_plus_cli_add() {
    let base = make_temp_dir("save-reopen");
    let alpha = base.join("alpha");
    let beta = base.join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();

    let mut app = WorkbenchApp::new_desktop(vec![alpha.clone()], None);
    app.open_cli_targets(
        &[OsString::from("--add"), OsString::from(&beta)],
        None,
    );
    assert_eq!(app.multi_root().roots().len(), 2);
    assert!(matches!(app.multi_root().mode(), WorkspaceMode::UntitledMultiRoot));

    // Verify UntitledWorkspaceSession roundtrips cleanly via WorkspaceSession snapshot.
    let snap = app.snapshot_session();
    assert!(snap.untitled_workspace.is_some());
    assert_eq!(snap.untitled_workspace.as_ref().unwrap().folders.len(), 2);

    let ws_file = base.join("demo.code-workspace");
    app.save_workspace_as(&ws_file).unwrap();
    assert!(ws_file.is_file());
    assert!(matches!(app.multi_root().mode(), WorkspaceMode::WorkspaceFile(_)));
    assert!(!app.should_prompt_untitled_workspace_close());
    assert_eq!(app.explorer_workspace_header(), "DEMO (WORKSPACE)");

    // Reopen fresh instance from `.code-workspace`.
    let mut reopened = WorkbenchApp::new_desktop(Vec::new(), None);
    reopened.open_workspace_file(&ws_file).unwrap();
    assert_eq!(reopened.multi_root().roots().len(), 2);
    assert_eq!(reopened.multi_root().roots()[0].display_name, "alpha");
    assert_eq!(reopened.multi_root().roots()[1].display_name, "beta");

    // Mutate a Workspace-scoped setting on the saved `.code-workspace` -> must write inside `"settings"`.
    reopened
        .mutate_setting_in_scope(
            SettingsScopeTab::Workspace,
            None,
            "window.commandCenter",
            Some(serde_json::json!(false)),
        )
        .expect("Workspace setting must write into .code-workspace settings object");
    let raw = fs::read_to_string(&ws_file).unwrap();
    let parsed = rscode_workspace::settings::parse_jsonc_object(&raw).unwrap();
    assert!(!parsed.contains_key("window.commandCenter"), "must NOT write at top-level next to folders");
    assert_eq!(parsed["settings"]["window.commandCenter"], serde_json::json!(false));
    assert_eq!(
        reopened.settings_editor.workspace_raw.get("window.commandCenter"),
        Some(&serde_json::json!(false))
    );
    assert!(!reopened.resolved_settings().window_command_center());
    reopened.save_workspace_as(&ws_file).unwrap();
    let resaved =
        rscode_workspace::settings::parse_jsonc_object(&fs::read_to_string(&ws_file).unwrap()).unwrap();
    assert_eq!(resaved["settings"]["window.commandCenter"], serde_json::json!(false));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn remove_root_picker_cancels_and_never_retargets_the_selected_row() {
    use cpui::Key;
    use rscode_workspace::CommandId;

    let base = make_temp_dir("remove-picker");
    for name in ["alpha", "beta"] {
        fs::create_dir(base.join(name)).unwrap();
    }
    let marker = base.join("beta/keep.txt");
    fs::write(&marker, "keep").unwrap();
    let mut app = WorkbenchApp::new_desktop(vec![base.join("alpha")], None);
    let beta = app.add_root_folder(base.join("beta"), Some("@Backend".into()));
    let alpha = app.multi_root().roots()[0].id;
    let mut h = Harness::with(Setup::new().size(1280, 800).motion(false), app);
    h.settle();
    let open = |h: &mut Harness<WorkbenchApp>| {
        h.app.execute_command(CommandId::REMOVE_ROOT_FOLDER);
        h.settle();
        assert!(h.app.quick_input_rect().is_some());
    };
    open(&mut h);
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.quick_input_rect().is_none());
    assert_eq!(h.app.multi_root().roots().len(), 2);

    open(&mut h);
    h.type_text("@back");
    h.settle();
    assert_eq!(h.app.quick_input_items().len(), 1);
    assert_eq!(h.app.quick_input_items()[0].label, "@Backend");
    h.app.reorder_root_folders(&[beta, alpha]).unwrap();
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 1);
    assert_eq!(h.app.multi_root().roots()[0].id, alpha);
    assert_eq!(fs::read_to_string(marker).unwrap(), "keep");

    open(&mut h);
    let workspace = base.join("replace.code-workspace");
    // A different workspace can reuse both the selected ID and its absolute path.
    fs::write(&workspace, r#"{"folders":[{"path":"alpha","name":"same"},{"path":"beta","name":"same"}]}"#).unwrap();
    h.app.open_workspace_file(&workspace).unwrap();
    assert_eq!(h.app.multi_root().roots()[0].id, alpha);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 2);
    assert!(!h.app.quick_input_open);
    open(&mut h);
    let choices = h.app.quick_input_items();
    assert_eq!(choices[0].label, choices[1].label);
    assert_eq!(choices[0].detail, base.join("alpha").to_string_lossy());
    assert_eq!(choices[1].detail, base.join("beta").to_string_lossy());
    drop(h);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn remove_root_requires_a_choice_after_explorer_root_loses_focus() {
    use cpui::Key;
    use cpui_test::Role;
    use rscode_workspace::CommandId;

    let base = make_temp_dir("remove-focus");
    let alpha = base.join("alpha");
    let beta = base.join("beta");
    fs::create_dir(&alpha).unwrap();
    fs::create_dir(&beta).unwrap();
    fs::write(beta.join("editor.txt"), "keep").unwrap();
    let mut app = WorkbenchApp::new_desktop(vec![alpha], None);
    let id = app.add_root_folder(beta, None);
    assert!(app.open_file_in_root(id, Path::new("editor.txt"), false));
    let mut h = Harness::with(Setup::new().size(1280, 800).motion(false), app);
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let root = h.all(Role::Label).into_iter()
        .find(|e| e.name() == Some("alpha") && side.contains(e.center().0, e.center().1))
        .unwrap().center();
    let blank = (root.0, root.1 + 180.0);
    let require_choice = |h: &mut Harness<WorkbenchApp>| {
        h.app.execute_command(CommandId::REMOVE_ROOT_FOLDER);
        h.settle();
        assert_eq!(h.app.multi_root().roots().len(), 2);
        assert!(h.app.quick_input_open);
        h.key(Key::Escape);
        h.settle();
    };
    h.click_at(root);
    h.settle();
    h.click_at(blank);
    h.settle();
    require_choice(&mut h);

    h.click_at(root);
    h.settle();
    let file = h.all(Role::Label).into_iter().find(|e| e.name() == Some("editor.txt")
        && side.contains(e.center().0, e.center().1)).unwrap().center();
    h.click_at(file);
    h.settle();
    require_choice(&mut h);

    h.click_at(root);
    h.settle();
    let editor = h.app.last_layout.editor_content_rect;
    h.click_at((editor.x + 50., editor.y + 50.));
    h.settle();
    require_choice(&mut h);

    h.click_at(root);
    h.settle();
    h.app.execute_command(CommandId::TOGGLE_SIDEBAR);
    h.settle();
    require_choice(&mut h);
    h.app.execute_command(CommandId::TOGGLE_SIDEBAR);
    h.settle();

    h.click_at(root);
    h.settle();
    h.app.execute_command(CommandId::VIEW_SEARCH);
    h.settle();
    require_choice(&mut h);
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    h.settle();

    h.click_at(root);
    h.settle();
    h.secondary_click_at(blank);
    h.settle();
    let menu = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    let remove = h.all(Role::Label).into_iter().find(|e| e.name() == Some("Remove Folder from Workspace")
        && menu.contains(e.center().0, e.center().1)).unwrap().center();
    h.click_at(remove);
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 2);
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();
    h.click_at(root);
    h.settle();
    h.app.execute_command(CommandId::REMOVE_ROOT_FOLDER);
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 1);
    assert_eq!(h.app.multi_root().roots()[0].id, id);
    drop(h);
    fs::remove_dir_all(base).unwrap();
}
