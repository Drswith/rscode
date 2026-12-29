//! Partial file editor and preview checks adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//!
//! All notebook inputs are on-disk nbformat 4.4 files. RSCode opens them in
//! the ordinary text editor. Inspect JSON to verify the effects of real edits.
//! This suite does not supply a notebook model, renderer, kernel or provider.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use rscode_core::TextBuffer;
use rscode_workbench::{EditorTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, desktop, fixture, wait_for};

const BOOK: &str = "Untitled-1.ipynb";

fn files(name: &str, bytes: impl AsRef<[u8]>) -> Fixture {
    let ws = fixture();
    let notes = ws.0.join("notes");
    fs::create_dir(&notes).unwrap();
    fs::write(notes.join(name), bytes).unwrap();
    fs::write(
        ws.0.join("settings.json"),
        r#"{"editor.minimap.enabled":false,"editor.lineHeight":18}"#,
    )
    .unwrap();
    ws
}
fn launch(ws: &Fixture) -> Desktop {
    let root = ws.0.join("notes");
    let mut app = WorkbenchApp::with_options(
        vec![root],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.set_extensions_dir(ws.0.join("extensions"));
    let mut h = desktop(app);
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h
}
fn code(source: &str) -> Value {
    json!({"cell_type":"code","execution_count":null,"metadata":{},"outputs":[],"source":source})
}
fn md(source: &str) -> Value {
    json!({"cell_type":"markdown","metadata":{},"source":source})
}
fn document(rows: &[Value]) -> String {
    let body = rows
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "{{\"cells\":[\n{body}\n],\"metadata\":{{\"language_info\":{{\"name\":\"python\"}}}},\"nbformat\":4,\"nbformat_minor\":4}}"
    )
}
fn open(name: &str, text: &str) -> (Fixture, Desktop) {
    let ws = files(name, text);
    let mut h = launch(&ws);
    assert!(h.app.open_file(Path::new(name), false));
    h.settle();
    assert_eq!(tab(&h).rel_path, Path::new(name));
    assert_eq!(buffer(&h).text(), text);
    (ws, h)
}
fn book(rows: &[Value]) -> (Fixture, Desktop) {
    open(BOOK, &document(rows))
}
fn buffer(h: &Desktop) -> &TextBuffer {
    &h.app.active_buffer_entry().unwrap().buffer
}
fn tab(h: &Desktop) -> &EditorTab {
    h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
}
fn content(h: &Desktop) -> Value {
    serde_json::from_str(&buffer(h).text()).unwrap()
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn configure(h: &mut Desktop, config: &str) {
    h.app.apply_settings_jsonc(Some(config), None).unwrap();
    h.settle();
}
fn index(h: &Desktop, part: &str) -> usize {
    let s = buffer(h).text();
    let pos = s.find(part).unwrap();
    s[..pos].chars().count()
}
fn jump(h: &mut Desktop, part: &str) {
    let offset = index(h, part);
    let pos = buffer(h).char_to_point(offset);
    h.app
        .goto_line_in_active_tab(pos.line + 1, Some(pos.col_utf8 + 1));
    h.settle();
    assert_eq!(support::selection(h), (offset, offset));
}

#[path = "rokartur/notebook_extra/input.rs"]
mod input;
#[path = "rokartur/notebook_extra/media.rs"]
mod media;
#[path = "rokartur/notebook_extra/opening.rs"]
mod opening;
