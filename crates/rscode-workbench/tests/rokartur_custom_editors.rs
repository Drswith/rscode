//! Custom editor resolution checks from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{WorkbenchApp, vsc_ui::floating_menu::active_menu_rect};
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::fs;
use support::{Desktop, Fixture, center, desktop, fixture, label, wait_for};

// Only the manifest contribution is needed. The reference resolves these
// candidates and issues editor-selection warnings before provider activation.
fn workspace(publisher: &str, name: &str, editors: Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let folder = ws.0.join("folder");
    fs::create_dir(&folder).unwrap();
    for (file, text) in [
        ("readme.md", "# Readme"),
        ("a.bin", "a"),
        ("big.bin", "abcdefgh"),
    ] {
        fs::write(folder.join(file), text).unwrap();
    }
    let extensions = ws.0.join("extensions");
    let dir = extensions
        .join(format!("{publisher}.{name}"))
        .join("extension");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "publisher":publisher, "name":name, "displayName":"Test",
        "version":"1.0.0", "engines":{"vscode":"*"},
        "contributes":{"customEditors":editors}
    });
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![folder],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(ws.0.join("History"));
    app.set_extensions_dir(extensions);
    let mut h = desktop(app);
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() >= 3)
            && (!a.extensions.installed.is_empty() || a.extensions.error_message.is_some())
    });
    assert_eq!(h.app.extensions.installed.len(), 1);
    assert_eq!(
        h.app.extensions.installed[0].pkg.id.dir_key(),
        format!("{publisher}.{name}")
    );
    h.frame();
    h.settle();
    (ws, h)
}
fn visible(h: &Desktop, area: Rect, title: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name() == Some(title) && area.contains(e.center().0, e.center().1))
}
fn row(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(h, h.app.last_layout.side_bar_rect.unwrap(), name))
}
fn offered(h: &mut Desktop, title: &str) -> bool {
    h.secondary_click_at(row(h, "readme.md"));
    h.settle();
    let menu = active_menu_rect().expect("Explorer context menu");
    h.click_at(center(label(h, menu, "Open With...")));
    h.settle();
    let area = h.app.quick_input_rect().expect("editor picker");
    label(h, area, "Text Editor");
    label(h, area, "Markdown Preview");
    let shown = visible(h, area, title);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
    shown
}

#[test]
#[ignore = "explicit difference suite"]
fn markdown_editor_and_preview_are_separate_choices() {
    // Code - OSS 1.151.1, extensions/markdown-language-features/package.json,
    // contributes.customEditors only (MIT). This isolated fixture has no executable entry point.
    let (_ws, mut h) = workspace(
        "vscode",
        "markdown-language-features",
        json!([
         {
          "viewType": "vscode.markdown.preview.editor",
          "displayName": "Markdown Preview",
          "priority": {
           "diffEditor": "option",
           "textEditor": "option"
          },
          "selector": [
           {
            "filenamePattern": "*.{md,mkd,mkdn,mdwn,mdown,markdown,markdn,mdtxt,mdtext,litcoffee,ron,ronn,workbook}"
           }
          ]
         },
         {
          "viewType": "vscode.markdown.editor",
          "displayName": "Markdown Editor",
          "when": "isEditContextSupported",
          "maxFileSize": 65536,
          "priority": {
           "diffEditor": "explicit",
           "textEditor": "option"
          },
          "selector": [
           {
            "filenamePattern": "*.{md,mkd,mkdn,mdwn,mdown,markdown,markdn,mdtxt,mdtext,litcoffee,ron,ronn,workbook}"
           },
           {
            "filenamePattern": "*.txt"
           }
          ]
         }
        ]),
    );
    assert!(
        offered(&mut h, "Markdown Editor"),
        "[RK-10800] Open With for readme.md showed Markdown Preview but did not offer the separate Markdown Editor"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn custom_editor_when_filters_picker_even_with_association() {
    let (_ws, mut h) = workspace(
        "port",
        "test",
        json!([{
            "viewType":"test.markdownEditor","displayName":"Test Markdown Editor",
            "selector":[{"filenamePattern":"*.md"}],"when":"config.editor.insertSpaces",
            "priority":{"textEditor":"default","diffEditor":"explicit"},"maxFileSize":1024
        }]),
    );
    // Use a real, switchable root configuration key in place of the
    // synthetic testCondition context key from the reference.
    let mut choices = Vec::new();
    for (enabled, associated) in [(true, false), (false, false), (false, true), (true, true)] {
        let mut settings = json!({"editor.insertSpaces":enabled});
        if associated {
            settings["workbench.editorAssociations"] = json!({"*.md":"test.markdownEditor"});
        }
        h.app
            .apply_settings_jsonc(Some(&settings.to_string()), None)
            .unwrap();
        h.settle();
        assert_eq!(
            h.app.resolved_settings().editor_insert_spaces(None),
            enabled
        );
        choices.push(offered(&mut h, "Test Markdown Editor"));
    }
    assert!(
        choices == [true, false, false, true],
        "[RK-10801] changing the editor contribution condition around an explicit Markdown association did not show, hide, hide and restore its Open With choice"
    );
}
fn open(h: &mut Desktop, name: &str) {
    h.click_at(row(h, name));
    h.settle();
    wait_for(h, |a| {
        a.editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|tab| tab.rel_path.ends_with(name))
    });
    label(h, h.app.last_layout.editor_rect, name);
}
fn center_labels(h: &mut Desktop) -> Vec<String> {
    h.app.execute_command(CommandId("notifications.showList"));
    h.frame();
    h.settle();
    let panel = h
        .app
        .notifications
        .rects
        .center_rect
        .expect("notification center opened");
    let labels: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| panel.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect();
    assert!(
        labels
            .iter()
            .any(|s| s.eq_ignore_ascii_case("notifications")
                || s.eq_ignore_ascii_case("no new notifications"))
    );
    labels
}
#[test]
#[ignore = "explicit difference suite"]
fn conflicting_default_editors_offer_a_choice() {
    let (_ws, mut h) = workspace(
        "port",
        "test",
        json!([
            {"viewType":"test.edit","displayName":"Test Edit","selector":[{"filenamePattern":"*.bin"}]},
            {"viewType":"test.other","displayName":"Test Other","selector":[{"filenamePattern":"*.bin"}]}
        ]),
    );
    open(&mut h, "a.bin");
    let labels = center_labels(&mut h);
    assert!(
        [
            "There are multiple default editors available for the resource.",
            "Configure Default",
            "Keep Test Edit"
        ]
        .iter()
        .all(|title| labels.iter().any(|s| s == title)),
        "[RK-10802] opening a.bin with two matching default editors did not show the warning with both Configure Default and Keep Test Edit"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn oversized_custom_document_reports_text_fallback() {
    let (_ws, mut h) = workspace(
        "port",
        "test",
        json!([{
            "viewType":"test.edit","displayName":"Test Editor","selector":[{"filenamePattern":"*.bin"}],
            "priority":{"textEditor":"default","diffEditor":"explicit"},"maxFileSize":4
        }]),
    );
    open(&mut h, "big.bin");
    let entry = h.app.active_buffer_entry().unwrap();
    assert!(entry.buffer.path().unwrap().ends_with("big.bin"));
    assert_eq!(entry.buffer.text(), "abcdefgh");
    let labels = center_labels(&mut h);
    assert!(labels.iter().any(|s|s=="Opened this file in the Text Editor because it is larger than 4B, the limit for the Test Editor. Use Reopen Editor With to open it in the Test Editor anyway."),
        "[RK-10803] opening the eight-byte big.bin in text mode did not report the four-byte limit of Test Editor in the notification center");
}
