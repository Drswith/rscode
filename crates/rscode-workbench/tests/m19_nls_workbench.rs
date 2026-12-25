//! Integration verification for `DRS-337` (`M19 [V3.0]`):
//! - Full workbench localization (`zh-cn`) using a real `.vsix` / unpacked language pack fixture
//! - Bilingual `CommandRegistry` & Command Palette search (`"Format"` AND `"格式化"`)
//! - `Configure Display Language` (`workbench.action.configureLocale`) picker + lossless `argv.json`
//!   CST write + background `open-vsx.org` download mock + zero-restart `Arc<NlsCatalog>` swap
//! - macOS `NSMenu` fingerprint invalidation & language-independent `submenu_id` matching

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::menubar::MenubarItem;
use rscode_workbench::view_containers::ViewContainerId;
use rscode_workbench::{QuickInputAction, QuickInputMode, WorkbenchApp};
use rscode_workspace::CommandId;
use rscode_workspace::nls::{NlsCatalog, official_language_packs, read_argv_locale};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

const ZH_CN_PACKAGE_JSON: &str = r#"{
  "name": "vscode-language-pack-zh-hans",
  "publisher": "MS-CEINTL",
  "version": "1.148.0",
  "engines": { "vscode": "^1.90.0" },
  "contributes": {
    "localizations": [
      {
        "languageId": "zh-cn",
        "languageName": "Chinese (Simplified)",
        "localizedLanguageName": "中文(简体)",
        "translations": [
          { "id": "vscode", "path": "./translations/main.i18n.json" }
        ]
      }
    ]
  }
}"#;

const ZH_CN_MAIN_I18N: &str = r#"{
  "version": "1.0.0",
  "contents": {
    "vs/workbench/browser/parts/titlebar/menubar.contribution": {
      "mFile": "文件(&&F)",
      "mEdit": "编辑(&&E)",
      "mSelection": "选择(&&S)",
      "mView": "查看(&&V)",
      "mGoto": "转到(&&G)",
      "mTerminal": "终端(&&T)",
      "mHelp": "帮助(&&H)"
    },
    "vs/workbench/contrib/debug/browser/debug.contribution": {
      "run": "运行(&&R)",
      "run and debug": "运行和调试",
      "debugPanel": "调试控制台"
    },
    "vs/platform/menubar/electron-main/menubar": {
      "miPreferences": "首选项(&&P)",
      "mAbout": "关于 {0}",
      "mHide": "隐藏 {0}",
      "miQuit": "退出 {0}",
      "mWindow": "窗口",
      "mServices": "服务"
    },
    "vs/workbench/contrib/files/browser/explorerViewlet": {
      "explore": "资源管理器"
    },
    "vs/workbench/contrib/search/browser/search.contribution": {
      "search": "搜索"
    },
    "vs/workbench/contrib/scm/browser/activity": {
      "status.scm": "源代码管理"
    },
    "vs/workbench/contrib/extensions/browser/extensions.contribution": {
      "extensions": "扩展"
    },
    "vs/workbench/contrib/markers/browser/markers.contribution": {
      "miMarker": "问题(&&P)"
    },
    "vs/workbench/contrib/output/browser/output.contribution": {
      "output": "输出"
    },
    "vs/workbench/contrib/terminal/browser/terminal.contribution": {
      "terminal": "终端"
    },
    "vs/workbench/contrib/localization/common/localizationsActions": {
      "configureLocale": "配置显示语言",
      "chooseLocale": "选择显示语言"
    },
    "vs/workbench/contrib/preferences/browser/preferences.contribution": {
      "preferences": "首选项",
      "openSettings2": "打开设置 (ui)"
    },
    "vs/workbench/contrib/format/browser/formatActionsNone": {
      "formatDocument.label.multiple": "格式化文档"
    },
    "vs/workbench/browser/parts/editor/contentPart": {
      "contentPart": "编辑器"
    },
    "vs/workbench/contrib/files/browser/files.contribution": {
      "filesConfigurationTitle": "文件"
    },
    "vs/workbench/contrib/files/browser/fileActions.contribution": {
      "miSave": "保存(&&S)"
    },
    "vs/workbench/contrib/preferences/browser/keybindingsEditor": {
      "command": "命令",
      "keybinding": "键绑定",
      "when": "当",
      "source": "源"
    },
    "vs/workbench/browser/parts/notifications/notificationsCenter": {
      "notifications": "通知",
      "notificationsEmpty": "无新通知"
    },
    "vs/workbench/browser/actions/layoutActions": {
      "customizeLayoutQuickPickTitle": "自定义布局"
    },
    "vs/workbench/browser/parts/editor/editorStatus": {
      "status.editor.mode": "编辑器语言"
    }
  }
}"#;

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).expect("fixture fits u32");
        let offset = u32::try_from(out.len()).expect("offset fits u32");

        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(u16::try_from(name_bytes.len()).expect("len")).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(u16::try_from(name_bytes.len()).expect("len")).to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).expect("cd offset fits u32");
    let cd_size = u32::try_from(central.len()).expect("cd size fits u32");
    let count = u16::try_from(entries.len()).expect("count fits u16");
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

struct MockOpenVsxTransport {
    routes: HashMap<String, Vec<u8>>,
    seen_urls: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for MockOpenVsxTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.seen_urls.lock().expect("lock").push(url.to_owned());
        self.routes
            .get(url)
            .cloned()
            .ok_or_else(|| VsixError::Transport(format!("unexpected URL: {url}")))
    }
}

#[test]
fn zh_cn_localizes_menus_views_headers_and_invalidates_macos_fingerprint() {
    let dir = unique_temp_dir("rscode_m19_pack");
    fs::create_dir_all(dir.join("translations")).expect("mkdir");
    fs::write(dir.join("package.json"), ZH_CN_PACKAGE_JSON).expect("write pkg");
    fs::write(dir.join("translations/main.i18n.json"), ZH_CN_MAIN_I18N).expect("write i18n");

    let mut app = WorkbenchApp::new(Vec::new());
    let fp_en = app.menubar_state_fingerprint();
    let count = app
        .apply_locale_from_pack_dir("zh-cn", &dir, false)
        .expect("apply zh-cn pack");
    assert!(count > 10);

    let fp_zh = app.menubar_state_fingerprint();
    assert_ne!(
        fp_en, fp_zh,
        "live locale swap must change menubar_state_fingerprint() so macOS NSMenu rebuilds"
    );

    let model = app.build_menubar_model();
    let top_labels: Vec<&str> = model.menus.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(
        top_labels,
        vec!["文件", "编辑", "选择", "查看", "转到", "运行", "终端", "帮助"]
    );
    assert_eq!(model.app_menu_labels.about, "关于 rscode");
    assert_eq!(model.app_menu_labels.hide, "隐藏 rscode");
    assert_eq!(model.app_menu_labels.quit, "退出 rscode");
    assert_eq!(model.app_menu_labels.preferences, "首选项");
    assert_eq!(model.app_menu_labels.window, "窗口");
    assert_eq!(model.app_menu_labels.services, "服务");

    // Preferences submenu must still be discoverable by stable `submenu_id` after translation.
    let prefs_found = model.menus[0].items.iter().find_map(|item| match item {
        MenubarItem::Submenu {
            submenu_id: Some("preferences"),
            label,
            items,
            ..
        } => Some((label.as_str(), items)),
        _ => None,
    });
    let (prefs_label, prefs_items) = prefs_found.expect("Preferences submenu found by submenu_id");
    assert_eq!(prefs_label, "首选项");
    assert!(prefs_items.iter().any(|item| matches!(
        item,
        MenubarItem::Action { label, command: Some(CommandId::CONFIGURE_LOCALE), .. } if label == "配置显示语言"
    )));

    // View container headers localize without allocating and without `(P)` mnemonic leakage.
    assert_eq!(ViewContainerId::Explorer.localized_title(app.nls()), "资源管理器");
    assert_eq!(ViewContainerId::Search.localized_title(app.nls()), "搜索");
    assert_eq!(ViewContainerId::SourceControl.localized_title(app.nls()), "源代码管理");
    assert_eq!(ViewContainerId::RunAndDebug.localized_title(app.nls()), "运行和调试");
    assert_eq!(ViewContainerId::Extensions.localized_title(app.nls()), "扩展");
    assert_eq!(ViewContainerId::Problems.localized_title(app.nls()), "问题");
    assert_eq!(ViewContainerId::Output.localized_title(app.nls()), "输出");
    assert_eq!(ViewContainerId::DebugConsole.localized_title(app.nls()), "调试控制台");
    assert_eq!(ViewContainerId::Terminal.localized_title(app.nls()), "终端");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bilingual_command_palette_matches_english_and_localized_queries() {
    let mut app = WorkbenchApp::new(Vec::new());
    let catalog = NlsCatalog::from_main_i18n_json("zh-cn", ZH_CN_MAIN_I18N).expect("parse catalog");
    app.set_nls_catalog(Arc::new(catalog));

    for query in ["Format", "格式化"] {
        let hits = app.commands.search_localized(query, app.nls());
        assert!(
            hits.iter().any(|d| d.id == CommandId::FORMAT_DOCUMENT),
            "query `{query}` must match Format Document in zh-cn"
        );
    }

    for query in ["Configure Display Language", "配置显示语言"] {
        let hits = app.commands.search_localized(query, app.nls());
        assert!(
            hits.iter().any(|d| d.id == CommandId::CONFIGURE_LOCALE),
            "query `{query}` must match Configure Display Language in zh-cn"
        );
    }

    app.open_quick_input(QuickInputMode::Commands, ">格式化".to_owned());
    let items = app.quick_input_items();
    assert!(
        items
            .iter()
            .any(|it| it.action == QuickInputAction::RunCommand(CommandId::FORMAT_DOCUMENT)
                && it.label.contains("格式化文档")),
        "QuickInput Command Palette must display localized label and match Chinese query"
    );
}

#[test]
fn configure_locale_downloads_from_openvsx_writes_argv_cst_and_hot_swaps() {
    let base = unique_temp_dir("rscode_m19_configure");
    let reg_dir = base.join("extensions");
    let argv_path = base.join("argv.json");
    fs::write(
        &argv_path,
        "// Keep this comment!\n{\n  \"enable-crash-reporter\": false,\n  \"locale\": \"en\"\n}\n",
    )
    .expect("seed argv.json");

    let vsix_bytes = build_stored_zip(&[
        ("extension/package.json", ZH_CN_PACKAGE_JSON.as_bytes()),
        (
            "extension/translations/main.i18n.json",
            ZH_CN_MAIN_I18N.as_bytes(),
        ),
    ]);

    let detail_url =
        "https://open-vsx.org/api/MS-CEINTL/vscode-language-pack-zh-hans".to_owned();
    let dl_url = "https://open-vsx.org/api/MS-CEINTL/vscode-language-pack-zh-hans/1.148.0/file/MS-CEINTL.vscode-language-pack-zh-hans-1.148.0.vsix".to_owned();
    let detail_json = format!(
        r#"{{
  "namespace": "MS-CEINTL",
  "name": "vscode-language-pack-zh-hans",
  "version": "1.148.0",
  "displayName": "Chinese (Simplified)",
  "files": {{ "download": "{dl_url}" }}
}}"#
    );

    let mut routes = HashMap::new();
    routes.insert(detail_url, detail_json.into_bytes());
    routes.insert(dl_url, vsix_bytes);
    let seen_urls = Arc::new(Mutex::new(Vec::new()));
    let transport = Arc::new(MockOpenVsxTransport {
        routes,
        seen_urls: Arc::clone(&seen_urls),
    });

    let mut app = WorkbenchApp::new(Vec::new());
    app.set_extensions_dir(reg_dir);
    app.set_argv_path(Some(argv_path.clone()));
    app.set_locale_transport(transport);

    // Picker lists built-in `en` plus all 16 official MS-CEINTL packs.
    app.execute_command(CommandId::CONFIGURE_LOCALE);
    assert_eq!(app.quick_input_mode, QuickInputMode::ConfigureLocale);
    let items = app.quick_input_items();
    assert_eq!(items.len(), 1 + official_language_packs().len());

    // Selecting uninstalled zh-cn triggers background Open VSX install + toast + hot swap.
    app.select_display_locale("zh-cn", Some("MS-CEINTL.vscode-language-pack-zh-hans"), false);
    assert!(
        !app.notifications.items.is_empty(),
        "background install must emit a progress notification toast"
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.nls().locale() != "zh-cn" {
        app.poll_background_updates();
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for background language pack install"
        );
        std::thread::sleep(Duration::from_millis(15));
    }

    // Verify strictly open-vsx.org URLs (never marketplace.visualstudio.com).
    let urls = seen_urls.lock().expect("lock");
    assert!(!urls.is_empty());
    assert!(urls.iter().all(|u| u.starts_with("https://open-vsx.org/")));
    assert!(urls.iter().all(|u| !u.contains("visualstudio.com")));

    // Verify lossless argv.json CST write preserved comment & unrelated property.
    let updated_argv = fs::read_to_string(&argv_path).expect("read argv.json");
    assert!(updated_argv.contains("// Keep this comment!"));
    assert!(updated_argv.contains("\"enable-crash-reporter\": false"));
    assert_eq!(read_argv_locale(&argv_path).expect("read locale").as_deref(), Some("zh-cn"));

    // Verify immediate swap back to English persists `argv.json` off-thread via `LocaleWorker`.
    app.select_display_locale("en", None, true);
    assert_eq!(app.nls().locale(), "en");
    let en_deadline = std::time::Instant::now() + Duration::from_secs(5);
    while read_argv_locale(&argv_path).expect("read locale").as_deref() != Some("en") {
        app.poll_background_updates();
        assert!(
            std::time::Instant::now() < en_deadline,
            "timed out waiting for off-thread argv.json write for `en`"
        );
        std::thread::sleep(Duration::from_millis(15));
    }

    let _ = fs::remove_dir_all(&base);
}
