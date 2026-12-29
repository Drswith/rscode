use super::{
    area, at, configure, run,
    support::{Desktop, caret, editor, sample},
};
use cpui::Key;
use cpui_test::Role;
use rscode_workbench::editor_canvas::wrap::total_visual_rows_for_buffer;
use rscode_workspace::nls::NlsCatalog;

fn click_pair(h: &mut Desktop, first: (f32, f32), second: (f32, f32)) -> usize {
    h.click_at(first);
    h.hold_command(true);
    h.click_at(second);
    h.hold_command(false);
    h.settle();
    h.app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .as_slice()
        .len()
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_cmd_adds_a_cursor_with_the_key_of_the_os() {
    let mut h = editor("abc\ndef");
    configure(&mut h, r#"{"editor.multiCursorModifier":"ctrlCmd"}"#);
    let origin = caret(&h);
    let line = h.app.active_editor_settings().render.line_height;
    let count = click_pair(
        &mut h,
        (origin.x + 1., origin.y + line * 0.5),
        (origin.x + 1., origin.y + line * 1.5),
    );
    assert!(
        count == 2,
        "[RK-5224] With ctrlCmd a Command-click on line 2 should add a caret, got {count}"
    );
    let a = at(&h, area(&h), "1").unwrap();
    let b = at(&h, area(&h), "2").unwrap();
    assert_eq!(
        click_pair(&mut h, super::support::center(a), super::support::center(b)),
        2
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_rulers_are_drawn_at_their_columns() {
    let mut h = editor("one\n");
    configure(
        &mut h,
        r#"{"editor.rulers":[10,{"column":5,"color":"var(--vscode-editorError-foreground)"}]}"#,
    );
    let got = &h.app.active_editor_settings().render.rulers;
    assert!(
        got == &[5, 10],
        "[RK-5230] A colored ruler at 5 and a numeric ruler at 10 should both reach the editor, got {got:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_rulers_show_beside_a_wrapped_line() {
    let mut h = editor("\n");
    configure(
        &mut h,
        r#"{"editor.rulers":[2,30],"editor.wordWrap":"wordWrapColumn","editor.wordWrapColumn":10}"#,
    );
    let origin = caret(&h);
    h.key(Key::Right);
    h.key(Key::Left);
    h.type_text("aaaa bbbb cccc dddd eeee ");
    h.settle();
    let opts = &h.app.active_editor_settings().render;
    assert_eq!(opts.rulers, [2, 30]);
    let cols = h.app.active_wrap_columns(area(&h).w).unwrap();
    let rows = total_visual_rows_for_buffer(
        &h.app.active_buffer_entry().unwrap().buffer,
        &[],
        cols,
        opts.tab_width,
    );
    assert!(
        rows > 3,
        "[RK-5231] A 10-column wrap should produce at least four view rows for the ruler test, got {rows} at width {cols}"
    );
    let step = opts.line_height;
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    assert!(cell > 0.);
    // Compare identical glyphs with and without rulers. Text can occlude some
    // pixels, but a visible ruler must change at least one pixel in each row.
    let with = h.snapshot().pixels.to_vec();
    configure(
        &mut h,
        r#"{"editor.rulers":[],"editor.wordWrap":"wordWrapColumn","editor.wordWrapColumn":10}"#,
    );
    let s = h.snapshot();
    for row in 0..rows {
        for col in [2., 30.] {
            let x = (origin.x + col * cell).round() as usize;
            let y = (origin.y + row as f32 * step).round() as usize;
            let vertical = (x - 1..=x + 1).any(|i| {
                (y + 1..y + step as usize - 1).any(|j| {
                    let pos = j * s.width as usize + i;
                    with[pos] != s.pixels[pos]
                })
            });
            assert!(
                vertical,
                "[RK-5231] A ruler should cross every wrapped view row, no vertical stroke at column {col} on row {row}"
            );
        }
    }
}

fn announced(h: &Desktop, msg: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .any(|entry| entry.name() == Some(msg))
}

#[test]
#[ignore = "explicit difference suite"]
fn announce_cursor_position_reads_the_focused_visual_column() {
    let mut h = editor("first\n\t界");
    configure(
        &mut h,
        r#"{"editor.accessibilitySupport":"on","editor.tabSize":4}"#,
    );
    h.app.goto_line_in_active_tab(2, Some(2));
    h.settle();
    run(&mut h, "editor.action.announceCursorPosition");
    assert!(
        announced(&h, "Line 2, Column 5"),
        "[RK-5200] Announce Cursor Position after a tab should expose Line 2, Column 5, no such accessible label appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn multi_cursor_commands_announce_the_added_cursors() {
    let mut h = editor("the cat\nthe dog\nthe end");
    run(&mut h, "editor.action.insertCursorBelow");
    let n = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .as_slice()
        .len();
    assert!(
        n == 2 && announced(&h, "Cursor added: line 2 column 1"),
        "[RK-5202] Add Cursor Below should announce line 2 column 1, matching accessible status absent and {n} cursors"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_sound_help_writes_the_signal_toggled_in_the_pick() {
    let mut h = sample();
    let module = "vs/workbench/contrib/accessibilitySignals/browser/commands";
    let catalog = NlsCatalog::from_contents(
        "pl",
        [(module, [("sounds.help.placeholder", "Wybierz dźwięk")])],
    );
    h.app.set_nls_catalog(catalog.into());
    run(&mut h, "signals.sounds.help");
    assert!(
        h.app.quick_input_open,
        "[RK-5205] Sound help should open the signal picker before toggling the first error signal, no picker opened"
    );
    assert!(announced(&h, "Wybierz dźwięk"));
}

#[test]
#[ignore = "explicit difference suite"]
fn errors_are_announced_on_a_new_line_and_at_each_position_on_them() {
    use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
    let (dir, mut h) = super::text::document(
        "a.txt",
        "let x\nlet y",
        r#"{"editor.accessibilitySupport":"on","accessibility.signals.lineHasError":{"sound":"off","announcement":"auto"}}"#,
    );
    let module = "vs/platform/accessibilitySignal/browser/accessibilitySignalService";
    let msg = "Zeile mit Fehler";
    h.app.set_nls_catalog(
        NlsCatalog::from_contents(
            "de",
            [(module, [("accessibility.signals.lineHasError", msg)])],
        )
        .into(),
    );
    let marker = Diagnostic {
        range: Range::new(Position::new(1, 4), Position::new(1, 5)),
        severity: Some(DiagnosticSeverity::ERROR),
        message: "bad".into(),
        ..Default::default()
    };
    h.app.diagnostics_mut_for_test().set_diagnostics(
        dir.0.join("a.txt"),
        Some(&dir.0),
        vec![marker],
    );
    h.key(Key::Down);
    h.settle();
    assert_eq!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .cursor_line,
        2
    );
    assert!(
        announced(&h, msg),
        "[RK-5201] Moving onto an error line should expose the German lineHasError announcement, no matching accessible label appeared"
    );
}
