//! Integration tests for zero-JS language packs (`contributes.localizations`) and
//! `package.nls.<locale>.json` `%key%` substitution using self-contained `.vsix` ZIP fixtures.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rscode_vsix::{
    ExtensionId, ExtensionRegistry, MenuLocation, PackageNlsBundle, VsixError, load_language_pack,
    parse_extension_manifest_jsonc_for_locale, resolve_command_title, resolve_submenu_label,
};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rscode-vsix-nls-test-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_vsix_zip(dest: &Path, entries: &[(&str, &str)]) {
    let file = File::create(dest).expect("create vsix zip");
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in entries {
        zip.start_file(*name, opts).expect("start zip entry");
        zip.write_all(body.as_bytes()).expect("write zip entry");
    }
    zip.finish().expect("finish vsix zip");
}

#[test]
fn parses_official_style_language_pack_vsix_and_extension_bundles() {
    let tmp = TempDir::new("langpack");
    let vsix_path = tmp.path().join("ms-ceintl.zh-hans.vsix");
    let manifest = r#"{
        "name": "vscode-language-pack-zh-hans",
        "displayName": "Chinese (Simplified) Language Pack",
        "version": "1.148.0",
        "publisher": "MS-CEINTL",
        "contributes": {
            "localizations": [
                {
                    "languageId": "zh-cn",
                    "languageName": "Chinese Simplified",
                    "localizedLanguageName": "中文(简体)",
                    "translations": [
                        {
                            "id": "vscode",
                            "path": "./translations/main.i18n.json"
                        },
                        {
                            "id": "vscode.git",
                            "path": "./translations/extensions/vscode.git.i18n.json"
                        }
                    ]
                }
            ]
        }
    }"#;
    let main_i18n = r#"{
        "": [
            "Copyright notice placeholder"
        ],
        "version": "1.0.0",
        "contents": {
            "vs/editor/browser/editorExtensions": {
                "miUndo": "撤消(&&U)",
                "miRedo": "恢复(&&R)"
            },
            "vs/base/common/errorMessage": {
                "error.moreErrors": "{0} 个(共 {1} 个错误)"
            }
        }
    }"#;
    let git_i18n = r#"{
        "version": "1.0.0",
        "contents": {
            "bundle": {
                "Commit": "提交",
                "Push {0} commits": "推送 {0} 个提交"
            }
        }
    }"#;

    write_vsix_zip(
        &vsix_path,
        &[
            ("extension/package.json", manifest),
            ("extension/translations/main.i18n.json", main_i18n),
            (
                "extension/translations/extensions/vscode.git.i18n.json",
                git_i18n,
            ),
        ],
    );

    let registry = ExtensionRegistry::new(tmp.path().join("extensions"));
    let installed = registry
        .install_vsix_file(&vsix_path)
        .expect("install language pack");
    assert_eq!(installed.contributes.localizations.len(), 1);
    assert_eq!(installed.contributes.localizations[0].language_id, "zh-cn");

    // Case-insensitive & underscore-tolerant lookup via registry.
    let pack = registry
        .load_language_pack("zh_CN")
        .expect("load pack")
        .expect("matching zh-cn pack");
    assert_eq!(pack.localization.language_id, "zh-cn");
    assert_eq!(
        pack.localization.language_name.as_deref(),
        Some("Chinese Simplified")
    );
    assert_eq!(
        pack.localization.localized_language_name.as_deref(),
        Some("中文(简体)")
    );
    assert_eq!(
        pack.get_main("vs/editor/browser/editorExtensions", "miUndo"),
        Some("撤消(&&U)")
    );
    assert_eq!(
        pack.get_main("vs/base/common/errorMessage", "error.moreErrors"),
        Some("{0} 个(共 {1} 个错误)")
    );
    assert_eq!(
        pack.get_main("vs/editor/browser/editorExtensions", "missing"),
        None
    );
    assert_eq!(pack.get_extension("vscode.git", "bundle", "Commit"), Some("提交"));
    assert_eq!(pack.main_translations.entry_count(), 3);

    // Non-matching locale returns None.
    assert!(
        registry
            .load_language_pack("ja")
            .expect("query ja")
            .is_none()
    );

    // Disabled pack is excluded from registry.load_language_pack.
    let id = ExtensionId::new("MS-CEINTL", "vscode-language-pack-zh-hans");
    registry.set_disabled(&id, true).expect("disable pack");
    assert!(
        registry
            .load_language_pack("zh-cn")
            .expect("query disabled")
            .is_none()
    );
}

#[test]
fn rejects_traversal_path_in_localization_translations() {
    let tmp = TempDir::new("traversal");
    let ext_dir = tmp.path().join("extension");
    fs::create_dir_all(&ext_dir).expect("create extension dir");
    fs::write(
        ext_dir.join("package.json"),
        r#"{
            "publisher": "evil",
            "name": "bad-langpack",
            "version": "1.0.0",
            "contributes": {
                "localizations": [{
                    "languageId": "zh-cn",
                    "translations": [{
                        "id": "vscode",
                        "path": "../secret.i18n.json"
                    }]
                }]
            }
        }"#,
    )
    .expect("write manifest");

    let err = load_language_pack(tmp.path(), Some("zh-cn")).expect_err("must reject traversal");
    assert!(matches!(err, VsixError::UnsafePath(_)), "got {err:?}");
}

#[test]
fn substitutes_package_nls_placeholders_with_base_fallback() {
    let tmp = TempDir::new("pkg-nls");
    let vsix_path = tmp.path().join("acme.demo.vsix");
    let manifest = r#"{
        "publisher": "acme",
        "name": "demo",
        "version": "1.2.3",
        "displayName": "%ext.displayName%",
        "contributes": {
            "commands": [
                {
                    "command": "acme.run",
                    "title": "%cmd.run%",
                    "category": "%cmd.category%"
                },
                {
                    "command": "acme.fallback",
                    "title": "%cmd.fallback%"
                }
            ],
            "submenus": [
                {
                    "id": "acme.sub",
                    "label": "%submenu.label%"
                }
            ],
            "menus": {
                "editor/context": [
                    {
                        "command": "acme.run",
                        "submenu": "acme.sub",
                        "when": "editorTextFocus",
                        "group": "navigation@1"
                    }
                ]
            },
            "configuration": {
                "title": "%cfg.title%",
                "properties": {
                    "acme.mode": {
                        "type": "string",
                        "description": "%cfg.mode.desc%",
                        "markdownDescription": "%cfg.mode.md%",
                        "enum": ["fast", "safe"],
                        "enumDescriptions": ["%cfg.mode.fast%", "%cfg.mode.safe%"],
                        "deprecationMessage": "%cfg.mode.deprecated%"
                    }
                }
            },
            "viewsContainers": {
                "activitybar": [
                    { "id": "acmeContainer", "title": "%view.container%" }
                ],
                "panel": [
                    { "id": "acmePanel", "title": "%view.panel%" }
                ]
            },
            "views": {
                "acmeContainer": [
                    {
                        "id": "acmeView",
                        "name": "%view.name%",
                        "contextualTitle": "%view.ctx%",
                        "when": "workspaceFolderCount > 0"
                    }
                ]
            },
            "keybindings": [
                {
                    "command": "acme.run",
                    "key": "ctrl+alt+r",
                    "when": "editorTextFocus"
                }
            ],
            "themes": [
                {
                    "label": "%theme.label%",
                    "uiTheme": "vs-dark",
                    "path": "./themes/demo.json"
                }
            ]
        }
    }"#;
    let base_nls = r#"{
        // base English fallback
        "ext.displayName": "Acme Demo",
        "cmd.category": "Acme",
        "cmd.run": "Run Demo",
        "cmd.fallback": "English Fallback Command",
        "submenu.label": "Acme Actions",
        "cfg.title": "Acme Settings",
        "cfg.mode.desc": "Mode description",
        "cfg.mode.md": "Use **mode**.",
        "cfg.mode.fast": "Fast",
        "cfg.mode.safe": "Safe",
        "cfg.mode.deprecated": "Deprecated setting",
        "view.container": "Acme",
        "view.panel": "Acme Output",
        "view.name": "Explorer",
        "view.ctx": "Acme Context",
        "theme.label": "Acme Dark"
    }"#;
    let zh_nls = r#"{
        "ext.displayName": { "message": "Acme 演示", "comment": ["object form"] },
        "cmd.category": "Acme 工具",
        "cmd.run": "运行演示",
        "submenu.label": "Acme 操作",
        "cfg.title": "Acme 设置",
        "cfg.mode.desc": "模式说明",
        "cfg.mode.md": "使用 **模式**。",
        "cfg.mode.fast": "快速",
        "cfg.mode.deprecated": "已弃用的设置",
        "view.container": "Acme 侧栏",
        "view.panel": "Acme 输出",
        "view.name": "浏览器",
        "view.ctx": "Acme 上下文",
        "theme.label": "Acme 深色"
    }"#;

    write_vsix_zip(
        &vsix_path,
        &[
            ("extension/package.json", manifest),
            ("extension/package.nls.json", base_nls),
            ("extension/package.nls.zh-cn.json", zh_nls),
        ],
    );

    let registry = ExtensionRegistry::new(tmp.path().join("extensions"));
    registry.install_vsix_file(&vsix_path).expect("install demo");

    // Raw listing preserves `%key%` templates untouched.
    let raw_pkgs = registry.list_enabled().expect("list raw");
    assert_eq!(raw_pkgs[0].display_name, "%ext.displayName%");

    // Localized listing substitutes `zh-cn` and falls back to base `package.nls.json`.
    let zh_pkgs = registry.list_enabled_for_locale("zh-cn").expect("list zh-cn");
    let pkg = &zh_pkgs[0];
    assert_eq!(pkg.display_name, "Acme 演示");
    assert_eq!(
        resolve_command_title("acme.run", &pkg.contributes.commands),
        "Acme 工具: 运行演示"
    );
    assert_eq!(
        resolve_command_title("acme.fallback", &pkg.contributes.commands),
        "English Fallback Command"
    );
    assert_eq!(
        resolve_submenu_label("acme.sub", &pkg.contributes.submenus),
        "Acme 操作"
    );
    let menu_item = &pkg.contributes.menus.items_for(MenuLocation::EditorContext)[0];
    assert_eq!(menu_item.command, "acme.run");
    assert_eq!(menu_item.submenu.as_deref(), Some("acme.sub"));
    assert_eq!(menu_item.when.as_deref(), Some("editorTextFocus"));

    let cfg = &pkg.contributes.configuration[0];
    assert_eq!(cfg.title.as_deref(), Some("Acme 设置"));
    let mode = &cfg.properties["acme.mode"];
    assert_eq!(mode.description.as_deref(), Some("模式说明"));
    assert_eq!(mode.markdown_description.as_deref(), Some("使用 **模式**。"));
    assert_eq!(mode.enum_descriptions, vec!["快速", "Safe"]); // safe falls back to base
    assert_eq!(mode.deprecation_message.as_deref(), Some("已弃用的设置"));

    assert_eq!(pkg.contributes.views_containers.activitybar[0].title, "Acme 侧栏");
    assert_eq!(pkg.contributes.views_containers.panel[0].title, "Acme 输出");
    assert_eq!(pkg.contributes.views["acmeContainer"][0].name, "浏览器");
    assert_eq!(
        pkg.contributes.views["acmeContainer"][0]
            .contextual_title
            .as_deref(),
        Some("Acme 上下文")
    );
    assert_eq!(pkg.contributes.keybindings[0].command, "acme.run");
    assert_eq!(pkg.contributes.keybindings[0].key, "ctrl+alt+r");
    assert_eq!(pkg.contributes.themes[0].label, "Acme 深色");

    // Locale without a localized file falls back cleanly to `package.nls.json`.
    let ja_pkg = parse_extension_manifest_jsonc_for_locale(manifest, pkg.install_dir.clone(), "ja")
        .expect("parse ja fallback");
    assert_eq!(ja_pkg.display_name, "Acme Demo");
    assert_eq!(
        resolve_command_title("acme.run", &ja_pkg.contributes.commands),
        "Acme: Run Demo"
    );
}

#[test]
fn substitute_keeps_unknown_keys_and_literal_percents() {
    let bundle = PackageNlsBundle::parse_jsonc(r#"{ "title": "演示" }"#).expect("parse nls");
    assert_eq!(bundle.substitute("100% %title%"), "100% 演示");
    assert_eq!(bundle.substitute("%unknown% / %title%"), "%unknown% / 演示");
    assert_eq!(bundle.substitute("no placeholders"), "no placeholders");
    assert_eq!(bundle.substitute("a %b c% %title%"), "a %b c% 演示");
}
