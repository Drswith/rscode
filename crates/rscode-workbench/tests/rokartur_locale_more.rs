//! Local language pack and display language assertions from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{QuickInputAction, QuickInputItem, QuickInputMode, WorkbenchApp};
use rscode_workspace::{NlsKey, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc};
use support::{Desktop, Fixture, desktop, fixture, wait_for};

struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _url: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline fixture".into()))
    }
}

fn pack(root: &Path, id: &str, locale: &str, language: &str, localized: &str, contents: Value) {
    let (publisher, name) = id.split_once('.').unwrap();
    let ext = root
        .join("extensions")
        .join(id.to_ascii_lowercase())
        .join("extension");
    fs::create_dir_all(ext.join("translations")).unwrap();
    let manifest = json!({
        "publisher":publisher,"name":name,"version":"1.151.1","engines":{"vscode":"^1.90.0"},
        "contributes":{"localizations":[{
            "languageId":locale,"languageName":language,"localizedLanguageName":localized,
            "translations":[{"id":"vscode","path":"./translations/main.i18n.json"}]
        }]}
    });
    fs::write(ext.join("package.json"), manifest.to_string()).unwrap();
    fs::write(
        ext.join("translations/main.i18n.json"),
        json!({"version":"1.0.0","contents":contents}).to_string(),
    )
    .unwrap();
}

fn app(root: &Path) -> WorkbenchApp {
    let mut app = WorkbenchApp::with_options(
        vec![],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.set_extensions_dir(root.join("extensions"));
    app.set_argv_path(Some(root.join("argv.json")));
    app.set_locale_transport(Arc::new(Offline));
    app
}

const FR: &str = "MS-CEINTL.vscode-language-pack-fr";
const FILE_MENU: &str = "vs/workbench/browser/parts/titlebar/menubar.contribution";
fn installed(id: &str) -> (Fixture, Desktop, Vec<QuickInputItem>) {
    let tmp = fixture();
    pack(
        &tmp.0,
        id,
        "fr",
        "French",
        "français",
        json!({(FILE_MENU):{"mFile":"Fichier"}}),
    );
    let mut app = app(&tmp.0);
    app.init_desktop_locale(Some("en"));
    assert_eq!(app.cached_installed_locales(), ["fr"]);
    assert_eq!(app.nls().locale(), "en");
    app.open_configure_locale_picker();
    let h = desktop(app);
    assert!(h.app.quick_input_open);
    assert_eq!(h.app.quick_input_mode, QuickInputMode::ConfigureLocale);
    let mut items = h.app.quick_input_items();
    items.retain(|i| i.group == Some("Installed"));
    (tmp, h, items)
}

#[test]
fn locale_more_english_and_installed_french_payload() {
    let (_tmp, mut h, items) = installed(FR);
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0].action,
        QuickInputAction::SelectLocale {
            locale: "en".into(),
            extension_id: None,
            installed: true
        }
    );
    assert_eq!(
        items[1].action,
        QuickInputAction::SelectLocale {
            locale: "fr".into(),
            extension_id: Some(FR.into()),
            installed: true
        }
    );
    let pos = |index: usize| h.find(Role::Label, &items[index].label).unwrap().center().1;
    assert!(pos(0) < pos(1));
    h.key(cpui::Key::Down);
    h.settle();
    assert_eq!(h.app.quick_input_selected, 1);
    h.key(cpui::Key::Enter);
    wait_for(&mut h, |a| a.nls().locale() == "fr");
    assert_eq!(h.app.tr(NlsKey::new(FILE_MENU, "mFile", "File")), "Fichier");
    assert!(!h.app.quick_input_open);
}

#[test]
#[ignore = "explicit difference suite"]
fn locale_more_english_and_french_keep_sorted_display_labels() {
    let (_tmp, _h, items) = installed(FR);
    let names = items
        .iter()
        .map(|item| item.label.as_str())
        .collect::<Vec<_>>();
    assert!(
        names == ["English", "français"],
        "[RK-8940] expected installed labels English and français, got {names:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn locale_more_french_description() {
    let (_tmp, _h, items) = installed("p.fr");
    assert_eq!(items.len(), 2);
    assert!(
        items[1].detail == "(fr)",
        "[RK-8941] installed French description should be (fr), got {:?}",
        items[1].detail
    );
}
