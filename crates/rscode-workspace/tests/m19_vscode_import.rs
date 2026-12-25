//! Headless integration tests for `DRS-338` (`ADR-0007` Decision C):
//! cross-platform discovery, lossless CST settings/keybindings merging, idempotency,
//! AI/telemetry/secret filtering, snippets incremental copy, `open-vsx.org` URL guard,
//! offline clean static extension copy stripping `__metadata`, and `file://` recents.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rscode_workspace::import::{
    DiscoveryPlatform, DiscoveryRoots, ExtensionClassification, ExternalEditorKind,
    ImportSelection, ImportTargets, StaticCopyOutcome, copy_static_extension_clean,
    discover_external_editors_with_roots, discover_source_extensions,
    import_recents_from_storage_json, import_user_snippets, is_excluded_setting_key,
    is_forbidden_secret_filename, merge_keybindings_files, merge_keybindings_jsonc,
    merge_settings_files, merge_settings_jsonc, open_vsx_extension_api_url, parse_local_file_uri,
    read_source_locale, run_local_import, validate_open_vsx_import_url, value_contains_secret,
};
use rscode_workspace::keymap::parse_keybindings_jsonc;
use rscode_workspace::settings::cst::parse_jsonc_object;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempFixture {
    root: PathBuf,
}

impl TempFixture {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "rscode-m19-import-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn discovers_editors_across_macos_linux_and_windows_roots() {
    // macOS fixture: VS Code + Cursor exist; Insiders is empty leftover dir; VSCodium absent.
    let mac_tmp = TempFixture::new("disc-mac");
    let mac_home = mac_tmp.path();
    write_file(
        &mac_home.join("Library/Application Support/Code/User/settings.json"),
        "{}",
    );
    write_file(&mac_home.join(".vscode/argv.json"), r#"{ "locale": "zh-cn" }"#);
    write_file(
        &mac_home.join("Library/Application Support/Cursor/User/keybindings.json"),
        "[]",
    );
    fs::create_dir_all(mac_home.join("Library/Application Support/Code - Insiders/User"))
        .unwrap();

    let mac_roots = DiscoveryRoots::for_testing(mac_home, None, None, DiscoveryPlatform::MacOs);
    let mac_found = discover_external_editors_with_roots(&mac_roots);
    let mac_kinds: Vec<_> = mac_found.iter().map(|s| s.kind).collect();
    assert_eq!(
        mac_kinds,
        vec![ExternalEditorKind::VsCode, ExternalEditorKind::Cursor]
    );
    assert!(mac_found[0].has_settings);
    assert_eq!(read_source_locale(&mac_found[0]).as_deref(), Some("zh-cn"));
    assert!(mac_found[1].has_keybindings);

    // Linux fixture: VSCodium under XDG config root.
    let lin_tmp = TempFixture::new("disc-linux");
    let xdg = lin_tmp.path().join("xdg");
    write_file(&xdg.join("VSCodium/User/settings.json"), "{}");
    let lin_roots =
        DiscoveryRoots::for_testing(lin_tmp.path(), Some(xdg), None, DiscoveryPlatform::Linux);
    let lin_found = discover_external_editors_with_roots(&lin_roots);
    assert_eq!(lin_found.len(), 1);
    assert_eq!(lin_found[0].kind, ExternalEditorKind::VsCodium);

    // Windows fixture: VS Code Insiders under APPDATA.
    let win_tmp = TempFixture::new("disc-win");
    let app_data = win_tmp.path().join("AppData/Roaming");
    write_file(&app_data.join("Code - Insiders/User/settings.json"), "{}");
    let win_roots = DiscoveryRoots::for_testing(
        win_tmp.path(),
        None,
        Some(app_data),
        DiscoveryPlatform::Windows,
    );
    let win_found = discover_external_editors_with_roots(&win_roots);
    assert_eq!(win_found.len(), 1);
    assert_eq!(win_found[0].kind, ExternalEditorKind::VsCodeInsiders);
}

#[test]
fn settings_merge_preserves_comments_filters_ai_and_secrets_and_is_idempotent() {
    let source = r#"{
  // Keep this user font preference comment
  "editor.fontSize": 15,
  "workbench.sideBar.location": "right",
  "workbench.panel.defaultLocation": "left",
  "workbench.statusBar.visible": false,
  "github.copilot.enable": { "*": true },
  "cursor.cpp.disabledLanguages": ["markdown"],
  "telemetry.telemetryLevel": "all",
  "settingsSync.keybindingsPerPlatform": true,
  "security.workspace.trust.enabled": false,
  "extensions.trustedPublishers": ["acme"],
  "myExt.apiKey": "plain-not-for-import",
  "custom.ghToken": "ghp_1234567890secretvalue",
  "settingsImport.offered": true,
  "editor.wordWrap": "on",
}
"#;

    // 1. Empty/missing target preserves source comments verbatim and filters excluded keys.
    let first = merge_settings_jsonc(source, None).unwrap();
    assert!(first.changed);
    assert!(first.merged_jsonc.contains("// Keep this user font preference comment"));
    let parsed_first = parse_jsonc_object(&first.merged_jsonc).unwrap();
    assert_eq!(parsed_first.get("editor.fontSize").and_then(|v| v.as_i64()), Some(15));
    assert_eq!(
        parsed_first.get("workbench.sideBar.location").and_then(|v| v.as_str()),
        Some("right")
    );
    assert_eq!(parsed_first.get("editor.wordWrap").and_then(|v| v.as_str()), Some("on"));
    for forbidden in [
        "github.copilot.enable",
        "cursor.cpp.disabledLanguages",
        "telemetry.telemetryLevel",
        "settingsSync.keybindingsPerPlatform",
        "security.workspace.trust.enabled",
        "extensions.trustedPublishers",
        "myExt.apiKey",
        "custom.ghToken",
        "settingsImport.offered",
    ] {
        assert!(
            !parsed_first.contains_key(forbidden),
            "expected forbidden key `{forbidden}` to be filtered"
        );
    }
    assert!(first.report.skipped >= 9);

    // 2. Re-running import against the merged target is strictly idempotent.
    let second = merge_settings_jsonc(source, Some(&first.merged_jsonc)).unwrap();
    assert!(!second.changed);
    assert_eq!(second.report.imported, 0);
    assert_eq!(second.merged_jsonc, first.merged_jsonc);

    // 3. Merging into an existing commented target preserves target comments & values.
    let existing = "{\n  // Target comment must survive\n  \"editor.fontSize\": 18,\n}\n";
    let merged_existing = merge_settings_jsonc(source, Some(existing)).unwrap();
    assert!(merged_existing.merged_jsonc.contains("// Target comment must survive"));
    let parsed_existing = parse_jsonc_object(&merged_existing.merged_jsonc).unwrap();
    assert_eq!(
        parsed_existing.get("editor.fontSize").and_then(|v| v.as_i64()),
        Some(18),
        "existing user setting must not be overwritten"
    );
    assert_eq!(
        parsed_existing.get("editor.wordWrap").and_then(|v| v.as_str()),
        Some("on")
    );

    // Unit checks on secret detection helpers.
    assert!(is_excluded_setting_key("http.proxyAuthorization"));
    assert!(is_excluded_setting_key("foo.accessToken"));
    assert!(value_contains_secret(&serde_json::json!("sk-proj-secret")));
    assert!(value_contains_secret(&serde_json::json!({ "nested": { "password": "abc" } })));
    assert!(is_forbidden_secret_filename("state.vscdb"));
    assert!(is_forbidden_secret_filename("Cookies"));
    assert!(is_forbidden_secret_filename("trustedPublishers.json"));
}

#[test]
fn keybindings_merge_preserves_comments_unbindings_and_adds_zero_duplicates_on_rerun() {
    let source = r#"[
  // Custom sidebar unbinding + rebind
  {
    "key": "cmd+b",
    "command": "-workbench.action.toggleSidebarVisibility"
  },
  {
    "key": "cmd+shift+b",
    "command": "workbench.action.toggleSidebarVisibility",
    "when": "editorTextFocus"
  },
  {
    "key": "cmd+i",
    "command": "github.copilot.interactiveEditor.explain"
  },
  {
    "key": "cmd+shift+b",
    "command": "workbench.action.toggleSidebarVisibility",
    "when": "editorTextFocus"
  }
]
"#;

    let first = merge_keybindings_jsonc(source, None).unwrap();
    assert!(first.changed);
    assert!(first.merged_jsonc.contains("// Custom sidebar unbinding + rebind"));
    let entries = parse_keybindings_jsonc(&first.merged_jsonc).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].command, "-workbench.action.toggleSidebarVisibility");
    assert_eq!(entries[1].command, "workbench.action.toggleSidebarVisibility");

    // Repeating import adds ZERO duplicates.
    let second = merge_keybindings_jsonc(source, Some(&first.merged_jsonc)).unwrap();
    assert!(!second.changed);
    assert_eq!(second.report.imported, 0);
    assert_eq!(
        parse_keybindings_jsonc(&second.merged_jsonc).unwrap().len(),
        2
    );

    // File-level merge idempotency check.
    let tmp = TempFixture::new("kb-files");
    let src_p = tmp.path().join("src_kb.json");
    let dst_p = tmp.path().join("dst_kb.json");
    write_file(&src_p, source);
    let r1 = merge_keybindings_files(&src_p, &dst_p).unwrap();
    assert_eq!(r1.report.imported, 2);
    let r2 = merge_keybindings_files(&src_p, &dst_p).unwrap();
    assert_eq!(r2.report.imported, 0);
    assert!(!r2.changed);
}

#[test]
fn snippets_copy_is_incremental_and_never_overwrites_local_modifications() {
    let tmp = TempFixture::new("snippets");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    write_file(&src_dir.join("rust.json"), r#"{ "fn": { "prefix": "fn" } }"#);
    write_file(
        &src_dir.join("global.code-snippets"),
        r#"{ "todo": { "prefix": "todo" } }"#,
    );
    write_file(&src_dir.join("notes.txt"), "ignore me");
    write_file(&dst_dir.join("rust.json"), r#"{ "local": { "prefix": "loc" } }"#);

    let report = import_user_snippets(&src_dir, &dst_dir).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, 2); // rust.json preserved + notes.txt skipped
    assert_eq!(
        fs::read_to_string(dst_dir.join("rust.json")).unwrap(),
        r#"{ "local": { "prefix": "loc" } }"#
    );
    assert!(dst_dir.join("global.code-snippets").is_file());
    assert!(!dst_dir.join("notes.txt").exists());
}

#[test]
fn enforces_open_vsx_only_url_policy_and_offline_clean_static_copy_strips_metadata() {
    // Strictly allow open-vsx.org HTTPS only.
    assert!(validate_open_vsx_import_url("https://open-vsx.org/api/ms-ceintl/vscode-language-pack-zh-hans").is_ok());
    assert!(validate_open_vsx_import_url("https://download.open-vsx.org/pkg.vsix").is_ok());
    assert!(open_vsx_extension_api_url("acme", "theme-pack").is_ok());

    for bad in [
        "https://marketplace.visualstudio.com/items?itemName=foo.bar",
        "https://foo.gallerycdn.vsassets.io/pkg.vsix",
        "https://visualstudio.com/api",
        "http://open-vsx.org/api/a/b",
        "https://user:pass@open-vsx.org/api/a/b",
        "https://evil.example.com/open-vsx.org",
    ] {
        assert!(
            validate_open_vsx_import_url(bad).is_err(),
            "expected forbidden URL to be rejected: {bad}"
        );
    }

    // Extension discovery + classification + obsolete filter + offline static copy.
    let tmp = TempFixture::new("ext-clean");
    let ext_root = tmp.path().join(".vscode/extensions");
    let theme_dir = ext_root.join("acme.zen-theme-1.0.0");
    write_file(
        &theme_dir.join("package.json"),
        r#"{
  "name": "zen-theme",
  "publisher": "acme",
  "version": "1.0.0",
  "main": "./out/extension.js",
  "__metadata": { "id": "secret-internal-id", "publisherId": "12345" },
  "scripts": { "postinstall": "evil" },
  "contributes": {
    "themes": [{ "id": "zen-dark", "label": "Zen Dark", "uiTheme": "vs-dark", "path": "./themes/zen.json" }]
  }
}"#,
    );
    write_file(&theme_dir.join("themes/zen.json"), r#"{ "name": "Zen Dark" }"#);
    write_file(&theme_dir.join("out/extension.js"), "console.log('never run');");

    let js_only_dir = ext_root.join("vendor.js-only-1.0.0");
    write_file(
        &js_only_dir.join("package.json"),
        r#"{ "name": "js-only", "publisher": "vendor", "version": "1.0.0", "main": "./index.js" }"#,
    );
    let prop_dir = ext_root.join("github.copilot-1.0.0");
    write_file(
        &prop_dir.join("package.json"),
        r#"{ "name": "copilot", "publisher": "github", "version": "1.0.0", "main": "./dist/ext.js" }"#,
    );
    let obsolete_dir = ext_root.join("acme.old-theme-0.9.0");
    write_file(
        &obsolete_dir.join("package.json"),
        r#"{ "name": "old-theme", "publisher": "acme", "version": "0.9.0" }"#,
    );

    write_file(
        &ext_root.join(".obsolete"),
        r#"{ "acme.old-theme-0.9.0": true }"#,
    );
    write_file(
        &ext_root.join("extensions.json"),
        r#"[
  { "identifier": { "id": "acme.zen-theme" }, "version": "1.0.0", "relativeLocation": "acme.zen-theme-1.0.0" },
  { "identifier": { "id": "vendor.js-only" }, "version": "1.0.0", "relativeLocation": "vendor.js-only-1.0.0" },
  { "identifier": { "id": "github.copilot" }, "version": "1.0.0", "relativeLocation": "github.copilot-1.0.0" },
  { "identifier": { "id": "acme.old-theme" }, "version": "0.9.0", "relativeLocation": "acme.old-theme-0.9.0" }
]"#,
    );
    write_file(
        &tmp.path().join("Library/Application Support/Code/User/settings.json"),
        "{}",
    );
    let roots = DiscoveryRoots::for_testing(tmp.path(), None, None, DiscoveryPlatform::MacOs);
    let src = discover_external_editors_with_roots(&roots).remove(0);
    let found = discover_source_extensions(&src);
    assert_eq!(found.len(), 3);

    let by_id = |id: &str| found.iter().find(|e| e.id == id).unwrap();
    assert_eq!(
        by_id("acme.zen-theme").classification,
        ExtensionClassification::Tier1WithIgnoredJs
    );
    assert_eq!(
        by_id("vendor.js-only").classification,
        ExtensionClassification::JsOnlySkipped
    );
    assert_eq!(
        by_id("github.copilot").classification,
        ExtensionClassification::ProprietarySkipped
    );

    // Offline clean static copy strips __metadata and skips all `.js` files.
    let reg_dir = tmp.path().join("rscode-exts");
    assert_eq!(
        copy_static_extension_clean(&theme_dir, &reg_dir, "acme.zen-theme").unwrap(),
        StaticCopyOutcome::Copied
    );
    let copied_pkg_raw =
        fs::read_to_string(reg_dir.join("acme.zen-theme/extension/package.json")).unwrap();
    assert!(!copied_pkg_raw.contains("__metadata"));
    assert!(!copied_pkg_raw.contains("\"scripts\""));
    assert!(reg_dir.join("acme.zen-theme/extension/themes/zen.json").is_file());
    assert!(!reg_dir.join("acme.zen-theme/extension/out/extension.js").exists());

    // Idempotent second copy skips already installed directory.
    assert_eq!(
        copy_static_extension_clean(&theme_dir, &reg_dir, "acme.zen-theme").unwrap(),
        StaticCopyOutcome::SkippedAlreadyInstalled
    );
}

#[test]
fn recents_imports_only_local_file_uris_appended_after_existing_and_drops_remotes() {
    let tmp = TempFixture::new("recents");
    let storage_path = tmp.path().join("storage.json");
    write_file(
        &storage_path,
        r#"{
  "openedPathsList": {
    "entries": [
      { "folderUri": "file:///projects/existing" },
      { "folderUri": "file:///projects/my%20app" },
      { "folderUri": "vscode-remote://ssh-remote+prod/srv/app" },
      { "folderUri": "https://user:token@github.com/org/repo" },
      { "fileUri": "file://user:pass@localhost/secret" },
      { "workspace": { "configPath": "file:///projects/multi.code-workspace" } }
    ]
  }
}"#,
    );

    let existing = vec![PathBuf::from("/projects/existing")];
    let out = import_recents_from_storage_json(&storage_path, &existing);
    assert_eq!(
        out.merged_recents,
        vec![
            PathBuf::from("/projects/existing"),
            PathBuf::from("/projects/my app"),
            PathBuf::from("/projects/multi.code-workspace"),
        ]
    );
    assert_eq!(out.report.imported, 2);
    assert_eq!(out.report.skipped, 4); // 1 dup + 3 non-local/secret URIs

    assert_eq!(
        parse_local_file_uri("file:///C:/work/demo"),
        Some(PathBuf::from("C:/work/demo"))
    );
    assert_eq!(parse_local_file_uri("ssh://git@example.com/repo"), None);
    assert_eq!(parse_local_file_uri("file:///a/b?token=secret"), None);
}

#[test]
fn run_local_import_respects_all_five_categories_and_persists_settings_comments() {
    let tmp = TempFixture::new("full-local");
    let home = tmp.path();
    let user_dir = home.join("Library/Application Support/Code/User");
    write_file(
        &user_dir.join("settings.json"),
        "{\n  // Preferred theme\n  \"workbench.colorTheme\": \"Zen Dark\",\n  \"workbench.sideBar.location\": \"right\",\n  \"telemetry.enableTelemetry\": false,\n}\n",
    );
    write_file(
        &user_dir.join("keybindings.json"),
        "[\n  { \"key\": \"ctrl+alt+z\", \"command\": \"workbench.action.toggleZenMode\" }\n]\n",
    );
    write_file(
        &user_dir.join("snippets/custom.json"),
        r#"{ "hi": { "prefix": "hi", "body": ["hello"] } }"#,
    );
    write_file(
        &user_dir.join("globalStorage/storage.json"),
        r#"{ "openedPathsList": { "entries": [{ "folderUri": "file:///workspace/alpha" }] } }"#,
    );
    write_file(&home.join(".vscode/argv.json"), r#"{ "locale": "zh-cn" }"#);
    fs::create_dir_all(home.join(".vscode/extensions")).unwrap();
    write_file(&home.join(".vscode/extensions/extensions.json"), "[]");

    let roots = DiscoveryRoots::for_testing(home, None, None, DiscoveryPlatform::MacOs);
    let src = discover_external_editors_with_roots(&roots).remove(0);

    let out_dir = tmp.path().join("rscode-out");
    let targets = ImportTargets {
        settings_path: Some(out_dir.join("settings.json")),
        keybindings_path: Some(out_dir.join("keybindings.json")),
        snippets_dir: Some(out_dir.join("snippets")),
        extensions_registry_dir: Some(out_dir.join("extensions")),
        argv_path: Some(out_dir.join("argv.json")),
        existing_recents: vec![PathBuf::from("/workspace/mine")],
    };

    let report = run_local_import(&src, &targets, ImportSelection::all());
    assert!(report.errors.is_empty());
    assert_eq!(report.settings.imported, 2);
    assert_eq!(report.settings.skipped, 1);
    assert_eq!(report.keybindings.imported, 1);
    assert_eq!(report.snippets.imported, 1);
    assert_eq!(report.recents.imported, 1);
    assert_eq!(report.detected_locale.as_deref(), Some("zh-cn"));
    assert_eq!(report.layout_prefs.side_bar_location.as_deref(), Some("right"));
    assert_eq!(report.added_recents, vec![PathBuf::from("/workspace/alpha")]);
    assert!(merge_settings_files(&src.settings_path(), &out_dir.join("settings.json"))
        .unwrap()
        .report
        .imported
        == 0);
}
