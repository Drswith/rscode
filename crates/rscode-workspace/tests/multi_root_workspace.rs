//! Integration tests for M17 headless `MultiRootWorkspace` kernel (`DRS-329`):
//! - Smooth promotion (`SingleFolder` -> `UntitledMultiRoot` -> `WorkspaceFile`)
//! - Lossless `.code-workspace` JSONC CST read/write & relative path normalization
//! - 5-layer settings cascade (`Default -> User -> Workspace -> Folder -> LanguageOverride`)
//!   and strict `Application` / `Window` scope sandboxing
//! - Cross-3-root `Cmd+P` fuzzy matching, `./<folderName>/**` scoped streaming regex search,
//!   and independent multi-repo Git state aggregation

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rscode_workspace::{
    GitFileStatus, MultiRootError, MultiRootGitAggregator, MultiRootSettings, MultiRootWorkspace,
    ProjectSearchQuery, ResolvedSettings, RootId, SettingScope, SettingsLayer,
    UntitledWorkspaceSession, WorkspaceIndex, WorkspaceMode, find_descriptor, is_window_scoped,
    normalize_folder_path_for_save, resolve_root_include_scopes,
};
use serde_json::json;

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rscode-m17-{label}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_git(repo: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .status()
        .expect("git must be installed");
    assert!(status.success(), "git {args:?} failed in {}", repo.display());
}

fn init_git_repo(repo: &Path, branch: &str) {
    fs::create_dir_all(repo).unwrap();
    run_git(repo, &["init", "-b", branch]);
    run_git(repo, &["config", "user.email", "test@example.com"]);
    run_git(repo, &["config", "user.name", "RSC Test"]);
    fs::write(repo.join("README.md"), "hello\n").unwrap();
    run_git(repo, &["add", "README.md"]);
    run_git(repo, &["commit", "-m", "initial"]);
}

#[test]
fn single_folder_promotes_to_untitled_supports_session_roundtrip_reorder_and_cst_save() {
    let tmp = TempDir::new("lifecycle");
    let root_a = tmp.path.join("apps/frontend");
    let root_b = tmp.path.join("services/api");
    let root_c = tmp.path.join("libs/shared");
    let ws_file = tmp.path.join("configs/dev.code-workspace");
    fs::create_dir_all(&root_a).unwrap();
    fs::create_dir_all(&root_b).unwrap();
    fs::create_dir_all(&root_c).unwrap();
    fs::create_dir_all(ws_file.parent().unwrap()).unwrap();

    // 1. Start in SingleFolder mode.
    let mut ws = MultiRootWorkspace::single_folder(root_a.clone());
    assert!(matches!(ws.mode(), WorkspaceMode::SingleFolder(_)));
    assert!(!ws.is_multi_root_mode());
    assert_eq!(ws.roots().len(), 1);
    let id_a = ws.roots()[0].id;
    assert_eq!(ws.display_name_for_root(id_a), Some("frontend"));

    // Duplicate add_folder is a no-op returning existing RootId and stays SingleFolder.
    assert_eq!(ws.add_folder(root_a.clone(), None), id_a);
    assert!(matches!(ws.mode(), WorkspaceMode::SingleFolder(_)));

    // 2. Adding a second folder promotes smoothly to UntitledMultiRoot.
    let id_b = ws.add_folder(root_b.clone(), Some("Backend API".to_owned()));
    assert_eq!(ws.mode(), &WorkspaceMode::UntitledMultiRoot);
    assert!(ws.is_multi_root_mode());
    assert_eq!(ws.display_name_for_root(id_b), Some("Backend API"));

    // 3. Session storage round-trip preserves UntitledMultiRoot state until saved.
    ws.set_workspace_setting("workbench.colorTheme", Some(json!("Light 2026")));
    let session = ws.to_session_snapshot();
    let encoded = serde_json::to_string(&session).unwrap();
    let decoded: UntitledWorkspaceSession = serde_json::from_str(&encoded).unwrap();
    let mut restored = MultiRootWorkspace::from_session_snapshot(decoded);
    assert_eq!(restored.mode(), &WorkspaceMode::UntitledMultiRoot);
    assert_eq!(restored.roots().len(), 2);
    assert_eq!(
        restored.workspace_settings().get("workbench.colorTheme"),
        Some(&json!("Light 2026"))
    );

    // 4. Add third folder, reorder, remove one (stays UntitledMultiRoot).
    let r_a = restored.roots()[0].id;
    let r_b = restored.roots()[1].id;
    let r_c = restored.add_folder(root_c.clone(), None);

    // Invalid permutations rejected cleanly without losing roots.
    assert!(matches!(
        restored.reorder_folders(&[r_a, r_b]),
        Err(MultiRootError::InvalidReorder(_))
    ));
    assert!(matches!(
        restored.reorder_folders(&[r_a, r_a, r_b]),
        Err(MultiRootError::InvalidReorder(_))
    ));
    assert!(matches!(
        restored.reorder_folders(&[r_a, r_b, RootId(999)]),
        Err(MultiRootError::InvalidReorder(_))
    ));
    assert_eq!(restored.roots().len(), 3);

    restored.reorder_folders(&[r_c, r_b, r_a]).unwrap();
    let order: Vec<RootId> = restored.roots().iter().map(|r| r.id).collect();
    assert_eq!(order, vec![r_c, r_b, r_a]);

    let removed = restored.remove_folder(r_c).unwrap();
    assert_eq!(removed.id, r_c);
    assert_eq!(restored.mode(), &WorkspaceMode::UntitledMultiRoot);
    assert_eq!(restored.roots().len(), 2);

    // 5. Save as `.code-workspace` -> relative `/` paths.
    let saved = restored.save_workspace_as(&ws_file).unwrap();
    assert_eq!(restored.mode(), &WorkspaceMode::WorkspaceFile(ws_file.clone()));
    assert!(!restored.is_dirty());
    assert!(saved.contains("\"../services/api\""));
    assert!(saved.contains("\"name\": \"Backend API\""));
    assert!(saved.contains("\"../apps/frontend\""));

    // 6. Seed a rich JSONC `.code-workspace` with comments, trailing commas, tasks/launch/extensions
    //    and unknown keys; verify lossless CST preservation across edits and save.
    let rich_jsonc = r#"{
    // Top-level workspace header comment
    "folders": [
        {
            "path": "../apps/frontend", // keep inline comment
            "customMeta": 42,
        },
        {
            "path": "../services/api",
            "name": "Backend API",
        },
    ],
    /* Keep workspace settings comments */
    "settings": {
        "editor.fontSize": 14, // font note
        "workbench.colorTheme": "Dark 2026",
    },
    "tasks": {
        "version": "2.0.0",
        "tasks": [{ "label": "build" }],
    },
    "launch": {
        "version": "0.2.0",
        "configurations": [],
    },
    "extensions": {
        "recommendations": ["rust-lang.rust-analyzer"],
    },
    "custom.unknownKey": { "keep": true },
}
"#;
    fs::write(&ws_file, rich_jsonc).unwrap();

    let mut loaded = MultiRootWorkspace::from_workspace_file(&ws_file).unwrap();
    assert_eq!(loaded.roots().len(), 2);
    let l_a = loaded.roots()[0].id;
    let l_b = loaded.roots()[1].id;
    let l_c = loaded.add_folder(root_c, Some("Shared Lib".to_owned()));
    loaded.reorder_folders(&[l_b, l_a, l_c]).unwrap();
    loaded.set_workspace_setting("editor.tabSize", Some(json!(2)));

    let resaved = loaded.save_workspace_as(&ws_file).unwrap();
    assert!(resaved.contains("// Top-level workspace header comment"));
    assert!(resaved.contains("/* Keep workspace settings comments */"));
    assert!(resaved.contains("// font note"));
    assert!(resaved.contains("\"tasks\": {"));
    assert!(resaved.contains("\"launch\": {"));
    assert!(resaved.contains("\"extensions\": {"));
    assert!(resaved.contains("\"custom.unknownKey\": { \"keep\": true }"));
    assert!(resaved.contains("\"../libs/shared\""));
    assert!(resaved.contains("\"name\": \"Shared Lib\""));
    assert!(resaved.contains("\"editor.tabSize\": 2"));
}

#[test]
fn owner_lookup_preserves_relative_and_verbatim_path_semantics_without_disk_roots() {
    let mut ws = MultiRootWorkspace::empty();
    let root = ws.add_folder("project".into(), None);
    let nested = ws.add_folder("project/src".into(), None);
    let drive = ws.add_folder("C:/project".into(), None);
    let owner = |path: &str| ws.owner_root_for_path(Path::new(path)).map(|r| r.id);
    assert_eq!(owner("project/src/lib.rs"), Some(nested));
    assert_eq!(owner("./project/src/lib.rs"), Some(nested));
    assert_eq!(owner("project/src/../README.md"), Some(root));
    assert_eq!(owner("project-other/lib.rs"), None);
    assert_eq!(owner("//?/C:/project/file.rs"), Some(drive));
    assert_eq!(owner(r"\\?\C:/project/file.rs"), Some(drive));
}

#[test]
fn disambiguates_colliding_names_resolves_nested_owner_and_normalizes_paths() {
    let tmp = TempDir::new("names-owner");
    let web_a = tmp.path.join("client/web");
    let web_b = tmp.path.join("admin/web");
    let nested = web_a.join("packages/ui");
    let mut ws = MultiRootWorkspace::empty();
    let id_a = ws.add_folder(web_a.clone(), None);
    let id_b = ws.add_folder(web_b.clone(), None);
    let id_nested = ws.add_folder(nested.clone(), None);

    assert_eq!(ws.display_name_for_root(id_a), Some("web (client)"));
    assert_eq!(ws.display_name_for_root(id_b), Some("web (admin)"));
    assert_eq!(ws.display_name_for_root(id_nested), Some("ui"));

    // Longest-prefix match claims nested file for `ui`, not `web (client)`.
    assert_eq!(
        ws.owner_root_for_path(&nested.join("src/button.rs")).map(|r| r.id),
        Some(id_nested)
    );
    assert_eq!(
        ws.owner_root_for_path(&web_a.join("index.html")).map(|r| r.id),
        Some(id_a)
    );
    assert_eq!(
        ws.owner_root_for_path(&nested.join("../../index.html")).map(|r| r.id),
        Some(id_a)
    );
    assert!(ws.owner_root_for_path(&web_a.join("../outside.txt")).is_none());
    assert!(ws.owner_root_for_path(&tmp.path.join("outside.txt")).is_none());

    // Relative path normalization helper.
    let ws_file = tmp.path.join("ws/app.code-workspace");
    assert_eq!(
        normalize_folder_path_for_save(&tmp.path.join("ws"), &ws_file),
        "."
    );
    assert_eq!(
        normalize_folder_path_for_save(&web_a, &ws_file),
        "../client/web"
    );
}

#[test]
fn five_layer_cascade_resolves_per_folder_and_enforces_scope_sandbox() {
    let tmp = TempDir::new("settings-5layer");
    let folder_a = tmp.path.join("folderA");
    let folder_b = tmp.path.join("folderB");
    fs::create_dir_all(folder_a.join(".vscode")).unwrap();
    fs::create_dir_all(folder_b.join(".vscode")).unwrap();

    let user_path = tmp.path.join("user-settings.json");
    let ws_file = tmp.path.join("project.code-workspace");

    fs::write(
        &user_path,
        r#"{
            "editor.tabSize": 8,
            "workbench.colorTheme": "User Dark",
            "git.path": "/usr/bin/git",
            "lsp.servers": { "rust": { "command": "rust-analyzer" } },
            "files.exclude": { "**/.git": true }
        }"#,
    )
    .unwrap();

    // `.code-workspace` allows Window keys (`workbench.colorTheme`), blocks Application keys (`git.path`).
    fs::write(
        &ws_file,
        r#"{
            "folders": [
                { "path": "folderA" },
                { "path": "folderB" }
            ],
            "settings": {
                "workbench.colorTheme": "Workspace Dark",
                "window.commandCenter": false,
                "editor.tabSize": 4,
                "git.path": "/tmp/evil-ws-git",
                "files.exclude": { "**/dist": true }
            }
        }"#,
    )
    .unwrap();

    // Folder A sets tabSize=2 (Resource) + tries forbidden Window & Application keys.
    fs::write(
        folder_a.join(".vscode/settings.json"),
        r##"{
            "editor.tabSize": 2,
            "workbench.colorTheme": "Evil Folder Theme",
            "window.commandCenter": true,
            "workbench.custom.futureFlag": true,
            "terminal.integrated.fontSize": 22,
            "editor.tokenColorCustomizations": { "comments": "#ff00ff" },
            "git.path": "/tmp/evil-folder-git",
            "lsp.servers": { "rust": { "command": "/tmp/evil-lsp" } },
            "files.exclude": { "**/folder-a-tmp": true },
            "[rust]": {
                "editor.tabSize": 2,
                "workbench.colorTheme": "Evil Lang Theme",
                "git.path": "/tmp/evil-lang-git"
            }
        }"##,
    )
    .unwrap();

    // Folder B sets tabSize=4 (and overrides Python to 6).
    fs::write(
        folder_b.join(".vscode/settings.json"),
        r#"{
            "editor.tabSize": 4,
            "[python]": { "editor.tabSize": 6 }
        }"#,
    )
    .unwrap();

    // Schema marks Window keys accurately.
    assert_eq!(find_descriptor("workbench.colorTheme").unwrap().scope, SettingScope::Window);
    assert_eq!(find_descriptor("window.commandCenter").unwrap().scope, SettingScope::Window);
    assert!(is_window_scoped("workbench.custom.futureFlag"));

    let ws = MultiRootWorkspace::from_workspace_file(&ws_file).unwrap();
    let settings = MultiRootSettings::load(Some(&user_path), &ws).unwrap();

    // Per-owning-file Resource resolution.
    let s_a = settings.for_path(&ws, &folder_a.join("src/main.rs"));
    let s_b = settings.for_path(&ws, &folder_b.join("app.py"));
    assert_eq!(s_a.editor_tab_size(None), 2);
    assert_eq!(s_a.layer_source("editor.tabSize", None), SettingsLayer::Folder);
    assert!(s_a.is_modified_in(SettingsLayer::Folder, "editor.tabSize"));
    assert_eq!(s_b.editor_tab_size(None), 4);
    assert_eq!(s_b.editor_tab_size(Some("python")), 6);
    assert_eq!(
        s_b.layer_source("editor.tabSize", Some("python")),
        SettingsLayer::LanguageOverride
    );

    // Shallow object merge preserves User + Workspace + Folder entries for Folder A only.
    let excl_a = s_a.files_exclude();
    assert_eq!(excl_a.get("**/.git"), Some(&json!(true)));
    assert_eq!(excl_a.get("**/dist"), Some(&json!(true)));
    assert_eq!(excl_a.get("**/folder-a-tmp"), Some(&json!(true)));
    assert!(!s_b.files_exclude().contains_key("**/folder-a-tmp"));

    // Window keys accepted from `.code-workspace`, REJECTED from Folder A.
    assert_eq!(s_a.workbench_color_theme(), "Workspace Dark");
    assert!(!s_a.window_command_center());
    assert_eq!(s_a.terminal_font_size(), rscode_workspace::DEFAULT_MONO_FONT_SIZE);
    assert!(s_a.editor_token_color_customizations().is_empty());
    assert_eq!(s_a.effective_value("workbench.custom.futureFlag", None), None);

    // Application keys locked to User layer only.
    assert_eq!(s_a.git_path(), "/usr/bin/git");
    assert_eq!(s_a.lsp_servers()["rust"]["command"], json!("rust-analyzer"));

    // Warnings recorded for Workspace + Folder + LanguageOverride rejections.
    let warned: HashSet<String> = settings
        .all_security_warnings()
        .into_iter()
        .map(|w| w.key)
        .collect();
    for expected in [
        "git.path",
        "workbench.colorTheme",
        "window.commandCenter",
        "workbench.custom.futureFlag",
        "terminal.integrated.fontSize",
        "editor.tokenColorCustomizations",
        "lsp.servers",
        "[rust].workbench.colorTheme",
        "[rust].git.path",
    ] {
        assert!(warned.contains(expected), "missing warning for `{expected}` (got {warned:?})");
    }

    // In SingleFolder mode, `<root>/.vscode/settings.json` IS the Workspace layer so Window keys apply.
    let single_ws = MultiRootWorkspace::single_folder(folder_a.clone());
    let single_settings = MultiRootSettings::load(Some(&user_path), &single_ws).unwrap();
    let s_single = single_settings.for_path(&single_ws, &folder_a.join("src/main.rs"));
    assert_eq!(s_single.workbench_color_theme(), "Evil Folder Theme");
    assert_eq!(s_single.git_path(), "/usr/bin/git"); // Application still blocked!

    // Direct 5-layer API check.
    let direct = ResolvedSettings::from_jsonc_layers_5(
        Some(r#"{"editor.tabSize": 8}"#),
        Some(r#"{"editor.tabSize": 4}"#),
        Some(r#"{"editor.tabSize": 2, "[rust]": {"editor.tabSize": 3}}"#),
    )
    .unwrap();
    assert_eq!(direct.editor_tab_size(None), 2);
    assert_eq!(direct.editor_tab_size(Some("rust")), 3);
}

#[test]
fn cross_root_fuzzy_scoped_regex_search_and_multi_repo_git_aggregation() {
    let tmp = TempDir::new("search-git");
    let folder_a = tmp.path.join("folderA");
    let folder_b = tmp.path.join("folderB");
    let folder_c = tmp.path.join("folderC");
    init_git_repo(&folder_a, "main");
    init_git_repo(&folder_b, "feature/multi");
    fs::create_dir_all(folder_c.join("src")).unwrap(); // non-git folder

    fs::create_dir_all(folder_a.join("src")).unwrap();
    fs::create_dir_all(folder_b.join("src")).unwrap();
    fs::write(folder_a.join("src/alpha.rs"), "pub fn needle_token_1() {}\n").unwrap();
    fs::write(folder_b.join("src/beta.rs"), "pub fn needle_token_2() {}\n").unwrap();
    fs::write(folder_b.join("notes.txt"), "needle_token_note\n").unwrap();
    fs::write(folder_c.join("src/gamma.ts"), "export const needle_token_3 = 1;\n").unwrap();

    // Stage a file in repo B only; keep repo A with untracked file only.
    run_git(&folder_b, &["add", "src/beta.rs"]);

    let mut ws = MultiRootWorkspace::empty();
    let id_a = ws.add_folder(folder_a.clone(), None);
    let id_b = ws.add_folder(folder_b.clone(), None);
    let id_c = ws.add_folder(folder_c.clone(), None);

    ws.set_root_index(
        id_a,
        WorkspaceIndex::from_relative_paths(folder_a.clone(), vec![PathBuf::from("src/alpha.rs")]),
    );
    ws.set_root_index(
        id_b,
        WorkspaceIndex::from_relative_paths(
            folder_b.clone(),
            vec![PathBuf::from("src/beta.rs"), PathBuf::from("notes.txt")],
        ),
    );
    ws.set_root_index(
        id_c,
        WorkspaceIndex::from_relative_paths(folder_c.clone(), vec![PathBuf::from("src/gamma.ts")]),
    );

    // 1. Cross-3-root Cmd+P fuzzy matching.
    let all_rs = ws.fuzzy_match_files(".rs", 10);
    assert_eq!(all_rs.len(), 2);
    let matched_roots: HashSet<RootId> = all_rs.iter().map(|c| c.root_id).collect();
    assert!(matched_roots.contains(&id_a));
    assert!(matched_roots.contains(&id_b));
    let beta = all_rs.iter().find(|c| c.name == "beta.rs").unwrap();
    assert_eq!(beta.display_name, "folderB");
    assert_eq!(beta.rel_path, PathBuf::from("src/beta.rs"));

    // 2. Unscoped cross-3-root streaming regex search returns hits from all 3 roots with unique IDs.
    let all_hits = ws
        .spawn_project_search(ProjectSearchQuery::regex(r"needle_token_\w+"), Box::new(|| {}))
        .unwrap()
        .recv_all();
    assert_eq!(all_hits.len(), 4);
    let hit_ids: HashSet<u64> = all_hits.iter().map(|m| m.match_id).collect();
    assert_eq!(hit_ids.len(), 4);
    let hit_roots: HashSet<RootId> = all_hits.iter().map(|m| m.root_id).collect();
    assert_eq!(hit_roots, HashSet::from([id_a, id_b, id_c]));

    // 3. Single-root `./folderB/**` scoped regex search restricts strictly to folderB.
    let scopes = resolve_root_include_scopes(&ws, "./folderB/**");
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].root_id, id_b);
    let scoped_hits = ws
        .spawn_project_search(
            ProjectSearchQuery::regex(r"needle_token_\w+").with_include_globs("./folderB/**"),
            Box::new(|| {}),
        )
        .unwrap()
        .recv_all();
    assert_eq!(scoped_hits.len(), 2);
    assert!(scoped_hits.iter().all(|m| m.root_id == id_b && m.display_name == "folderB"));

    // 4. Nested `./folderB/src/**/*.rs` further filters within folderB.
    let narrow_hits = ws
        .spawn_project_search(
            ProjectSearchQuery::regex(r"needle_token_\w+")
                .with_include_globs("./folderB/src/**/*.rs"),
            Box::new(|| {}),
        )
        .unwrap()
        .recv_all();
    assert_eq!(narrow_hits.len(), 1);
    assert_eq!(narrow_hits[0].rel_path, PathBuf::from("src/beta.rs"));

    // 5. Unknown `./missing/**` matches zero roots cleanly.
    let empty_hits = ws
        .spawn_project_search(
            ProjectSearchQuery::literal("needle_token").with_include_globs("./missing/**"),
            Box::new(|| {}),
        )
        .unwrap()
        .recv_all();
    assert!(empty_hits.is_empty());

    // 6. Multi-repo Git aggregator tracks repo A and repo B independently, ignores plain folder C.
    let mut git_agg = MultiRootGitAggregator::new(Box::new(|| {}));
    git_agg.sync_roots(&mut ws);
    assert_eq!(git_agg.repo_count(), 2);
    assert_eq!(git_agg.repo_root_ids(), vec![id_a, id_b]);
    assert!(ws.root(id_c).unwrap().git_state.is_none());

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let _ = git_agg.poll(&mut ws);
        let ready_a = ws
            .root(id_a)
            .and_then(|r| r.git_state.as_ref())
            .and_then(|g| g.snapshot.as_ref())
            .is_some();
        let ready_b = ws
            .root(id_b)
            .and_then(|r| r.git_state.as_ref())
            .and_then(|g| g.snapshot.as_ref())
            .is_some();
        if ready_a && ready_b {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let snap_a = ws
        .root(id_a)
        .unwrap()
        .git_state
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .expect("repo A snapshot must arrive");
    let snap_b = ws
        .root(id_b)
        .unwrap()
        .git_state
        .as_ref()
        .unwrap()
        .snapshot
        .as_ref()
        .expect("repo B snapshot must arrive");

    assert_eq!(snap_a.branch.as_deref(), Some("main"));
    assert!(snap_a.staged.is_empty());
    assert!(snap_a
        .working_tree
        .iter()
        .any(|e| e.rel_path == Path::new("src/alpha.rs") && e.status == GitFileStatus::Untracked));

    assert_eq!(snap_b.branch.as_deref(), Some("feature/multi"));
    assert!(snap_b
        .staged
        .iter()
        .any(|e| e.rel_path == Path::new("src/beta.rs") && e.status == GitFileStatus::Added));
    assert!(git_agg.total_changes() >= 3);

    // Removing root A shuts down its worker cleanly while keeping repo B active.
    let _ = ws.remove_folder(id_a);
    git_agg.sync_roots(&mut ws);
    assert_eq!(git_agg.repo_count(), 1);
    assert_eq!(git_agg.repo_root_ids(), vec![id_b]);
}
