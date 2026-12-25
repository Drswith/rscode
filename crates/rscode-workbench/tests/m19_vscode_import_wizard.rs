//! End-to-end workbench tests for `DRS-338` (`ADR-0007` Decision C):
//! - Command registration & `QuickInputMode::SettingsImport` multi-select wizard
//! - Background `std::thread` scan + import with `open-vsx.org` resolution & offline fallback
//! - Hot reload of `NlsCatalog` (`zh-cn`), layout preferences, keybindings & recents
//! - Idempotent second import (`0` duplicate keybindings)
//! - First-launch welcome toast offered strictly ONCE (`settingsImport.offered = true`)

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::layout::SideBarLocation;
use rscode_workbench::quick_input::QuickInputMode;
use rscode_workbench::settings_import::{SettingsImportAction, SettingsImportStep};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::CommandId;
use rscode_workspace::import::{DiscoveryPlatform, DiscoveryRoots, ImportAssetKind, ImportTargets};
use rscode_workspace::keymap::parse_keybindings_jsonc;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rscode-m19-wb-import-{label}-{}-{id}",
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

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

struct OfflineTransport;

impl HttpTransport for OfflineTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        // Guard: every outbound request MUST strictly target open-vsx.org.
        assert!(
            url.starts_with("https://open-vsx.org/"),
            "unexpected non-open-vsx URL requested: {url}"
        );
        Err(VsixError::Transport("simulated offline network".to_owned()))
    }
}

fn create_synthetic_vscode_fixture(home: &Path) {
    let user_dir = home.join("Library/Application Support/Code/User");
    write_file(
        &user_dir.join("settings.json"),
        r#"{
  // Migrated comment must survive
  "workbench.sideBar.location": "right",
  "workbench.statusBar.visible": false,
  "github.copilot.enable": true,
  "telemetry.telemetryLevel": "off",
  "editor.fontSize": 16
}
"#,
    );
    write_file(
        &user_dir.join("keybindings.json"),
        r#"[
  { "key": "cmd+alt+k", "command": "workbench.action.toggleZenMode" },
  { "key": "cmd+i", "command": "github.copilot.chat.open" }
]
"#,
    );
    write_file(
        &user_dir.join("snippets/rust.json"),
        r#"{ "dbg": { "prefix": "dbg", "body": ["dbg!($1);"] } }"#,
    );
    write_file(
        &user_dir.join("globalStorage/storage.json"),
        r#"{
  "openedPathsList": {
    "entries": [
      { "folderUri": "file:///projects/imported-one" },
      { "folderUri": "vscode-remote://ssh-remote+box/srv/secret" }
    ]
  }
}"#,
    );
    write_file(&home.join(".vscode/argv.json"), r#"{ "locale": "zh-cn" }"#);

    let ext_root = home.join(".vscode/extensions");
    let lp_dir = ext_root.join("ms-ceintl.vscode-language-pack-zh-hans-1.151.0");
    write_file(
        &lp_dir.join("package.json"),
        r#"{
  "name": "vscode-language-pack-zh-hans",
  "publisher": "ms-ceintl",
  "version": "1.151.0",
  "__metadata": { "id": "private-uuid" },
  "contributes": {
    "localizations": [
      {
        "languageId": "zh-cn",
        "languageName": "Chinese (Simplified)",
        "translations": [
          { "id": "vscode", "path": "./translations/main.i18n.json" }
        ]
      }
    ]
  }
}"#,
    );
    write_file(
        &lp_dir.join("translations/main.i18n.json"),
        r#"{
  "version": "1.0.0",
  "contents": {
    "vs/workbench/browser/parts/titlebar/menubar.contribution": {
      "mFile": "文件",
      "mView": "查看"
    }
  }
}"#,
    );
    write_file(
        &ext_root.join("extensions.json"),
        r#"[
  {
    "identifier": { "id": "ms-ceintl.vscode-language-pack-zh-hans" },
    "version": "1.151.0",
    "relativeLocation": "ms-ceintl.vscode-language-pack-zh-hans-1.151.0"
  }
]"#,
    );
}

fn new_test_app() -> WorkbenchApp {
    WorkbenchApp::new(Vec::new())
}

fn wait_until<F: FnMut(&mut WorkbenchApp) -> bool>(app: &mut WorkbenchApp, mut pred: F) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if pred(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for background settings import event");
}

#[test]
fn wizard_imports_offline_clean_pack_hot_reloads_nls_and_is_idempotent() {
    let tmp = TempDir::new("wizard-e2e");
    let home = tmp.path.join("home");
    create_synthetic_vscode_fixture(&home);
    let out = tmp.path.join("rscode-cfg");

    let mut app = new_test_app();
    app.set_import_discovery_roots(DiscoveryRoots::for_testing(
        &home,
        None,
        None,
        DiscoveryPlatform::MacOs,
    ));
    app.set_import_transport(Arc::new(OfflineTransport));
    let targets = ImportTargets {
        settings_path: Some(out.join("settings.json")),
        keybindings_path: Some(out.join("keybindings.json")),
        snippets_dir: Some(out.join("snippets")),
        extensions_registry_dir: Some(out.join("extensions")),
        argv_path: Some(out.join("argv.json")),
        existing_recents: vec![PathBuf::from("/projects/existing-rscode")],
    };
    app.set_import_target_paths(targets);

    // Command is registered and bound to an NlsKey.
    assert!(
        app.commands
            .resolve_id("workbench.action.importSettingsFromExternalEditor")
            .is_some()
    );
    app.execute_command(CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR);
    assert!(app.quick_input_open);
    assert_eq!(app.quick_input_mode, QuickInputMode::SettingsImport);

    wait_until(&mut app, |a| {
        a.settings_import.step == SettingsImportStep::SelectSource
    });
    assert_eq!(app.settings_import.sources.len(), 1);

    // Pick source, toggle one category off and back on, then confirm.
    rscode_workbench::settings_import::apply_settings_import_action(
        &mut app,
        SettingsImportAction::SelectSource(0),
    );
    assert_eq!(app.settings_import.step, SettingsImportStep::SelectAssets);
    rscode_workbench::settings_import::apply_settings_import_action(
        &mut app,
        SettingsImportAction::ToggleAsset(ImportAssetKind::Snippets),
    );
    assert!(!app.settings_import.selection.snippets);
    rscode_workbench::settings_import::apply_settings_import_action(
        &mut app,
        SettingsImportAction::ToggleAsset(ImportAssetKind::Snippets),
    );
    assert!(app.settings_import.selection.snippets);
    rscode_workbench::settings_import::apply_settings_import_action(
        &mut app,
        SettingsImportAction::ConfirmImport,
    );

    wait_until(&mut app, |a| a.last_import_report().is_some());
    let report = app.last_import_report().unwrap();
    assert!(report.errors.is_empty());
    assert_eq!(report.settings.imported, 3);
    assert_eq!(report.settings.skipped, 2);
    assert_eq!(report.keybindings.imported, 1);
    assert_eq!(report.keybindings.skipped, 1);
    assert_eq!(report.snippets.imported, 1);
    assert_eq!(report.extensions.imported, 1);
    assert_eq!(report.recents.imported, 1);
    assert_eq!(report.recents.skipped, 1);

    // Verify hot reload applied immediately.
    assert_eq!(app.side_bar_location, SideBarLocation::Right);
    assert!(!app.status_bar_visible);
    assert_eq!(app.nls().locale(), "zh-cn");
    assert_eq!(
        app.imported_recents(),
        &[PathBuf::from("/projects/imported-one")]
    );

    // Verify clean static copy stripped `__metadata`.
    let copied_pkg = fs::read_to_string(
        out.join("extensions/ms-ceintl.vscode-language-pack-zh-hans/extension/package.json"),
    )
    .unwrap();
    assert!(!copied_pkg.contains("__metadata"));

    // Verify settings comments preserved and AI/telemetry filtered.
    let merged_settings = fs::read_to_string(out.join("settings.json")).unwrap();
    assert!(merged_settings.contains("// Migrated comment must survive"));
    assert!(!merged_settings.contains("github.copilot.enable"));
    assert!(!merged_settings.contains("telemetry.telemetryLevel"));

    // Run import a SECOND time to prove idempotency (0 duplicate keybindings).
    let prev_count = parse_keybindings_jsonc(
        &fs::read_to_string(out.join("keybindings.json")).unwrap(),
    )
    .unwrap()
    .len();
    app.settings_import.last_report = None;
    app.start_selected_settings_import();
    wait_until(&mut app, |a| a.last_import_report().is_some());
    let second_report = app.last_import_report().unwrap();
    assert_eq!(second_report.keybindings.imported, 0);
    let after_count = parse_keybindings_jsonc(
        &fs::read_to_string(out.join("keybindings.json")).unwrap(),
    )
    .unwrap()
    .len();
    assert_eq!(after_count, prev_count);
}

#[test]
fn welcome_toast_offered_once_and_persists_offered_marker() {
    let tmp = TempDir::new("welcome-once");
    let home = tmp.path.join("home");
    create_synthetic_vscode_fixture(&home);
    let settings_path = tmp.path.join("rscode-cfg/settings.json");

    let mut app1 = new_test_app();
    app1.set_import_discovery_roots(DiscoveryRoots::for_testing(
        &home,
        None,
        None,
        DiscoveryPlatform::MacOs,
    ));
    app1.set_import_target_paths(ImportTargets {
        settings_path: Some(settings_path.clone()),
        ..ImportTargets::default()
    });
    app1.maybe_offer_settings_import_once();
    wait_until(&mut app1, |a| !a.notifications.items.is_empty());
    assert!(settings_path.is_file());
    let marker_raw = fs::read_to_string(&settings_path).unwrap();
    assert!(marker_raw.contains("settingsImport.offered"));
    assert_eq!(app1.notifications.items.len(), 1);
    assert_eq!(app1.notifications.items[0].actions.len(), 1);

    // Second launch against the same settings.json MUST NOT offer the toast again.
    let mut app2 = new_test_app();
    app2.set_import_discovery_roots(DiscoveryRoots::for_testing(
        &home,
        None,
        None,
        DiscoveryPlatform::MacOs,
    ));
    app2.set_import_target_paths(ImportTargets {
        settings_path: Some(settings_path),
        ..ImportTargets::default()
    });
    app2.maybe_offer_settings_import_once();
    std::thread::sleep(Duration::from_millis(80));
    app2.poll_background_updates();
    assert!(app2.notifications.items.is_empty());
}
