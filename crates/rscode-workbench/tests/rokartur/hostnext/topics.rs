use super::gallery::{Gallery, open_sidebar, sidebar};
use super::support::{Desktop, Fixture, center, icon, label, shortcut, wait_for};
use super::{detail, editor_labels, local, package, refresh, workbench};
use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
use serde_json::{Value, json};
use std::fs;

fn menu() -> Vec<String> {
    active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item {
                label, disabled, ..
            }
            | VscMenuEntry::Submenu {
                label, disabled, ..
            } => {
                if disabled {
                    format!("{label} (disabled)")
                } else {
                    label
                }
            }
            VscMenuEntry::Separator => "---".to_owned(),
        })
        .collect()
}
fn installed(id: &str, extra: Value) -> (Fixture, Desktop) {
    let (ws, mut h) = workbench(Gallery::new(id));
    let dir = package(&ws, id, "Installed Package", extra);
    if id == "a.yaml" {
        let path = dir.join("package.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["version"] = json!("2.1.2026112008");
        value["preRelease"] = json!(true);
        value["uuid"] = json!("uuid-a.yaml");
        fs::write(path, value.to_string()).unwrap();
    }
    if id == "pub.ext" {
        h.app
            .apply_settings_jsonc(Some(r#"{"extensions.autoUpdate":"off"}"#), None)
            .unwrap();
    }
    fs::write(
        dir.join("theme.json"),
        r##"{"name":"Monokai","colors":{"editor.background":"#282a36"},"tokenColors":[]}"##,
    )
    .unwrap();
    open_sidebar(&mut h);
    wait_for(&mut h, |a| a.extensions.installed.len() == 1);
    h.frame();
    h.settle();
    (ws, h)
}
fn gear(h: &mut Desktop) -> Vec<String> {
    h.type_text("@installed");
    h.frame();
    wait_for(h, |a| !a.extensions.searching);
    h.frame();
    h.settle();
    assert_eq!(h.app.extensions.search_query, "@installed");
    let area = h.app.last_layout.side_bar_rect.unwrap();

    h.click_at(center(label(h, area, &icon("settings-gear"))));
    h.settle();
    let entries = menu();
    assert!(!entries.is_empty());
    entries
}
fn remote_menu(id: &str) -> Vec<String> {
    let (_ws, mut h) = sidebar(id);
    let area = h.app.last_layout.side_bar_rect.unwrap();
    h.secondary_click_at(center(label(&h, area, "Package")));
    h.settle();
    menu()
}
#[test]
#[ignore = "explicit difference suite"]
fn configured_extension_manage_menu_filters_its_contributed_actions() {
    let (ws, mut h) = workbench(Gallery::new("test.configured"));
    package(
        &ws,
        "test.configured",
        "Configured",
        json!({"contributes":{"configuration":{}}}),
    );
    package(
        &ws,
        "test.contributor",
        "Contributor",
        json!({"contributes":{
            "commands":[{"command":"c.report","title":"Report Extension"},{"command":"c.other","title":"Other Extension"}],
            "menus":{"extension/context":[
                {"command":"c.report","group":"4_port","when":"extension == test.configured && extensionStatus == installed"},
                {"command":"c.other","group":"4_port","when":"extension == test.other"}
            ]}
        }}),
    );
    open_sidebar(&mut h);
    wait_for(&mut h, |a| a.extensions.installed.len() == 2);
    h.frame();
    h.settle();
    let entries = gear(&mut h);
    assert!(
        entries
            == [
                "Enable (disabled)",
                "Enable (Workspace) (disabled)",
                "---",
                "Disable",
                "Disable (Workspace) (disabled)",
                "---",
                "Auto Update",
                "Auto Update (Publisher) (disabled)",
                "---",
                "Install Specific Version... (disabled)",
                "Uninstall",
                "---",
                "Copy",
                "Copy Extension ID",
                "---",
                "Settings",
                "Apply Extension to all Profiles",
                "---",
                "Report Extension"
            ],
        "[RK-4843] configured extension menu {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn builtin_extension_manage_menu_disables_uninstall() {
    let (_ws, mut h) = installed("vscode.emmet", json!({"isBuiltin":true}));
    let entries = gear(&mut h);
    assert!(
        entries
            == [
                "Enable (disabled)",
                "Enable (Workspace) (disabled)",
                "---",
                "Disable",
                "Disable (Workspace) (disabled)",
                "---",
                "Install Specific Version... (disabled)",
                "Uninstall (disabled)",
                "---",
                "Copy",
                "Copy Extension ID"
            ],
        "[RK-4830] built-in extension menu {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn language_packs_need_no_apply_to_all_profiles_action() {
    let (_ws, mut h) = installed(
        "test.pack",
        json!({"contributes":{"localizations":[{"languageId":"de"}]}}),
    );
    let entries = gear(&mut h);
    assert!(
        !entries
            .iter()
            .any(|v| v.starts_with("Apply Extension to all Profiles")),
        "[RK-4842] language pack contains profile toggle"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn application_scoped_extension_checks_apply_to_all_profiles() {
    let (_ws, mut h) = installed("test.scoped", json!({"isApplicationScoped":true}));
    let entries = gear(&mut h);
    assert!(active_menu_entries().iter().any(|e|matches!(e,VscMenuEntry::Item{label,checked:true,..}if label=="Apply Extension to all Profiles")),"[RK-4831] application scoped menu {entries:?}");
}
fn color_theme() -> Value {
    json!({"contributes":{"themes":[{"id":"Monokai","label":"Monokai","uiTheme":"vs-dark","path":"./theme.json"}]}})
}
#[test]
#[ignore = "explicit difference suite"]
fn manage_menu_begins_with_set_color_theme() {
    let (_ws, mut h) = installed("vscode.theme-monokai", color_theme());
    let entries = gear(&mut h);
    assert!(
        entries
            .iter()
            .take_while(|v| *v != "---")
            .map(String::as_str)
            .eq(["Set Color Theme"]),
        "[RK-4832] color theme actions {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn manage_menu_begins_with_set_file_icon_theme() {
    let (_ws, mut h) = installed(
        "vscode.vscode-theme-seti",
        json!({"contributes":{"iconThemes":[{"id":"vs-seti","label":"Seti (Visual Studio Code)","path":"./theme.json"}]}}),
    );
    let entries = gear(&mut h);
    assert!(
        entries
            .iter()
            .take_while(|v| *v != "---")
            .map(String::as_str)
            .eq(["Set File Icon Theme"]),
        "[RK-4833] file icon theme actions {entries:?}"
    );
}
#[test]
fn choosing_monokai_from_its_extension_switches_the_theme() {
    let (_ws, mut h) = installed("vscode.theme-monokai", color_theme());
    detail(&mut h, "vscode.theme-monokai");
    let area = h.app.last_layout.editor_rect;

    h.click_at(center(label(&h, area, "Use Theme")));
    h.settle();
    assert_eq!(h.app.active_theme().label, "Monokai");
}
#[test]
#[ignore = "explicit difference suite"]
fn marketplace_menu_offers_install_version() {
    let entries = remote_menu("pub.ext");
    assert!(
        entries.iter().any(|e| e == "Install Specific Version..."),
        "[RK-4835] marketplace version action in {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn publisher_auto_update_is_available_for_installed_extensions() {
    let (_ws, mut h) = installed("pub.ext", json!({}));
    let entries = gear(&mut h);
    assert!(
        entries.iter().any(|e| e.contains("Auto Update")
            && e.contains("Publisher")
            && !e.ends_with("(disabled)")),
        "[RK-4836] publisher update action in {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_recommendations_can_add_a_marketplace_extension() {
    let (_ws, mut h) = installed("pub.ext", json!({}));
    let entries = gear(&mut h);
    assert!(
        entries.iter().any(|e| e.contains("Add")
            && e.contains("Workspace Recommendations")
            && !e.ends_with("(disabled)")),
        "[RK-4837] workspace recommendation action in {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn gallery_update_in_extension_editor_identifies_the_new_version() {
    let (_ws, mut h) = installed("test.pack", json!({}));
    let pkg = &h.app.extensions.installed[0].pkg;
    assert_eq!(pkg.version, "1.0.0");
    let row = &h.app.extensions.marketplace_rows[0];
    assert_eq!(row.dir_key, "test.pack");
    assert_eq!(row.version, "2.0.0");
    let tab = h.app.open_extension_detail_tab(
        extension_id("test.pack"),
        row.title.clone(),
        row.version.clone(),
        String::new(),
    );
    wait_for(&mut h, |a| !a.extensions.detail_tabs[&tab].loading_docs);
    h.frame();
    h.settle();
    let labels = editor_labels(&h);

    assert!(
        labels
            .iter()
            .any(|s| s.contains("Update") && s.contains("2.0.0")),
        "[RK-4838] no update action for test.pack 2.0.0"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn installing_an_existing_specific_version_is_enabled() {
    let (_ws, mut h) = installed("a.yaml", json!({}));
    let entries = gear(&mut h);
    assert!(
        entries.contains(&"Install Specific Version...".to_owned()),
        "[RK-4839] installed version action in {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn gallery_download_version_picker_has_an_entry_point() {
    let entries = remote_menu("pub.ext");
    assert!(
        entries.contains(&"Download Specific Version...".to_owned()),
        "[RK-4840] download picker action in {entries:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn offline_extension_refresh_discovers_a_new_changelog() {
    let (ws, mut h) = local();
    package(
        &ws,
        "vscode.markdown-language-features",
        "Markdown",
        json!({}),
    );
    let dir = package(&ws, "fixture.cache", "Cache", json!({}));
    refresh(&mut h, 2);
    let first = detail(&mut h, "vscode.markdown-language-features");
    shortcut(&mut h, "cmd-\\");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let second = detail(&mut h, "fixture.cache");
    assert_ne!(first, second);
    let before = editor_labels(&h).contains(&"Changelog".to_owned());
    fs::write(dir.join("CHANGELOG.md"), "# New history").unwrap();
    package(&ws, "fixture.refresh", "Refresh sentinel", json!({}));
    refresh(&mut h, 3);
    let after = editor_labels(&h).contains(&"Changelog".to_owned());
    assert_eq!(h.app.extensions.detail_tabs.len(), 2);
    assert!(
        !before && after,
        "[RK-4841] changelog visibility {before} -> {after}"
    );
}
use super::extension_id;
