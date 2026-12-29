use super::support::{Desktop, Fixture, center, label, shortcut};
use super::{bar, file, labels};
use cpui::Key;
use rscode_workbench::{QuickInputMode, status_bar::active_buffer_indentation};
use std::fs;

fn buffer() -> (Fixture, Desktop) {
    file("a.txt", "\tx  \n\ty\n")
}
fn click(h: &mut Desktop, title: &str, mode: QuickInputMode) {
    h.click_at(center(label(h, bar(h), title)));
    h.settle();
    assert_eq!(h.app.quick_input_mode, mode);
}
fn indentation(h: &mut Desktop) {
    let title = labels(h)
        .into_iter()
        .find(|s| s.starts_with("Spaces:") || s.starts_with("Tab Size:"))
        .unwrap();
    click(h, &title, QuickInputMode::IndentationPicker);
}
fn actions(h: &Desktop) -> Vec<String> {
    h.app
        .quick_input_items()
        .iter()
        .map(|i| i.label.clone())
        .collect()
}
fn pick(h: &mut Desktop, label: &str) {
    let items = actions(h);
    let index = items.iter().position(|s| s == label).unwrap();
    h.key(Key::Home);
    h.settle();
    for _ in 0..index {
        h.key(Key::Down);
        h.settle();
    }
    assert_eq!(h.app.quick_input_selected, index);
    h.key(Key::Enter);
    h.settle();
}
fn converted() -> (Fixture, Desktop) {
    let (ws, mut h) = buffer();
    indentation(&mut h);
    pick(&mut h, "Convert Indentation to Spaces");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "    x  \n    y\n"
    );
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_status_detects_tabs_on_open() {
    let (_ws, h) = buffer();
    let e = h.app.active_buffer_entry().unwrap();
    assert_eq!(e.buffer.text(), "\tx  \n\ty\n");
    assert_eq!(e.language.vscode_id(), "plaintext");
    assert_eq!(e.buffer.encoding().name(), "UTF-8");
    assert!(labels(&h).contains(&"LF".to_owned()));
    assert!(
        !active_buffer_indentation(&h.app).0,
        "[RK-4610] tab-indented a.txt opened with insertSpaces enabled"
    );
}
#[test]
fn indentation_picker_group_order_and_conversion() {
    let (_ws, mut h) = buffer();
    indentation(&mut h);
    let mut previous = None;
    let rows = h
        .app
        .quick_input_items()
        .iter()
        .map(|i| {
            let prefix = if previous != i.inline_group {
                i.inline_group
                    .map(|s| format!("--{s}--"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            previous = i.inline_group;
            format!("{prefix}{}", i.label)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            "--change view--Indent Using Spaces",
            "Indent Using Tabs",
            "Change Tab Display Size",
            "--convert file--Detect Indentation from Content",
            "Convert Indentation to Spaces",
            "Convert Indentation to Tabs",
            "Trim Trailing Whitespace"
        ]
    );
    pick(&mut h, "Convert Indentation to Spaces");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "    x  \n    y\n"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn status_trim_after_convert_removes_trailing_spaces() {
    let (_ws, mut h) = converted();
    indentation(&mut h);
    pick(&mut h, "Trim Trailing Whitespace");
    let actual = h.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        actual == "    x\n    y\n",
        "[RK-4611] after Trim Trailing Whitespace {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn indent_using_tabs_offers_a_size_choice() {
    let (_ws, mut h) = buffer();
    indentation(&mut h);
    pick(&mut h, "Indent Using Tabs");
    assert!(
        h.app.quick_input_open && actions(&h).iter().any(|s| s == "2"),
        "[RK-4612] Indent Using Tabs did not offer a second tab size picker"
    );
    pick(&mut h, "2");
    assert_eq!(active_buffer_indentation(&h.app), (false, 2));
}
#[test]
fn status_eol_picker_updates_the_saved_file() {
    let (ws, mut h) = buffer();
    click(&mut h, "LF", QuickInputMode::EolPicker);
    assert_eq!(actions(&h), ["LF", "CRLF"]);
    pick(&mut h, "CRLF");
    assert!(labels(&h).contains(&"CRLF".to_owned()));
    shortcut(&mut h, "cmd-s");
    let saved = fs::read(ws.0.join("a.txt")).unwrap();
    assert!(
        saved == b"\tx  \r\n\ty\r\n",
        "[RK-4613] saved CRLF bytes {saved:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn language_picker_includes_binary_after_the_identifier_separator() {
    let (_ws, mut h) = buffer();
    click(&mut h, "Plain Text", QuickInputMode::LanguagePicker);
    let rows = h.app.quick_input_items();
    assert!(rows.iter().any(|r| r.label == "Plain Text"));
    assert!(
        rows.iter()
            .any(|r| r.label == "Binary" && r.inline_group == Some("languages (identifier)")),
        "[RK-4614] no Binary row under languages (identifier)"
    );
}
#[test]
fn status_language_picker_changes_plain_text_to_rust() {
    let (_ws, mut h) = buffer();
    click(&mut h, "Plain Text", QuickInputMode::LanguagePicker);
    pick(&mut h, "Rust");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().language.vscode_id(),
        "rust"
    );
    assert!(labels(&h).contains(&"Rust".to_owned()));
}
#[test]
#[ignore = "explicit difference suite"]
fn encoding_picker_separates_reopen_from_save() {
    let (_ws, mut h) = buffer();
    click(&mut h, "UTF-8", QuickInputMode::EncodingPicker);
    let rows = actions(&h);
    assert!(
        rows == ["Reopen with Encoding", "Save with Encoding"],
        "[RK-4615] encoding actions {rows:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn status_save_utf16le_writes_a_bom_and_little_endian_space() {
    let (ws, mut h) = converted();
    shortcut(&mut h, "cmd-s");
    click(&mut h, "UTF-8", QuickInputMode::EncodingPicker);
    pick(&mut h, "Save with Encoding: UTF-16 LE");
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .encoding()
            .name(),
        "UTF-16LE"
    );
    shortcut(&mut h, "cmd-s");
    let saved = fs::read(ws.0.join("a.txt")).unwrap();
    assert!(
        saved.starts_with(&[0xff, 0xfe, b' ', 0]),
        "[RK-4616] first four UTF-16 LE file bytes {:?}",
        &saved[..4.min(saved.len())]
    );
}
